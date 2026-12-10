//! The engine (ADR-0001, D1): a control thread that owns the queue, the
//! playback state, the output device and the event sink. API calls and
//! decoder events arrive in one inbox; the control thread answers with
//! `EngineEvent`s. It never does file I/O (the decoder thread does).
//!
//! `api/player.rs` validates arguments and owns the process-wide engine;
//! this module takes already-valid commands.

mod control;
pub mod events;
mod output;
pub mod queue;
mod watch;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use crate::decode::DecoderEvent;
use crate::error::{EngineError, EngineErrorKind, EngineResult};
use crate::output::DeviceProvider;
pub use events::{EngineEvent, EventSink, OutputInfo, PlaybackState, TrackInfo};

/// Commands from the API. Outcomes arrive as events.
pub enum Command {
    /// Replaces the queue and starts decoding `start_index`. `paths` is
    /// non-empty and `start_index` in range (checked by the API).
    SetQueue {
        paths: Vec<PathBuf>,
        start_index: usize,
        autoplay: bool,
    },
    Play,
    Pause,
    Stop,
    Seek {
        position_ms: u32,
    },
    SkipNext,
    SkipPrevious,
    /// In [0, 1] (checked by the API).
    SetVolume(f64),
    /// `None` is the system default device.
    SetOutputDevice(Option<String>),
    /// Replaces the event sink and replays the current state to it.
    Subscribe(Box<dyn EventSink>),
}

pub(crate) enum ControlMsg {
    Api(Command),
    Decoder(DecoderEvent),
    Shutdown,
}

/// Owner side of the control thread. Dropping it stops the engine.
pub struct Engine {
    inbox: Sender<ControlMsg>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts the control thread. Nothing else starts until it is needed:
    /// the decoder on the first queue, the device on the first play.
    pub fn start(devices: Box<dyn DeviceProvider>) -> io::Result<Self> {
        let (inbox, messages) = mpsc::channel();
        let own = inbox.clone();
        let thread = std::thread::Builder::new()
            .name("ltmn-control".into())
            .spawn(move || control::Control::new(devices, own).run(&messages))?;
        Ok(Self {
            inbox,
            thread: Some(thread),
        })
    }

    /// Queues a command. Fails only if the engine has stopped.
    pub fn send(&self, command: Command) -> EngineResult<()> {
        self.inbox
            .send(ControlMsg::Api(command))
            .map_err(|_| EngineError::new(EngineErrorKind::EngineUnavailable, "engine stopped"))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.inbox.send(ControlMsg::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
