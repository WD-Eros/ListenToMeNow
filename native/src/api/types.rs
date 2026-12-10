//! Types Dart sees (ADR-0001, D8). They mirror the engine's own types so
//! the engine stays free of bridge concerns. Times are `u32` milliseconds
//! (FRB maps `u64` to `BigInt`).

use crate::engine;
use crate::error;
use crate::output;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineErrorKind {
    InvalidArgument,
    FileNotFound,
    AccessDenied,
    UnsupportedFormat,
    DecodeFailed,
    UnsupportedChannelLayout,
    DeviceUnavailable,
    DeviceBusy,
    EngineUnavailable,
    Internal,
}

/// Thrown as a Dart exception. `message` is English diagnostics only: the
/// UI shows localized text keyed by `kind`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError {
    pub kind: EngineErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Buffering,
    Playing,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub path: String,
    pub codec: String,
    pub sample_rate: u32,
    pub bits_per_sample: Option<u8>,
    pub channels: u8,
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputPath {
    /// What is sent is what plays (ALSA `hw:`).
    Direct,
    /// A system mixer sits in between.
    Shared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputSampleFormat {
    I16,
    I24,
    I32,
    F32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    pub device_name: String,
    pub path: OutputPath,
    pub sample_rate: u32,
    pub sample_format: OutputSampleFormat,
    pub resampling: bool,
    pub dithering: bool,
    pub bit_perfect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    pub id: String,
    pub name: String,
    pub path: OutputPath,
    pub is_default: bool,
}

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
    Error {
        kind: EngineErrorKind,
        message: String,
        queue_index: Option<u32>,
    },
}

impl From<error::EngineErrorKind> for EngineErrorKind {
    fn from(kind: error::EngineErrorKind) -> Self {
        use error::EngineErrorKind as K;
        match kind {
            K::InvalidArgument => Self::InvalidArgument,
            K::FileNotFound => Self::FileNotFound,
            K::AccessDenied => Self::AccessDenied,
            K::UnsupportedFormat => Self::UnsupportedFormat,
            K::DecodeFailed => Self::DecodeFailed,
            K::UnsupportedChannelLayout => Self::UnsupportedChannelLayout,
            K::DeviceUnavailable => Self::DeviceUnavailable,
            K::DeviceBusy => Self::DeviceBusy,
            K::EngineUnavailable => Self::EngineUnavailable,
            K::Internal => Self::Internal,
        }
    }
}

impl From<error::EngineError> for EngineError {
    fn from(err: error::EngineError) -> Self {
        Self {
            kind: err.kind.into(),
            message: err.message,
        }
    }
}

impl EngineError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            kind: EngineErrorKind::InvalidArgument,
            message: message.into(),
        }
    }
}

impl From<engine::PlaybackState> for PlaybackState {
    fn from(state: engine::PlaybackState) -> Self {
        use engine::PlaybackState as S;
        match state {
            S::Idle => Self::Idle,
            S::Buffering => Self::Buffering,
            S::Playing => Self::Playing,
            S::Paused => Self::Paused,
            S::Stopped => Self::Stopped,
        }
    }
}

impl From<output::DeviceClass> for OutputPath {
    fn from(class: output::DeviceClass) -> Self {
        match class {
            output::DeviceClass::Direct => Self::Direct,
            output::DeviceClass::Shared => Self::Shared,
        }
    }
}

impl From<output::SampleFormat> for OutputSampleFormat {
    fn from(format: output::SampleFormat) -> Self {
        match format {
            output::SampleFormat::I16 => Self::I16,
            output::SampleFormat::I24 => Self::I24,
            output::SampleFormat::I32 => Self::I32,
            output::SampleFormat::F32 => Self::F32,
        }
    }
}

impl From<engine::TrackInfo> for TrackInfo {
    fn from(t: engine::TrackInfo) -> Self {
        Self {
            path: t.path,
            codec: t.codec,
            sample_rate: t.sample_rate,
            bits_per_sample: t.bits_per_sample,
            channels: t.channels,
            duration_ms: t.duration_ms,
        }
    }
}

impl From<engine::OutputInfo> for OutputInfo {
    fn from(o: engine::OutputInfo) -> Self {
        Self {
            device_name: o.device_name,
            path: o.class.into(),
            sample_rate: o.sample_rate,
            sample_format: o.sample_format.into(),
            resampling: o.resampling,
            dithering: o.dithering,
            bit_perfect: o.bit_perfect,
        }
    }
}

impl From<output::OutputDeviceInfo> for OutputDeviceInfo {
    fn from(d: output::OutputDeviceInfo) -> Self {
        Self {
            id: d.id,
            name: d.name,
            path: d.class.into(),
            is_default: d.is_default,
        }
    }
}

impl From<engine::EngineEvent> for EngineEvent {
    fn from(event: engine::EngineEvent) -> Self {
        use engine::EngineEvent as E;
        match event {
            E::StateChanged { state } => Self::StateChanged {
                state: state.into(),
            },
            E::TrackChanged { queue_index, track } => Self::TrackChanged {
                queue_index,
                track: track.into(),
            },
            E::Position {
                queue_index,
                position_ms,
            } => Self::Position {
                queue_index,
                position_ms,
            },
            E::OutputChanged { output } => Self::OutputChanged {
                output: output.into(),
            },
            E::QueueEnded => Self::QueueEnded,
            E::Error {
                kind,
                message,
                queue_index,
            } => Self::Error {
                kind: kind.into(),
                message,
                queue_index,
            },
        }
    }
}
