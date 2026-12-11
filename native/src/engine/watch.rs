//! The control actor's reactions (ADR-0001, D5, D6): decoder events, and
//! the periodic watch of the callback (track changes, position, stream
//! ends, device failures).

use std::time::{Duration, Instant};

use super::control::{Control, Segment, POSITION_EVERY};
use super::events::{frames_to_ms, EngineEvent, PlaybackState, TrackInfo};
use crate::decode::{DecoderCmd, DecoderEvent};
use crate::error::{EngineError, EngineErrorKind};
use crate::output::protocol::{DeviceError, EndReason};

/// A second device failure within this time stops playback instead of
/// retrying again.
const RETRY_WINDOW: Duration = Duration::from_secs(5);

/// Routine disconnects allowed within `RETRY_WINDOW` before they count as
/// a failure (a Bluetooth headset connecting can cause two).
const ROUTE_CHANGES_PER_WINDOW: usize = 4;

impl Control {
    pub fn decoder_event(&mut self, event: DecoderEvent) {
        match event {
            DecoderEvent::SegmentQueued {
                token,
                start_frame,
                format,
                ..
            } => {
                let Some(index) = self.live(token) else {
                    return;
                };
                let stream_rate = self.out.rate().unwrap_or(format.sample_rate);
                self.formats.insert(index, format.clone());
                self.segment_seq += 1;
                let segment = Segment {
                    index,
                    start_frame,
                    format,
                    stream_rate,
                    seq: self.segment_seq,
                };
                self.segments.insert(token, segment);
            }
            DecoderEvent::NeedNext { after } => {
                let Some(index) = self.live(after) else {
                    return;
                };
                let cmd = match self.queue.next_index(index) {
                    Some(next) => DecoderCmd::SetNext {
                        after,
                        token: self.queue.issue(next),
                        path: self
                            .queue
                            .path(next)
                            .map(|p| p.to_path_buf())
                            .unwrap_or_default(),
                    },
                    None => DecoderCmd::NoNext { after },
                };
                self.tell_decoder(cmd);
            }
            DecoderEvent::NeedStream { token, format } => {
                let Some(index) = self.live(token) else {
                    return;
                };
                self.formats.insert(index, format.clone());
                self.pending = Some((token, format));
                if !self.out.is_open() && self.want_play {
                    self.open_pending();
                }
            }
            DecoderEvent::TrackFailed { token, error } => {
                let Some(index) = self.live(token) else {
                    return;
                };
                self.emit(EngineEvent::Error {
                    kind: error.kind,
                    message: error.message,
                    queue_index: Some(index as u32),
                });
            }
            DecoderEvent::SeekIgnored { .. } => {}
            // Only the stream-less end is taken from the decoder; stream
            // ends are read from the callback (see `control.rs`).
            DecoderEvent::Ended { reason, .. } => {
                if reason == EndReason::EndOfQueue && self.settled && !self.out.is_open() {
                    self.queue_ended();
                }
            }
        }
    }

    /// The queue item of a token issued since the last jump. Seeing one
    /// proves the decoder handled that jump.
    fn live(&mut self, token: u16) -> Option<usize> {
        let index = self.queue.index_of(token)?;
        self.settled = true;
        Some(index)
    }

    pub fn open_pending(&mut self) {
        let Some((token, format)) = self.pending.take() else {
            return;
        };
        match self.out.open(&format, self.want_play) {
            Ok(opened) => {
                if let Some(err) = opened.fallback {
                    self.emit(EngineEvent::Error {
                        kind: err.kind,
                        message: err.message,
                        queue_index: None,
                    });
                }
                self.tell_decoder(DecoderCmd::Attach {
                    token,
                    writer: opened.writer,
                    accepts: opened.accepts,
                });
            }
            Err(err) => self.fatal(err),
        }
    }

    pub fn tick(&mut self) {
        let poll = self.out.poll();
        if let Some(code) = poll.device_error {
            let disconnected = code == DeviceError::Disconnected as u8;
            if disconnected && self.out.routine_disconnects() && self.note_route_change() {
                return self.follow_route();
            }
            let message = if disconnected {
                "output device disconnected"
            } else {
                "output device failed"
            };
            let err = EngineError::new(EngineErrorKind::DeviceUnavailable, message);
            return self.device_failed(err);
        }
        match poll.ended.filter(|_| self.settled) {
            Some(EndReason::EndOfQueue) => return self.queue_ended(),
            Some(EndReason::Reconfigure) if self.pending.is_some() => {
                self.out.close();
                self.open_pending();
                return;
            }
            _ => {}
        }
        if let Some((token, frames)) = poll.playhead {
            self.follow_playhead(token, frames);
        }
    }

    /// Emits `TrackChanged` when a new item is heard, and `Position`.
    fn follow_playhead(&mut self, token: u16, frames: u64) {
        if token == 0 || !self.settled {
            return;
        }
        let Some(segment) = self.segments.get(&token) else {
            return;
        };
        let (index, rate, seq) = (segment.index, segment.format.sample_rate, segment.seq);
        // Stream frames to track frames (they differ when resampling).
        let scaled = u128::from(frames) * u128::from(rate) / u128::from(segment.stream_rate.max(1));
        let track_frame = segment.start_frame + u64::try_from(scaled).unwrap_or(u64::MAX);
        let new_token = token != self.shown.token;
        if new_token {
            // Tracks shorter than a device period play between two
            // playhead samples: they were heard too.
            let mut skipped: Vec<(u64, usize)> = self
                .segments
                .values()
                .filter(|s| s.seq > self.shown.seq && s.seq < seq)
                .map(|s| (s.seq, s.index))
                .collect();
            skipped.sort_unstable();
            for (_, between) in skipped {
                self.announce(between);
            }
            self.shown.seq = seq;
        }
        if self.shown.index != Some(index) || self.shown.track.is_none() {
            self.announce(index);
        }
        if new_token {
            self.shown.token = token;
            self.refresh_output();
            if self.want_play && self.state == PlaybackState::Buffering {
                self.set_state(PlaybackState::Playing);
            }
        }
        self.shown.position_ms = frames_to_ms(track_frame, rate);
        let due = self
            .shown
            .position_at
            .is_none_or(|at| at.elapsed() >= POSITION_EVERY);
        if new_token || (self.state == PlaybackState::Playing && due) {
            self.shown.position_at = Some(Instant::now());
            let position_ms = self.shown.position_ms;
            self.emit(EngineEvent::Position {
                queue_index: index as u32,
                position_ms,
            });
        }
    }

    /// Emits `TrackChanged` for queue item `index`.
    fn announce(&mut self, index: usize) {
        if self.shown.index == Some(index) && self.shown.track.is_some() {
            return;
        }
        let Some(format) = self.formats.get(&index) else {
            return;
        };
        let path = self.queue.path(index).map(|p| p.display().to_string());
        let track = TrackInfo::new(path.unwrap_or_default(), format);
        self.shown.index = Some(index);
        self.shown.track = Some(track.clone());
        self.queue.set_current(index);
        self.emit(EngineEvent::TrackChanged {
            queue_index: index as u32,
            track,
        });
    }

    /// Emits `OutputChanged` if the heard track's path changed.
    pub fn refresh_output(&mut self) {
        let Some(segment) = self.segments.get(&self.shown.token) else {
            return;
        };
        let Some(info) = self.out.info(&segment.format) else {
            return;
        };
        if self.shown.output.as_ref() != Some(&info) {
            self.shown.output = Some(info.clone());
            self.emit(EngineEvent::OutputChanged { output: info });
        }
    }

    /// Counts a routine disconnect; `false` once they come too often.
    fn note_route_change(&mut self) -> bool {
        let now = Instant::now();
        self.route_changes
            .retain(|at| now.duration_since(*at) < RETRY_WINDOW);
        self.route_changes.push(now);
        self.route_changes.len() <= ROUTE_CHANGES_PER_WINDOW
    }

    /// The system moved audio to another route: reopen where playback was,
    /// in the same play/pause state, without reporting an error.
    fn follow_route(&mut self) {
        self.out.drop_device();
        let frame = self.heard_frame();
        self.jump(self.current_index(), frame, true);
    }

    /// Reports a device failure and reopens a device where playback was;
    /// a second failure in a row stops instead.
    pub fn device_failed(&mut self, err: EngineError) {
        self.emit(EngineEvent::Error {
            kind: err.kind,
            message: err.message,
            queue_index: None,
        });
        let again = self
            .last_device_failure
            .is_some_and(|at| at.elapsed() < RETRY_WINDOW);
        self.last_device_failure = Some(Instant::now());
        self.out.drop_device();
        if again {
            return self.stop();
        }
        let frame = self.heard_frame();
        self.jump(self.current_index(), frame, true);
    }
}
