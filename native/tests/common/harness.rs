//! Drives the decoder thread into manual outputs and answers its requests
//! the way the engine's controller will (ADR-0001, D1, D5).
//!
//! Tokens are queue indices: `NeedNext { after: i }` is answered with
//! track `i + 1`, or `NoNext` past the end. Full blocks are rendered only
//! once they are buffered, so a slow decoder never shows up as an underrun.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use rust_lib_listen_to_me_now::decode::{DecoderCmd, DecoderEvent, DecoderHandle, SourceRates};
use rust_lib_listen_to_me_now::error::EngineErrorKind;
use rust_lib_listen_to_me_now::output::null_backend::ManualOutput;
use rust_lib_listen_to_me_now::output::protocol::{stream_channel, unpack_playhead, EndReason};
use rust_lib_listen_to_me_now::output::quantize::OutputSample;

pub const BLOCK: usize = 512;
const TIMEOUT: Duration = Duration::from_secs(30);

pub struct Harness<T: OutputSample> {
    decoder: DecoderHandle,
    events: Receiver<DecoderEvent>,
    paths: Vec<PathBuf>,
    stream_channels: fn(u16) -> u16,
    /// Source rate -> (stream rate, rates the stream accepts).
    stream_rate: fn(u32) -> (u32, SourceRates),
    out: Option<ManualOutput<T>>,
    /// Interleaved output of the current stream, as rendered.
    pub rendered: Vec<T>,
    /// Finished streams, each cut at its End marker.
    pub streams: Vec<Vec<T>>,
    /// (token, stream frame) of every queued segment, in order.
    pub segments: Vec<(u16, u64)>,
    pub failed: Vec<(u16, EngineErrorKind)>,
    pub xruns: u32,
    pub seeks_ignored: Vec<u16>,
    end_of_queue: bool,
    /// (rate, channels) of the stream requested by `NeedStream`, opened
    /// once the old stream's End marker is in its ring.
    requested: Option<(u16, u32, u16, SourceRates)>,
}

impl<T: OutputSample + Copy> Harness<T> {
    /// Starts track 0. `stream_channels` maps a source channel count to the
    /// stream's (the device's) channel count.
    pub fn start(paths: Vec<PathBuf>, stream_channels: fn(u16) -> u16) -> Self {
        Self::start_with(paths, stream_channels, |rate| {
            (rate, SourceRates::Only(rate))
        })
    }

    /// Like `start`, with the stream rate chosen by `stream_rate` (a
    /// different rate means the decoder resamples).
    pub fn start_with(
        paths: Vec<PathBuf>,
        stream_channels: fn(u16) -> u16,
        stream_rate: fn(u32) -> (u32, SourceRates),
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let decoder = DecoderHandle::spawn(tx).expect("spawn decoder");
        let harness = Self {
            decoder,
            events,
            paths,
            stream_channels,
            stream_rate,
            out: None,
            rendered: Vec::new(),
            streams: Vec::new(),
            segments: Vec::new(),
            failed: Vec::new(),
            xruns: 0,
            seeks_ignored: Vec::new(),
            end_of_queue: false,
            requested: None,
        };
        harness.send(DecoderCmd::Play {
            token: 0,
            path: harness.paths[0].clone(),
            start_frame: 0,
        });
        harness
    }

    pub fn send(&self, cmd: DecoderCmd) {
        self.decoder.send(cmd).expect("decoder running");
    }

    /// Current (token, frames since segment start) of the playhead.
    pub fn playhead(&self) -> (u16, u64) {
        let out = self.out.as_ref().expect("a stream");
        unpack_playhead(out.shared().playhead.load(Ordering::Acquire))
    }

    /// Handles events and renders buffered blocks, one at a time, until
    /// `done` holds.
    pub fn run_until(&mut self, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + TIMEOUT;
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out");
            let ready = self
                .out
                .as_ref()
                .is_some_and(|out| out.buffered_frames() >= BLOCK);
            let event = if ready {
                self.events.try_recv().ok()
            } else {
                match self.events.recv_timeout(Duration::from_millis(1)) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => panic!("decoder stopped"),
                }
            };
            if let Some(event) = event {
                self.on_event(event);
            } else if ready {
                self.pull_block();
            }
        }
    }

    /// Plays to the end of the queue and returns every stream's output.
    pub fn finish(mut self) -> Self {
        self.run_until(|h| h.end_of_queue);
        self.close_stream();
        self
    }

    fn on_event(&mut self, event: DecoderEvent) {
        match event {
            DecoderEvent::NeedNext { after } => {
                let next = usize::from(after) + 1;
                let cmd = match self.paths.get(next) {
                    Some(path) => DecoderCmd::SetNext {
                        after,
                        token: u16::try_from(next).expect("small queue"),
                        path: path.clone(),
                    },
                    None => DecoderCmd::NoNext { after },
                };
                self.send(cmd);
            }
            DecoderEvent::NeedStream { token, format } => {
                let channels = (self.stream_channels)(format.channels);
                let (rate, accepts) = (self.stream_rate)(format.sample_rate);
                self.requested = Some((token, rate, channels, accepts));
                if self.out.is_none() {
                    self.open_stream();
                }
            }
            DecoderEvent::SegmentQueued { token, at, .. } => self.segments.push((token, at)),
            DecoderEvent::TrackFailed { token, error } => self.failed.push((token, error.kind)),
            DecoderEvent::SeekIgnored { token } => self.seeks_ignored.push(token),
            DecoderEvent::Ended { reason, .. } => {
                self.end_of_queue = reason == EndReason::EndOfQueue;
                if reason == EndReason::Reconfigure {
                    self.close_stream();
                    self.open_stream();
                }
            }
        }
    }

    fn pull_block(&mut self) {
        if let Some(out) = self.out.as_mut() {
            self.rendered.extend(out.pull(BLOCK));
        }
    }

    fn open_stream(&mut self) {
        let (token, rate, channels, accepts) = self.requested.take().expect("a requested stream");
        let (writer, reader) = stream_channel(rate, channels.into());
        self.out = Some(ManualOutput::new(reader, rate));
        self.send(DecoderCmd::Attach {
            token,
            writer,
            accepts,
        });
    }

    /// Renders the rest of the current stream, whose End marker is already
    /// in the ring. The tail is rendered one frame per callback so the
    /// output stops exactly at the marker.
    fn close_stream(&mut self) {
        let Some(mut out) = self.out.take() else {
            return;
        };
        let shared = std::sync::Arc::clone(out.shared());
        while out.buffered_frames() >= BLOCK {
            self.rendered.extend(out.pull(BLOCK));
        }
        // Fewer than BLOCK frames are left before the marker.
        for frames in 0.. {
            assert!(
                frames <= BLOCK,
                "End marker not reached after the buffered frames"
            );
            let frame = out.pull(1);
            if shared.stream_end.load(Ordering::Acquire) != 0 {
                break; // this frame is the silence after the marker
            }
            self.rendered.extend(frame);
        }
        self.streams.push(std::mem::take(&mut self.rendered));
        self.xruns += shared.xruns.load(Ordering::Acquire);
    }
}
