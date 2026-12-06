//! The decoder thread loop (ADR-0001, D1, D5, D6). See `decode/mod.rs` for
//! the command and event protocol.
//!
//! Ordering rules:
//! - markers are pushed before the frames they precede, and never before
//!   frames already queued: `markers` is drained first, then `mapped`, and
//!   only then is the next packet decoded;
//! - after a flush, the first marker is a `Segment` (a `NO_TRACK`
//!   placeholder if the stream ends there), because the renderer discards
//!   everything up to the first `Segment` at or after the flush point.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

use super::convert::ChannelMap;
use super::source::{SourceFormat, TrackSource};
use super::{DecoderCmd, DecoderEvent, NO_TRACK};
use crate::error::{EngineError, EngineErrorKind, EngineResult};
use crate::output::protocol::{EndReason, Marker, StreamWriter, MAX_CHANNELS};

/// How long the loop sleeps when it cannot make progress (ring full,
/// waiting for an answer). Commands wake it immediately.
const IDLE_WAIT: Duration = Duration::from_millis(20);

struct Track {
    /// Token of the latest segment.
    token: u16,
    /// Every segment token this track has had (seeks add one).
    tokens: Vec<u16>,
    source: TrackSource,
    start_frame: u64,
}

impl Track {
    fn new(token: u16, source: TrackSource, start_frame: u64) -> Self {
        Self {
            token,
            tokens: vec![token],
            source,
            start_frame,
        }
    }
}

/// A track being decoded into the stream.
struct Current {
    track: Track,
    map: ChannelMap,
}

/// What follows the current track.
enum Next {
    /// `NeedNext { after }` was sent; the answer has not arrived yet.
    Requested {
        after: u16,
    },
    Known(Box<Track>),
    Nothing,
}

pub(super) struct Worker {
    events: Sender<DecoderEvent>,
    writer: Option<StreamWriter>,
    current: Option<Current>,
    next: Next,
    /// A track that must start in a new stream (answer to `NeedStream`).
    waiting: Option<Track>,
    /// Markers not yet accepted by the marker ring.
    markers: VecDeque<Marker>,
    /// A flush was requested and no `Segment` has been queued since.
    flushed: bool,
    decoded: Vec<f64>,
    mapped: Vec<f64>,
    mapped_pos: usize,
}

impl Worker {
    pub(super) fn new(events: Sender<DecoderEvent>) -> Self {
        Self {
            events,
            writer: None,
            current: None,
            next: Next::Nothing,
            waiting: None,
            markers: VecDeque::new(),
            flushed: false,
            decoded: Vec::new(),
            mapped: Vec::new(),
            mapped_pos: 0,
        }
    }

    pub(super) fn run(mut self, inbox: &Receiver<DecoderCmd>) {
        loop {
            let cmd = if self.fill_step() {
                match inbox.try_recv() {
                    Ok(cmd) => Some(cmd),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match inbox.recv_timeout(IDLE_WAIT) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            match cmd {
                Some(DecoderCmd::Stop) => return,
                Some(cmd) => self.handle(cmd),
                None => {}
            }
        }
    }

    fn handle(&mut self, cmd: DecoderCmd) {
        match cmd {
            DecoderCmd::Play {
                token,
                path,
                start_frame,
            } => self.play(token, &path, start_frame),
            DecoderCmd::Seek { of, token, frame } => self.seek(of, token, frame),
            DecoderCmd::SetNext { after, token, path } if self.awaits_next(after) => {
                self.set_next(token, &path);
            }
            DecoderCmd::NoNext { after } if self.awaits_next(after) => self.set_no_next(),
            DecoderCmd::Attach { token, writer } if self.awaits_stream(token) => {
                self.attach(writer);
            }
            stale => log::debug!("stale decoder command ignored: {stale:?}"),
        }
    }

    fn awaits_next(&self, after: u16) -> bool {
        matches!(self.next, Next::Requested { after: a } if a == after)
    }

    fn awaits_stream(&self, token: u16) -> bool {
        self.waiting.as_ref().is_some_and(|t| t.token == token)
    }

    /// Pushes queued markers, then queued frames, then decodes one packet.
    /// Returns false when nothing could be done (idle or ring full).
    fn fill_step(&mut self) -> bool {
        let Some(writer) = self.writer.as_mut() else {
            return false;
        };
        while let Some(&marker) = self.markers.front() {
            if !writer.push_marker(marker) {
                return false;
            }
            self.markers.pop_front();
            if let Marker::End { at, reason } = marker {
                // Sent once the marker is in the ring: every frame before
                // it is there too, so the stream can be drained.
                emit(&self.events, DecoderEvent::Ended { at, reason });
            }
        }
        if self.mapped_pos < self.mapped.len() {
            let pushed = writer.push_frames(&self.mapped[self.mapped_pos..]);
            self.mapped_pos += pushed * writer.channels();
            return pushed > 0;
        }
        let Some(current) = self.current.as_mut() else {
            return false;
        };
        self.decoded.clear();
        match current.track.source.read_into(&mut self.decoded) {
            Ok(0) => self.track_finished(),
            Ok(_) => {
                current.map.apply(&mut self.decoded, &mut self.mapped);
                self.mapped_pos = 0;
            }
            Err(error) => {
                let token = current.track.token;
                self.emit(DecoderEvent::TrackFailed { token, error });
                self.track_finished();
            }
        }
        true
    }

    fn play(&mut self, token: u16, path: &Path, start_frame: u64) {
        self.discard_buffered();
        self.current = None;
        self.waiting = None;
        self.next = Next::Nothing;
        match open_at(path, start_frame) {
            Ok(source) => self.start(Track::new(token, source, start_frame)),
            Err(error) => self.skip_failed(token, error),
        }
    }

    fn seek(&mut self, of: u16, token: u16, frame: u64) {
        let owns = |track: &Track| track.tokens.contains(&of);
        if let Some(track) = self.waiting.as_mut().filter(|t| owns(t)) {
            // Not started yet: it will start at `frame` once a stream fits.
            // Asked again under the new token; an `Attach` for the old one
            // is now stale.
            if let Err(error) = track.source.seek_to_frame(frame) {
                let failed = track.token;
                self.waiting = None;
                self.skip_failed(failed, error);
                return;
            }
            track.token = token;
            track.tokens.push(token);
            track.start_frame = frame;
            let format = track.source.format().clone();
            self.emit(DecoderEvent::NeedStream { token, format });
            return;
        }
        if !self.current.as_ref().is_some_and(|c| owns(&c.track)) {
            self.emit(DecoderEvent::SeekIgnored { token });
            return;
        }
        let Some(mut current) = self.current.take() else {
            return;
        };
        let result = current.track.source.seek_to_frame(frame);
        self.discard_buffered();
        match result {
            Ok(()) => {
                current.track.token = token;
                current.track.tokens.push(token);
                current.track.start_frame = frame;
                self.queue_segment(&current.track);
                self.current = Some(current);
            }
            Err(error) => {
                let failed = current.track.token;
                self.emit(DecoderEvent::TrackFailed {
                    token: failed,
                    error,
                });
                self.track_finished();
            }
        }
    }

    fn set_next(&mut self, token: u16, path: &Path) {
        let source = match TrackSource::open(path) {
            Ok(source) => source,
            Err(error) => return self.skip_failed(token, error),
        };
        let track = Track::new(token, source, 0);
        if self.current.is_none() && self.waiting.is_none() {
            // The previous track already finished: continue right away.
            self.start(track);
        } else {
            self.next = Next::Known(Box::new(track));
        }
    }

    fn set_no_next(&mut self) {
        if self.current.is_none() && self.waiting.is_none() {
            self.end_queue();
        } else {
            self.next = Next::Nothing;
        }
    }

    fn attach(&mut self, writer: StreamWriter) {
        // Whatever was queued for the old stream no longer applies.
        self.markers.clear();
        self.mapped.clear();
        self.mapped_pos = 0;
        self.flushed = false;
        self.writer = Some(writer);
        if let Some(track) = self.waiting.take() {
            self.start(track);
        }
    }

    /// Starts `track` in the current stream if it fits, otherwise ends the
    /// stream and asks for one that fits.
    fn start(&mut self, track: Track) {
        let format = track.source.format();
        if usize::from(format.channels) > MAX_CHANNELS {
            let error = EngineError::new(
                EngineErrorKind::UnsupportedChannelLayout,
                format!("{} channels (at most {MAX_CHANNELS})", format.channels),
            );
            return self.skip_failed(track.token, error);
        }
        let map = self.writer.as_ref().and_then(|w| fits(w, format));
        let Some(map) = map else {
            if let Some(writer) = self.writer.as_ref() {
                let at = writer.write_pos();
                self.queue_end(at, EndReason::Reconfigure);
            }
            let format = format.clone();
            self.emit(DecoderEvent::NeedStream {
                token: track.token,
                format,
            });
            self.next = Next::Nothing;
            self.waiting = Some(track);
            return;
        };
        self.queue_segment(&track);
        self.ask_next(track.token);
        self.current = Some(Current { track, map });
    }

    /// The current track ended or failed: hand off to the next one.
    fn track_finished(&mut self) {
        self.current = None;
        match std::mem::replace(&mut self.next, Next::Nothing) {
            Next::Known(track) => self.start(*track),
            Next::Nothing => self.end_queue(),
            pending @ Next::Requested { .. } => self.next = pending, // the answer continues
        }
    }

    /// Reports a track that cannot play and asks what follows it.
    fn skip_failed(&mut self, token: u16, error: EngineError) {
        self.emit(DecoderEvent::TrackFailed { token, error });
        self.ask_next(token);
    }

    fn ask_next(&mut self, after: u16) {
        self.next = Next::Requested { after };
        self.emit(DecoderEvent::NeedNext { after });
    }

    fn end_queue(&mut self) {
        self.next = Next::Nothing;
        match self.writer.as_ref() {
            Some(writer) => {
                let at = writer.write_pos();
                self.queue_end(at, EndReason::EndOfQueue);
            }
            None => self.emit(DecoderEvent::Ended {
                at: 0,
                reason: EndReason::EndOfQueue,
            }),
        }
    }

    fn queue_segment(&mut self, track: &Track) {
        let Some(writer) = self.writer.as_ref() else {
            return;
        };
        let at = writer.write_pos();
        let format = track.source.format();
        self.markers.push_back(Marker::Segment {
            at,
            token: track.token,
            source_bits: format.bits_per_sample.and_then(|b| u8::try_from(b).ok()),
            resampling: false,
        });
        self.flushed = false;
        self.emit(DecoderEvent::SegmentQueued {
            token: track.token,
            at,
            start_frame: track.start_frame,
            format: format.clone(),
        });
    }

    fn queue_end(&mut self, at: u64, reason: EndReason) {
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
    }

    /// Drops everything not yet rendered: buffered frames, pending markers,
    /// and (through `flush_to`) what is already in the ring.
    fn discard_buffered(&mut self) {
        if let Some(writer) = self.writer.as_ref() {
            writer.request_flush();
            self.flushed = true;
        }
        self.markers.clear();
        self.mapped.clear();
        self.mapped_pos = 0;
    }

    fn emit(&self, event: DecoderEvent) {
        emit(&self.events, event);
    }
}

fn emit(events: &Sender<DecoderEvent>, event: DecoderEvent) {
    if events.send(event).is_err() {
        log::debug!("decoder event dropped: controller is gone");
    }
}

fn open_at(path: &Path, start_frame: u64) -> EngineResult<TrackSource> {
    let mut source = TrackSource::open(path)?;
    if start_frame > 0 {
        source.seek_to_frame(start_frame)?;
    }
    Ok(source)
}

/// The channel map that plays `format` in `writer`'s stream, if it fits.
/// Until resampling lands (step 6), the rates must match exactly.
fn fits(writer: &StreamWriter, format: &SourceFormat) -> Option<ChannelMap> {
    if format.sample_rate != writer.sample_rate() {
        return None;
    }
    ChannelMap::between(format.channels, u16::try_from(writer.channels()).ok()?)
}
