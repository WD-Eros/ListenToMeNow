//! Decoding: file probing, packet decoding to f64, accurate seek, and the
//! decoder thread (ADR-0001, D1, D5, D6).
//!
//! The decoder thread owns every file handle and the stream's producer side.
//! It talks to its controller through two channels:
//! - `DecoderCmd` in: play, seek, the next track, a new stream, stop;
//! - `DecoderEvent` out: segments queued, requests (`NeedNext`,
//!   `NeedStream`), skipped tracks, end markers.
//!
//! Gapless: when the current track ends, the next one (opened in advance)
//! continues in the same ring with a `Segment` marker at the exact frame.
//! If its format does not fit the stream, an `End(Reconfigure)` marker is
//! pushed instead and the controller is asked for a new stream.

pub mod convert;
pub mod resample;
mod sink;
pub mod source;
mod worker;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use crate::error::EngineError;
use crate::output::protocol::{EndReason, StreamWriter};
pub use source::{SourceFormat, TrackSource};

/// Token of the placeholder `Segment` that precedes an `End` pushed right
/// after a flush (the renderer only stops discarding at a `Segment`).
/// Controllers must never assign it to a track.
pub const NO_TRACK: u16 = u16::MAX;

/// Commands to the decoder thread. Answers name the request they answer
/// (`after`, `token`, `of`): a stale answer, overtaken by a later `Play`,
/// is ignored instead of being applied to the wrong track.
#[derive(Debug)]
pub enum DecoderCmd {
    /// Discards what is buffered and starts `path` at `start_frame`
    /// (start of playback, skip, or a seek into another track).
    Play {
        token: u16,
        path: PathBuf,
        start_frame: u64,
    },
    /// Seeks the track that segment `of` belongs to, if that track is still
    /// being decoded; the new segment gets `token`. Otherwise answered with
    /// `SeekIgnored`, and the controller sends `Play` instead.
    Seek {
        of: u16,
        token: u16,
        frame: u64,
    },
    /// Answer to `NeedNext { after }`: the track that follows.
    SetNext {
        after: u16,
        token: u16,
        path: PathBuf,
    },
    /// Answer to `NeedNext { after }`: nothing follows, end the queue there.
    NoNext {
        after: u16,
    },
    /// Answer to `NeedStream { token }`: the stream to decode into, and
    /// which source rates it takes (resampled when they differ from the
    /// stream's rate).
    Attach {
        token: u16,
        writer: StreamWriter,
        accepts: SourceRates,
    },
    Stop,
}

/// Source rates a stream takes. Tracks at other rates need a new stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceRates {
    /// One source rate (desktop: the stream was opened for it, D4).
    Only(u32),
    /// Any rate, resampled to the stream rate (Android mixer rate, D4).
    Any,
}

/// Events from the decoder thread, in the order things happened.
#[derive(Debug)]
pub enum DecoderEvent {
    /// A `Segment` marker for `token` was queued at stream frame `at`; it
    /// starts at frame `start_frame` of the track. Units differ when the
    /// stream is resampled: `at` and the playhead count stream (output-rate)
    /// frames, `start_frame` counts track frames. Track position =
    /// `start_frame + playhead_frames * track_rate / stream_rate`.
    SegmentQueued {
        token: u16,
        at: u64,
        start_frame: u64,
        format: SourceFormat,
    },
    /// The track of segment `after` started decoding: which track follows?
    /// Answer with `SetNext` or `NoNext`.
    NeedNext { after: u16 },
    /// Track `token` needs a stream that fits `format` (there is none yet,
    /// or the current one does not fit). Answer with `Attach`.
    NeedStream { token: u16, format: SourceFormat },
    /// Track `token` could not be opened, seeked or decoded; it was skipped.
    TrackFailed { token: u16, error: EngineError },
    /// `Seek { token }` did not apply: its track is no longer being decoded.
    SeekIgnored { token: u16 },
    /// An `End` marker for stream frame `at` is in the ring, after every
    /// frame of the stream. Sent at once (with `at == 0`) when the queue
    /// ends while there is no stream.
    Ended { at: u64, reason: EndReason },
}

/// Where the decoder thread sends its events.
pub type Emit = Box<dyn Fn(DecoderEvent) -> bool + Send>;

/// Owner side of the decoder thread. Dropping it stops the thread.
pub struct DecoderHandle {
    commands: Sender<DecoderCmd>,
    thread: Option<JoinHandle<()>>,
}

impl DecoderHandle {
    /// Starts the decoder thread; events are sent to `events`.
    pub fn spawn(events: Sender<DecoderEvent>) -> io::Result<Self> {
        Self::spawn_with(Box::new(move |event| events.send(event).is_ok()))
    }

    /// Starts the decoder thread; each event is passed to `events`, which
    /// returns false once nobody listens.
    pub fn spawn_with(events: Emit) -> io::Result<Self> {
        let (commands, inbox) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("ltmn-decoder".into())
            .spawn(move || worker::Worker::new(events).run(&inbox))?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }

    /// Sends a command. Fails only if the thread has stopped.
    pub fn send(&self, cmd: DecoderCmd) -> Result<(), DecoderStopped> {
        self.commands.send(cmd).map_err(|_| DecoderStopped)
    }
}

impl Drop for DecoderHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(DecoderCmd::Stop); // fails if already gone
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                log::error!("decoder thread panicked");
            }
        }
    }
}

/// The decoder thread is no longer running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("decoder thread stopped")]
pub struct DecoderStopped;
