//! A single audio file opened for decoding (ADR-0001, D3.1, D6).
//!
//! Samples come out as interleaved f64, exactly `integer / 2^(N-1)` for
//! integer sources. Seeks are sample-accurate: the position is derived from
//! the timestamp of the first decoded packet, not from what the container
//! claims it seeked to (Vorbis, MKV and others land elsewhere).

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use symphonia::core::audio::sample::SampleFormat;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error as SymphoniaError, SeekErrorKind};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{TimeBase, Timestamp};
use symphonia_common::apple::audio::alac::MagicCookie;

use crate::error::{EngineError, EngineErrorKind, EngineResult};

/// Sample rates accepted from files. A corrupt header claiming 1 Hz or
/// 4 GHz would otherwise reach the resampler, whose FFT size explodes.
pub const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 4_000..=768_000;

/// How many times a seek backs off when the container lands past the target.
const SEEK_ATTEMPTS: u32 = 4;
/// Lossy decoders (MDCT overlap, MP3 bit reservoir) need a few packets of
/// history before their output matches a continuous decode: start this
/// many frames early and discard them.
const LOSSY_PREROLL_FRAMES: u64 = 8192;

/// Static description of a decoded stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFormat {
    /// Codec short name, e.g. "flac".
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// Integer bit depth of lossless integer sources; `None` for lossy
    /// codecs and floating-point PCM (both are dithered on integer outputs).
    pub bits_per_sample: Option<u32>,
    /// Length declared by the container. Exact for lossless sources; only a
    /// hint for lossy ones (e.g. MP3 without a Xing header).
    pub total_frames: Option<u64>,
}

/// An open file: format reader + decoder for its default audio track.
pub struct TrackSource {
    path: PathBuf,
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    format: SourceFormat,
    /// After a seek: frames before this position are dropped.
    seek_target: Option<u64>,
    /// Audio decoded while aligning a seek, returned by the next read.
    pending: Vec<f64>,
    /// Decode scratch buffer, reused between packets.
    scratch: Vec<f64>,
    ended: bool,
}

impl std::fmt::Debug for TrackSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrackSource")
            .field("path", &self.path)
            .field("format", &self.format)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

fn probe(path: &Path) -> EngineResult<Box<dyn FormatReader>> {
    let metadata = std::fs::metadata(path)?;
    if metadata.is_dir() {
        return Err(EngineError::new(
            EngineErrorKind::InvalidArgument,
            "path is a directory",
        ));
    }
    let mss = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let options = (FormatOptions::default(), MetadataOptions::default());
    Ok(symphonia::default::get_probe().probe(&hint, mss, options.0, options.1)?)
}

/// Bit depth of lossless sources. ALAC keeps it in its magic cookie only.
fn lossless_bits(params: &AudioCodecParameters, codec: &str) -> Option<u32> {
    // Float WAV (even WAVE_FORMAT_EXTENSIBLE) reports 32 "bits": not an
    // integer depth, and its samples may exceed full scale.
    let float = matches!(
        params.sample_format,
        Some(SampleFormat::F32 | SampleFormat::F64)
    ) || codec.starts_with("pcm_f");
    if float {
        return None;
    }
    params.bits_per_sample.or_else(|| {
        let cookie = params.extra_data.as_deref().filter(|_| codec == "alac")?;
        MagicCookie::read(cookie)
            .ok()
            .map(|c| u32::from(c.bit_depth))
    })
}

impl TrackSource {
    /// Probes `path` and prepares a decoder for its default audio track.
    pub fn open(path: &Path) -> EngineResult<Self> {
        Self::from_reader(path.to_path_buf(), probe(path)?)
    }

    fn from_reader(path: PathBuf, reader: Box<dyn FormatReader>) -> EngineResult<Self> {
        let unsupported = |msg: &str| EngineError::new(EngineErrorKind::UnsupportedFormat, msg);
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| unsupported("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| unsupported("track has no audio codec parameters"))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())?;
        let codec = decoder.codec_info().short_name.to_string();
        let channels = params
            .channels
            .as_ref()
            .map(|c| c.count())
            .ok_or_else(|| unsupported("unknown channel count"))?;
        let format = SourceFormat {
            sample_rate: params
                .sample_rate
                .filter(|rate| SAMPLE_RATES.contains(rate))
                .ok_or_else(|| unsupported("missing or implausible sample rate"))?,
            channels: u16::try_from(channels).map_err(|_| unsupported("too many channels"))?,
            bits_per_sample: lossless_bits(params, &codec),
            total_frames: track.num_frames,
            codec,
        };
        let (track_id, time_base) = (track.id, track.time_base);
        Ok(Self {
            path,
            reader,
            decoder,
            track_id,
            time_base,
            format,
            seek_target: None,
            pending: Vec::new(),
            scratch: Vec::new(),
            ended: false,
        })
    }

    pub fn format(&self) -> &SourceFormat {
        &self.format
    }

    /// Appends the next decoded audio (interleaved) to `out`.
    /// Returns the number of frames appended; 0 means end of stream.
    pub fn read_into(&mut self, out: &mut Vec<f64>) -> EngineResult<usize> {
        let ch = usize::from(self.format.channels);
        if !self.pending.is_empty() {
            out.extend_from_slice(&self.pending);
            let frames = self.pending.len() / ch;
            self.pending.clear();
            return Ok(frames);
        }
        while let Some((start, frames)) = self.decode_next()? {
            let skip = self.frames_to_skip(start, frames);
            if skip < frames {
                out.extend_from_slice(&self.scratch[skip * ch..frames * ch]);
                return Ok(frames - skip);
            }
        }
        Ok(0)
    }

    /// Frames of a packet starting at `start` that precede the seek target.
    fn frames_to_skip(&mut self, start: u64, frames: usize) -> usize {
        let Some(target) = self.seek_target else {
            return 0;
        };
        let skip = target.saturating_sub(start).min(frames as u64) as usize;
        if skip < frames {
            self.seek_target = None;
        }
        skip
    }

    /// Decodes the next packet of our track into `scratch`.
    /// Returns (first frame position, frame count), or `None` at the end.
    fn decode_next(&mut self) -> EngineResult<Option<(u64, usize)>> {
        while !self.ended {
            let Some(packet) = self.next_packet()? else {
                break;
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let start = self.packet_start(&packet);
            let buf = match self.decoder.decode(&packet) {
                Ok(buf) => buf,
                Err(SymphoniaError::DecodeError(msg)) => {
                    log::warn!(
                        "{}: skipping undecodable packet: {msg}",
                        self.path.display()
                    );
                    continue;
                }
                Err(SymphoniaError::IoError(err)) => {
                    log::warn!("{}: skipping unreadable packet: {err}", self.path.display());
                    continue;
                }
                Err(err) => return Err(err.into()),
            };
            let frames = buf.frames();
            self.scratch.resize(buf.samples_interleaved(), 0.0);
            buf.copy_to_slice_interleaved(&mut self.scratch[..]);
            if frames > 0 {
                return Ok(Some((start, frames)));
            }
        }
        Ok(None)
    }

    fn next_packet(&mut self) -> EngineResult<Option<Packet>> {
        match self.reader.next_packet() {
            Ok(Some(packet)) => Ok(Some(packet)),
            Ok(None) => {
                self.ended = true;
                Ok(None)
            }
            Err(SymphoniaError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
                log::warn!("{}: file is truncated", self.path.display());
                self.ended = true;
                Ok(None)
            }
            Err(err) => Err(err.into()),
        }
    }

    /// Position of the first frame the decoder outputs for `packet`.
    fn packet_start(&self, packet: &Packet) -> u64 {
        let trim = i64::try_from(packet.trim_start.get()).unwrap_or(i64::MAX);
        self.ts_to_frame(packet.pts.get().saturating_add(trim))
    }

    /// Sample-accurate seek: the next `read_into` starts exactly at `frame`
    /// (within the container's timestamp precision). Seeking at or past
    /// the end leaves the source at end of stream.
    pub fn seek_to_frame(&mut self, frame: u64) -> EngineResult<()> {
        self.pending.clear();
        self.seek_target = None;
        if self.ended {
            // Some readers (MP4, MKV) cannot seek once they hit the end.
            self.reopen()?;
        }
        match self.seek_aligned(frame) {
            Ok(()) => Ok(()),
            Err(err) => {
                log::warn!("{}: seek failed ({err}), reopening", self.path.display());
                self.reopen()?;
                self.seek_aligned(frame)
            }
        }
    }

    fn reopen(&mut self) -> EngineResult<()> {
        let fresh = Self::from_reader(self.path.clone(), probe(&self.path)?)?;
        *self = fresh;
        Ok(())
    }

    /// Seeks at or before `frame`, backing off while the container lands
    /// after it, then keeps the decoded audio from `frame` onwards.
    fn seek_aligned(&mut self, frame: u64) -> EngineResult<()> {
        let lossy = self.format.bits_per_sample.is_none();
        let mut backoff = if lossy { LOSSY_PREROLL_FRAMES } else { 0 };
        for attempt in 1..=SEEK_ATTEMPTS {
            let from = frame.saturating_sub(backoff);
            let can_retry = from > 0 && attempt < SEEK_ATTEMPTS;
            let landed = if self.seek_container(from)? {
                self.decode_next()?
            } else {
                None
            };
            let Some((start, frames)) = landed else {
                // Past the end, or the container overshot near the end
                // (MKV): retry earlier; real past-end seeks skip everything.
                if can_retry {
                    backoff = backoff * 2 + 4096;
                    continue;
                }
                self.ended = true;
                return Ok(());
            };
            if start > frame && can_retry {
                backoff = backoff * 2 + (start - frame) + 4096;
                continue;
            }
            if start > frame {
                log::warn!(
                    "{}: seek landed {} frames late",
                    self.path.display(),
                    start - frame
                );
            }
            self.seek_target = Some(frame);
            let ch = usize::from(self.format.channels);
            let skip = self.frames_to_skip(start, frames);
            self.pending
                .extend_from_slice(&self.scratch[skip * ch..frames * ch]);
            return Ok(());
        }
        Ok(())
    }

    /// Asks the container to seek; `false` when the target is out of range.
    fn seek_container(&mut self, frame: u64) -> EngineResult<bool> {
        let Some(ts) = self.frame_to_ts(frame) else {
            self.ended = true;
            return Ok(false);
        };
        let to = SeekTo::Timestamp {
            ts,
            track_id: self.track_id,
        };
        match self.reader.seek(SeekMode::Accurate, to) {
            Ok(_) => {
                self.decoder.reset();
                self.ended = false;
                Ok(true)
            }
            // Seeking exactly to the end makes some readers (FLAC) hit EOF.
            Err(SymphoniaError::SeekError(SeekErrorKind::OutOfRange)) => {
                self.ended = true;
                Ok(false)
            }
            Err(SymphoniaError::IoError(err)) if err.kind() == io::ErrorKind::UnexpectedEof => {
                self.ended = true;
                Ok(false)
            }
            Err(err) => Err(err.into()),
        }
    }

    /// (frames per timestamp unit) as a ratio: numer * rate / denom.
    fn time_base_parts(&self) -> (u128, u128) {
        let rate = u128::from(self.format.sample_rate);
        match self.time_base {
            Some(tb) => (
                u128::from(tb.numer.get()) * rate,
                u128::from(tb.denom.get()),
            ),
            None => (1, 1),
        }
    }

    /// Timestamp at or before `frame` (rounded down); `None` if unrepresentable.
    fn frame_to_ts(&self, frame: u64) -> Option<Timestamp> {
        let (num, den) = self.time_base_parts();
        i64::try_from(u128::from(frame) * den / num)
            .ok()
            .map(Timestamp::new)
    }

    /// Nearest frame for a timestamp; negative timestamps clamp to 0.
    fn ts_to_frame(&self, ts: i64) -> u64 {
        let (num, den) = self.time_base_parts();
        let ts = u128::try_from(ts).unwrap_or(0);
        u64::try_from((ts * num + den / 2) / den).unwrap_or(u64::MAX)
    }
}
