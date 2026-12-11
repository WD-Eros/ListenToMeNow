//! The control actor (ADR-0001, D1): state machine and API commands.
//! Decoder events and the periodic watch of the callback are in
//! `watch.rs`.
//!
//! Decoder events about forgotten tokens are stale and ignored (see
//! `queue.rs`). Events without a token (`Ended`) are not trusted at all:
//! the ends of streams are read from the callback's `stream_end`, which a
//! flush clears, once the decoder has shown it handled the latest jump.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::events::{frames_to_ms, EngineEvent, EventSink, OutputInfo, PlaybackState, TrackInfo};
use super::output::Output;
use super::queue::Queue;
use super::{Command, ControlMsg};
use crate::decode::{DecoderCmd, DecoderHandle, SourceFormat};
use crate::error::{EngineError, EngineErrorKind};
use crate::output::DeviceProvider;

/// How often the callback's atomics are polled.
pub(super) const TICK: Duration = Duration::from_millis(25);
/// `Position` rate while playing (D6: 10 Hz).
pub(super) const POSITION_EVERY: Duration = Duration::from_millis(100);
/// Below this position, "previous" goes to the previous track.
const RESTART_THRESHOLD_MS: u32 = 3_000;

/// A segment the decoder queued: where a track (re)starts in the stream.
pub(super) struct Segment {
    pub index: usize,
    pub start_frame: u64,
    pub format: SourceFormat,
    /// Stream rate when it was queued.
    pub stream_rate: u32,
    /// Queue order: segments between two heard ones were played too.
    pub seq: u64,
}

/// What the UI was last told.
#[derive(Default)]
pub(super) struct Shown {
    pub token: u16,
    pub index: Option<usize>,
    pub position_ms: u32,
    pub track: Option<TrackInfo>,
    pub output: Option<OutputInfo>,
    pub position_at: Option<Instant>,
    /// `Segment::seq` of the latest heard segment.
    pub seq: u64,
}

pub(super) struct Control {
    pub inbox: Sender<ControlMsg>,
    pub sink: Option<Box<dyn EventSink>>,
    pub out: Output,
    pub decoder: Option<DecoderHandle>,
    pub queue: Queue,
    pub segments: HashMap<u16, Segment>,
    /// Formats of the queue items seen so far (for seeks).
    pub formats: HashMap<usize, SourceFormat>,
    /// A stream requested by the decoder, opened once the old one ended.
    pub pending: Option<(u16, SourceFormat)>,
    /// The decoder sent an event about a token issued since the last jump.
    pub settled: bool,
    pub state: PlaybackState,
    pub want_play: bool,
    pub shown: Shown,
    pub last_device_failure: Option<Instant>,
    /// Recent routine disconnects (route changes), to catch a device that
    /// keeps dropping out.
    pub route_changes: Vec<Instant>,
    /// Cleared when the decoder is retired: its later events are dropped.
    pub decoder_alive: Option<Arc<AtomicBool>>,
    /// Order in which segments were queued (see `Segment::seq`).
    pub segment_seq: u64,
}

impl Control {
    pub fn new(devices: Box<dyn DeviceProvider>, inbox: Sender<ControlMsg>) -> Self {
        Self {
            inbox,
            sink: None,
            out: Output::new(devices),
            decoder: None,
            queue: Queue::default(),
            segments: HashMap::new(),
            formats: HashMap::new(),
            pending: None,
            settled: false,
            state: PlaybackState::Idle,
            want_play: false,
            shown: Shown::default(),
            last_device_failure: None,
            route_changes: Vec::new(),
            decoder_alive: None,
            segment_seq: 0,
        }
    }

    pub fn run(mut self, messages: &Receiver<ControlMsg>) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match messages.recv_timeout(wait) {
                Ok(ControlMsg::Api(command)) => self.command(command),
                Ok(ControlMsg::Decoder(event)) => self.decoder_event(event),
                Ok(ControlMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= next_tick {
                self.tick();
                next_tick = Instant::now() + TICK;
            }
        }
        self.out.close();
        self.retire_decoder();
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::SetQueue {
                paths,
                start_index,
                autoplay,
            } => {
                self.queue.replace(paths, start_index);
                self.formats.clear();
                self.shown.index = None;
                self.shown.track = None;
                self.want_play = autoplay;
                if let Err(err) = self.out.set_playing(autoplay) {
                    return self.device_failed(err);
                }
                self.jump(start_index, 0, false);
                if !autoplay {
                    self.set_state(PlaybackState::Paused);
                }
            }
            Command::Play => self.play(),
            Command::Pause => self.pause(),
            Command::Stop => self.stop(),
            Command::Seek { position_ms } => self.seek(position_ms),
            Command::SkipNext => self.skip_next(),
            Command::SkipPrevious => self.skip_previous(),
            Command::SetVolume(gain) => {
                self.out.set_gain(gain);
                self.refresh_output();
            }
            Command::SetOutputDevice(id) => {
                let resume = self.out.is_open().then(|| self.heard_frame());
                self.out.set_device(id);
                if let Some(frame) = resume {
                    self.jump(self.current_index(), frame, true);
                }
            }
            Command::Subscribe(sink) => {
                self.sink = Some(sink);
                self.replay();
            }
        }
    }

    fn play(&mut self) {
        match self.state {
            PlaybackState::Idle => self.error(EngineErrorKind::InvalidArgument, "queue is empty"),
            PlaybackState::Playing | PlaybackState::Buffering => {}
            PlaybackState::Stopped => {
                self.want_play = true;
                self.jump(self.queue.current(), 0, true);
            }
            PlaybackState::Paused => {
                self.want_play = true;
                if let Err(err) = self.out.set_playing(true) {
                    return self.device_failed(err);
                }
                if self.pending.is_some() && !self.out.is_open() {
                    self.open_pending();
                }
                let heard = self.shown.token != 0;
                self.set_state(if heard {
                    PlaybackState::Playing
                } else {
                    PlaybackState::Buffering
                });
            }
        }
    }

    fn pause(&mut self) {
        if matches!(
            self.state,
            PlaybackState::Playing | PlaybackState::Buffering
        ) {
            self.want_play = false;
            if let Err(err) = self.out.set_playing(false) {
                return self.device_failed(err);
            }
            self.set_state(PlaybackState::Paused);
        }
    }

    pub fn stop(&mut self) {
        if self.state == PlaybackState::Idle {
            return;
        }
        self.teardown();
        self.want_play = false;
        self.shown.token = 0;
        self.shown.position_ms = 0;
        self.set_state(PlaybackState::Stopped);
    }

    /// Closes the stream and stops the decoder thread.
    pub fn teardown(&mut self) {
        self.out.close();
        self.retire_decoder();
        self.pending = None;
        self.segments.clear();
        self.queue.forget_tokens();
        // Late events of the old decoder (an `Ended` racing the stop) must
        // not count.
        self.settled = false;
    }

    /// Silences the decoder thread at once and lets it stop in the
    /// background: a thread stuck in file I/O never blocks control.
    fn retire_decoder(&mut self) {
        if let Some(alive) = self.decoder_alive.take() {
            alive.store(false, Ordering::Release);
        }
        if let Some(decoder) = self.decoder.take() {
            let spawned = std::thread::Builder::new()
                .name("ltmn-retire".into())
                .spawn(move || drop(decoder));
            if let Err(err) = spawned {
                log::warn!("could not retire the decoder in the background: {err}");
            }
        }
    }

    fn seek(&mut self, position_ms: u32) {
        if matches!(self.state, PlaybackState::Idle | PlaybackState::Stopped) {
            return;
        }
        let index = self.current_index();
        let Some(format) = self.formats.get(&index) else {
            return; // nothing decoded yet: nothing to seek in
        };
        let frame = super::events::ms_to_frames(position_ms, format.sample_rate);
        if format.total_frames.is_some_and(|total| frame >= total) {
            return self.skip_next();
        }
        self.jump(index, frame, false);
        self.shown.position_ms = position_ms;
        self.emit(EngineEvent::Position {
            queue_index: index as u32,
            position_ms,
        });
    }

    fn skip_next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        match self.queue.next_index(self.current_index()) {
            Some(next) => self.jump(next, 0, false),
            None => self.queue_ended(),
        }
    }

    fn skip_previous(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let index = self.current_index();
        let target = if self.shown.position_ms > RESTART_THRESHOLD_MS || index == 0 {
            index
        } else {
            index - 1
        };
        self.jump(target, 0, false);
    }

    /// Restarts decoding at `start_frame` of item `index`. A `hard` jump
    /// (or one without a decoder) closes the stream and starts a fresh
    /// decoder thread; otherwise the decoder flushes the stream with a fade.
    pub fn jump(&mut self, index: usize, start_frame: u64, hard: bool) {
        if hard || self.decoder.is_none() {
            self.teardown();
            match self.spawn_decoder() {
                Ok(decoder) => self.decoder = Some(decoder),
                Err(err) => return self.fatal(err),
            }
        }
        self.queue.set_current(index);
        self.queue.forget_tokens();
        self.segments.clear();
        self.pending = None;
        self.settled = false;
        self.out.forget_end();
        self.shown.token = 0;
        self.shown.seq = self.segment_seq;
        // Where the jump lands, until the callback says otherwise.
        let rate = self.formats.get(&index).map(|f| f.sample_rate);
        self.shown.position_ms = rate.map_or(0, |r| frames_to_ms(start_frame, r));
        let Some(path) = self.queue.path(index).map(|p| p.to_path_buf()) else {
            return;
        };
        let token = self.queue.issue(index);
        self.tell_decoder(DecoderCmd::Play {
            token,
            path,
            start_frame,
        });
        // A seek inside the track being played keeps `Playing`.
        let same_track = self.shown.index == Some(index) && self.state == PlaybackState::Playing;
        if self.want_play && !same_track {
            self.set_state(PlaybackState::Buffering);
        }
    }

    fn spawn_decoder(&mut self) -> Result<DecoderHandle, EngineError> {
        let inbox = self.inbox.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let open = Arc::clone(&alive);
        let decoder = DecoderHandle::spawn_with(Box::new(move |event| {
            open.load(Ordering::Acquire) && inbox.send(ControlMsg::Decoder(event)).is_ok()
        }))
        .map_err(|err| EngineError::new(EngineErrorKind::Internal, err.to_string()))?;
        self.decoder_alive = Some(alive);
        Ok(decoder)
    }

    pub fn tell_decoder(&mut self, cmd: DecoderCmd) {
        let sent = self.decoder.as_ref().map(|d| d.send(cmd));
        if !matches!(sent, Some(Ok(()))) {
            self.fatal(EngineError::new(
                EngineErrorKind::EngineUnavailable,
                "decoder thread stopped",
            ));
        }
    }

    /// The queue item being heard, or about to be.
    pub fn current_index(&self) -> usize {
        self.queue.current()
    }

    /// Track frame being heard, for restarting at the same place.
    pub fn heard_frame(&self) -> u64 {
        let rate = self
            .formats
            .get(&self.current_index())
            .map(|f| f.sample_rate);
        rate.map_or(0, |r| {
            super::events::ms_to_frames(self.shown.position_ms, r)
        })
    }

    pub fn queue_ended(&mut self) {
        self.teardown();
        self.want_play = false;
        self.queue.set_current(0);
        self.shown.token = 0;
        self.shown.position_ms = 0;
        self.emit(EngineEvent::QueueEnded);
        self.set_state(PlaybackState::Stopped);
    }

    pub fn set_state(&mut self, state: PlaybackState) {
        if self.state != state {
            self.state = state;
            self.emit(EngineEvent::StateChanged { state });
        }
    }

    pub fn emit(&mut self, event: EngineEvent) {
        if let Some(sink) = &self.sink {
            if !sink.send(event) {
                self.sink = None;
            }
        }
    }

    pub fn error(&mut self, kind: EngineErrorKind, message: &str) {
        self.emit(EngineEvent::Error {
            kind,
            message: message.to_owned(),
            queue_index: None,
        });
    }

    /// Something the engine cannot recover from: report and stop.
    pub fn fatal(&mut self, err: EngineError) {
        self.emit(EngineEvent::Error {
            kind: err.kind,
            message: err.message,
            queue_index: Some(self.current_index() as u32),
        });
        self.stop();
    }

    /// Replays what a new subscriber needs to draw the player.
    fn replay(&mut self) {
        let state = self.state;
        self.emit(EngineEvent::StateChanged { state });
        if let Some(output) = self.shown.output.clone() {
            self.emit(EngineEvent::OutputChanged { output });
        }
        if let (Some(index), Some(track)) = (self.shown.index, self.shown.track.clone()) {
            self.emit(EngineEvent::TrackChanged {
                queue_index: index as u32,
                track,
            });
            let position_ms = self.shown.position_ms;
            self.emit(EngineEvent::Position {
                queue_index: index as u32,
                position_ms,
            });
        }
    }
}
