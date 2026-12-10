//! The decoder's side of one output stream (ADR-0001, D4, D5, D6): the
//! producer rings, markers not yet pushed, audio not yet pushed, and the
//! resampler between track rate and stream rate.
//!
//! Ordering rules:
//! - a marker is pushed only once every frame before it is in the ring
//!   (`at == write_pos`). Frames are pushed up to the next marker, never
//!   past it. With a resampler, a track boundary falls at a future output
//!   frame, and a stale marker can never sit ahead of the ring;
//! - after a flush, the first marker is a `Segment` (a `NO_TRACK`
//!   placeholder if the stream ends there), because the renderer discards
//!   everything up to the first `Segment` at or after the flush point.

use std::collections::VecDeque;
use std::sync::mpsc::Sender;

use super::convert::ChannelMap;
use super::resample::StreamResampler;
use super::{DecoderEvent, SourceFormat, SourceRates, NO_TRACK};
use crate::error::EngineResult;
use crate::output::protocol::{EndReason, Marker, StreamWriter};

/// What `push_step` achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Push {
    /// Something was pushed into the rings.
    Progress,
    /// A ring is full.
    Blocked,
    /// Everything queued is in the rings: decode more to continue.
    NeedInput,
}

pub(super) struct Sink {
    writer: StreamWriter,
    accepts: SourceRates,
    markers: VecDeque<Marker>,
    /// Interleaved stream-rate audio not yet pushed, from `pos` on.
    queued: Vec<f64>,
    pos: usize,
    resampler: Option<StreamResampler>,
    /// Stream frame of the resampler's output frame 0.
    origin: u64,
    /// A flush was requested and no `Segment` has been queued since.
    flushed: bool,
}

impl Sink {
    pub(super) fn new(writer: StreamWriter, accepts: SourceRates) -> Self {
        Self {
            writer,
            accepts,
            markers: VecDeque::new(),
            queued: Vec::new(),
            pos: 0,
            resampler: None,
            origin: 0,
            flushed: false,
        }
    }

    /// The channel map that plays `format` in this stream, if it fits.
    pub(super) fn fits(&self, format: &SourceFormat) -> Option<ChannelMap> {
        let rate_ok = match self.accepts {
            SourceRates::Only(rate) => rate == format.sample_rate,
            SourceRates::Any => true,
        };
        let channels = u16::try_from(self.writer.channels()).ok()?;
        ChannelMap::between(format.channels, channels).filter(|_| rate_ok)
    }

    /// Prepares the path for a track at `rate`. Same rate as the running
    /// resampler: it continues untouched (gapless, bit-identical to the
    /// unsplit signal). Otherwise its tail is flushed exactly first.
    pub(super) fn begin_track(&mut self, rate: u32) -> EngineResult<()> {
        let stream_rate = self.writer.sample_rate();
        if self.resampler.as_ref().is_some_and(|r| r.rate_in() == rate) {
            return Ok(());
        }
        self.finish_resampler()?;
        if rate != stream_rate {
            let resampler = StreamResampler::new(rate, stream_rate, self.writer.channels())?;
            self.origin = self.next_position();
            self.resampler = Some(resampler);
        }
        Ok(())
    }

    pub(super) fn resampling(&self) -> bool {
        self.resampler.is_some()
    }

    /// Stream frame where the next input frame will be heard.
    pub(super) fn next_position(&self) -> u64 {
        match &self.resampler {
            Some(r) => self.origin + r.output_position(),
            None => self.writer.write_pos() + self.queued_frames(),
        }
    }

    /// Queues track-rate audio (already in the stream's channel layout).
    pub(super) fn write(&mut self, input: &[f64]) -> EngineResult<()> {
        self.compact();
        match self.resampler.as_mut() {
            Some(r) => r.process(input, &mut self.queued),
            None => {
                self.queued.extend_from_slice(input);
                Ok(())
            }
        }
    }

    /// Queues a `Segment` at the next position; returns where it is.
    pub(super) fn queue_segment(&mut self, token: u16, format: &SourceFormat) -> u64 {
        let at = self.next_position();
        self.markers.push_back(Marker::Segment {
            at,
            token,
            source_bits: format.bits_per_sample.and_then(|b| u8::try_from(b).ok()),
            resampling: self.resampling(),
        });
        self.flushed = false;
        at
    }

    /// Flushes the resampler tail and queues an `End` after the last frame.
    /// The End is queued even if the flush fails (the tail is lost then),
    /// so the controller always sees the stream end.
    pub(super) fn queue_end(&mut self, reason: EndReason) -> EngineResult<()> {
        let flushed_tail = self.finish_resampler();
        let at = self.next_position();
        if self.flushed {
            // Without a Segment first, the renderer would discard this End.
            self.markers.push_back(Marker::Segment {
                at,
                token: NO_TRACK,
                source_bits: None,
                resampling: false,
            });
            self.flushed = false;
        }
        self.markers.push_back(Marker::End { at, reason });
        flushed_tail
    }

    /// Drops everything not yet rendered (seek, skip): queued audio and
    /// markers, and through `flush_to` what is already in the ring.
    pub(super) fn flush(&mut self) {
        self.writer.request_flush();
        self.flushed = true;
        self.markers.clear();
        self.queued.clear();
        self.pos = 0;
        if let Some(r) = self.resampler.as_mut() {
            r.reset();
        }
        self.origin = self.writer.write_pos();
    }

    /// Pushes due markers, then frames up to the next marker.
    pub(super) fn push_step(&mut self, events: &Sender<DecoderEvent>) -> Push {
        let mut progress = false;
        while let Some(&marker) = self.markers.front() {
            if marker.at() > self.writer.write_pos() {
                break;
            }
            if !self.writer.push_marker(marker) {
                return Push::Blocked;
            }
            self.markers.pop_front();
            progress = true;
            if let Marker::End { at, reason } = marker {
                // Sent once the marker is in the ring: every frame before
                // it is there too, so the stream can be drained.
                if events.send(DecoderEvent::Ended { at, reason }).is_err() {
                    log::debug!("decoder event dropped: controller is gone");
                }
            }
        }
        let ch = self.writer.channels();
        let mut frames = self.queued_frames();
        if let Some(next) = self.markers.front() {
            frames = frames.min(next.at() - self.writer.write_pos());
        }
        if frames > 0 {
            let end = self.pos + frames as usize * ch;
            let pushed = self.writer.push_frames(&self.queued[self.pos..end]);
            self.pos += pushed * ch;
            return if pushed > 0 {
                Push::Progress
            } else {
                Push::Blocked
            };
        }
        if progress {
            Push::Progress
        } else if self.queued_frames() > 0 {
            Push::Blocked // waiting for a marker that cannot be pushed yet
        } else {
            Push::NeedInput
        }
    }

    fn finish_resampler(&mut self) -> EngineResult<()> {
        if let Some(mut r) = self.resampler.take() {
            self.compact();
            r.finish(&mut self.queued)?;
        }
        Ok(())
    }

    fn queued_frames(&self) -> u64 {
        ((self.queued.len() - self.pos) / self.writer.channels()) as u64
    }

    /// Drops the already-pushed front of `queued`.
    fn compact(&mut self) {
        if self.pos > 0 {
            self.queued.drain(..self.pos);
            self.pos = 0;
        }
    }
}
