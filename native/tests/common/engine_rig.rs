//! Drives the whole engine on a paced null device and records its events
//! (`engine_flow.rs`, `engine_races.rs`).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{noise, write_flac, Signal};
use rust_lib_listen_to_me_now::engine::{Command, Engine, EngineEvent, PlaybackState};
use rust_lib_listen_to_me_now::output::null_device::{NullConfig, NullControl, NullProvider};

pub const SPEED: f64 = 8.0;
pub const WAIT: Duration = Duration::from_secs(10);

pub struct Rig {
    pub engine: Engine,
    pub events: Receiver<EngineEvent>,
    pub control: Arc<NullControl>,
    pub log: Vec<EngineEvent>,
}

impl Rig {
    pub fn start(config: NullConfig) -> Self {
        let (provider, control) = NullProvider::new(config);
        let engine = Engine::start(Box::new(provider)).expect("engine");
        let (tx, events) = mpsc::channel();
        engine.send(Command::Subscribe(Box::new(tx))).unwrap();
        Self {
            engine,
            events,
            control,
            log: Vec::new(),
        }
    }

    pub fn fast() -> Self {
        Self::start(NullConfig {
            speed: SPEED,
            capture: true,
            ..NullConfig::default()
        })
    }

    pub fn send(&self, command: Command) {
        self.engine.send(command).unwrap();
    }

    pub fn queue(&self, paths: Vec<PathBuf>, start_index: usize) {
        self.send(Command::SetQueue {
            paths,
            start_index,
            autoplay: true,
        });
    }

    /// Waits for an event matching `want`; returns it.
    pub fn wait_for(&mut self, what: &str, want: impl Fn(&EngineEvent) -> bool) -> EngineEvent {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(event) = self.events.recv_timeout(left) else {
                panic!("no {what}; events: {:#?}", self.log);
            };
            self.log.push(event.clone());
            if want(&event) {
                return event;
            }
        }
    }

    /// Collects events for `time`.
    pub fn idle(&mut self, time: Duration) -> Vec<EngineEvent> {
        let deadline = Instant::now() + time;
        let mut seen = Vec::new();
        while let Ok(event) = self
            .events
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            self.log.push(event.clone());
            seen.push(event);
        }
        seen
    }

    pub fn tracks(&self) -> Vec<u32> {
        self.log
            .iter()
            .filter_map(|e| match e {
                EngineEvent::TrackChanged { queue_index, .. } => Some(*queue_index),
                _ => None,
            })
            .collect()
    }

    pub fn states(&self) -> Vec<PlaybackState> {
        self.log
            .iter()
            .filter_map(|e| match e {
                EngineEvent::StateChanged { state } => Some(*state),
                _ => None,
            })
            .collect()
    }
}

pub fn state(want: PlaybackState) -> impl Fn(&EngineEvent) -> bool {
    move |e| matches!(e, EngineEvent::StateChanged { state } if *state == want)
}

pub fn track(want: u32) -> impl Fn(&EngineEvent) -> bool {
    move |e| matches!(e, EngineEvent::TrackChanged { queue_index, .. } if *queue_index == want)
}

pub fn position_at_least(index: u32, ms: u32) -> impl Fn(&EngineEvent) -> bool {
    move |e| {
        matches!(e, EngineEvent::Position { queue_index, position_ms }
            if *queue_index == index && *position_ms >= ms)
    }
}

pub fn is_queue_end(e: &EngineEvent) -> bool {
    matches!(e, EngineEvent::QueueEnded)
}

pub fn flac(signal: &Signal, name: &str) -> PathBuf {
    write_flac(signal, name)
}

/// Seconds of 16-bit stereo noise at `rate`.
pub fn track_of(seconds: f64, rate: u32, seed: u64) -> Signal {
    noise((seconds * f64::from(rate)) as usize, 2, 16, rate, seed)
}

/// Where `needle` starts in `haystack`.
pub fn find(haystack: &[f64], needle: &[f64]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
