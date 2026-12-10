//! Audio output: plan negotiation, sample quantization, real-time rendering
//! and device backends. See docs/adr/0001-audio-engine-architecture.md (D3, D4, D7).

#[cfg(not(target_os = "android"))]
pub mod cpal_backend;
pub mod negotiate;
pub mod null_backend;
pub mod protocol;
pub mod quantize;
pub mod render;

pub use negotiate::{
    negotiate, ConfigRange, DeviceCaps, DeviceClass, OutputPlan, RatePolicy, SampleFormat,
};
