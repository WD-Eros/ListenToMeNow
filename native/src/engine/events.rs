//! What the engine tells the UI (ADR-0001, D8). `api/types.rs` mirrors
//! these for Dart; here they stay plain Rust so the engine is testable
//! without the bridge.

use std::sync::mpsc::Sender;

use crate::decode::SourceFormat;
use crate::error::EngineErrorKind;
use crate::output::{DeviceClass, SampleFormat};

#[flutter_rust_bridge::frb(ignore)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    /// No queue yet.
    Idle,
    /// Waiting for the first audio of a track.
    Buffering,
    Playing,
    Paused,
    Stopped,
}

#[flutter_rust_bridge::frb(ignore)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub path: String,
    pub codec: String,
    pub sample_rate: u32,
    pub bits_per_sample: Option<u8>,
    pub channels: u8,
    pub duration_ms: Option<u32>,
}

impl TrackInfo {
    pub fn new(path: String, format: &SourceFormat) -> Self {
        Self {
            path,
            codec: format.codec.clone(),
            sample_rate: format.sample_rate,
            bits_per_sample: format.bits_per_sample.and_then(|b| u8::try_from(b).ok()),
            channels: u8::try_from(format.channels).unwrap_or(u8::MAX),
            duration_ms: format
                .total_frames
                .map(|frames| frames_to_ms(frames, format.sample_rate)),
        }
    }
}

#[flutter_rust_bridge::frb(ignore)]
/// The output path of the track being heard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    pub device_name: String,
    pub class: DeviceClass,
    pub sample_rate: u32,
    pub sample_format: SampleFormat,
    pub resampling: bool,
    pub dithering: bool,
    pub bit_perfect: bool,
}

#[flutter_rust_bridge::frb(ignore)]
#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    StateChanged {
        state: PlaybackState,
    },
    /// The first frame of the track was rendered.
    TrackChanged {
        queue_index: u32,
        track: TrackInfo,
    },
    Position {
        queue_index: u32,
        position_ms: u32,
    },
    /// On (re)open, and when dithering or bit-perfect changes.
    OutputChanged {
        output: OutputInfo,
    },
    QueueEnded,
    /// `message` is English diagnostics; the UI shows text keyed by `kind`.
    Error {
        kind: EngineErrorKind,
        message: String,
        queue_index: Option<u32>,
    },
}

/// Receives engine events. Returns false once nobody listens.
pub trait EventSink: Send {
    fn send(&self, event: EngineEvent) -> bool;
}

impl EventSink for Sender<EngineEvent> {
    fn send(&self, event: EngineEvent) -> bool {
        Sender::send(self, event).is_ok()
    }
}

/// Milliseconds in `frames` at `rate`, saturated to `u32` (49 days).
pub fn frames_to_ms(frames: u64, rate: u32) -> u32 {
    let ms = u128::from(frames) * 1000 / u128::from(rate.max(1));
    u32::try_from(ms).unwrap_or(u32::MAX)
}

/// Frame at `ms` milliseconds at `rate`.
pub fn ms_to_frames(ms: u32, rate: u32) -> u64 {
    u64::from(ms) * u64::from(rate) / 1000
}
