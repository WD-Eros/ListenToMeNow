//! Audio output: plan negotiation, sample quantization, real-time rendering
//! and device backends. See docs/adr/0001-audio-engine-architecture.md (D3, D4, D7).

pub mod backend;
#[cfg(not(target_os = "android"))]
pub mod cpal_backend;
pub mod negotiate;
pub mod null_backend;
pub mod null_device;
pub mod protocol;
pub mod quantize;
pub mod render;
pub mod system;

pub use backend::{is_bit_perfect, DeviceProvider, OutputDevice, OutputDeviceInfo, OutputStream};
pub use negotiate::{
    negotiate, ConfigRange, DeviceCaps, DeviceClass, OutputPlan, RatePolicy, SampleFormat,
};
