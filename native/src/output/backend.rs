//! What the engine needs from an output device (ADR-0001, D7), so the
//! control thread drives cpal devices and the device-less null output the
//! same way.

use std::sync::Arc;

use super::negotiate::{DeviceCaps, DeviceClass, OutputPlan};
use super::protocol::{SharedState, StreamReader};
use crate::decode::SourceFormat;
use crate::error::EngineResult;

#[flutter_rust_bridge::frb(ignore)]
/// An output device as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    pub id: String,
    pub name: String,
    pub class: DeviceClass,
    pub is_default: bool,
}

#[flutter_rust_bridge::frb(ignore)]
/// Finds and opens devices. `None` is the system default device.
pub trait DeviceProvider: Send {
    fn list(&self) -> EngineResult<Vec<OutputDeviceInfo>>;
    fn open(&self, id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>>;

    /// Whether a disconnected stream is a routine route change (Android:
    /// headphones plugged in or out, Bluetooth connecting) rather than a
    /// failure. The engine then moves to the new route silently.
    fn routine_disconnects(&self) -> bool {
        false
    }
}

#[flutter_rust_bridge::frb(ignore)]
/// An opened device: what it accepts, and streams on it.
pub trait OutputDevice: Send {
    fn info(&self) -> &OutputDeviceInfo;
    fn caps(&self) -> EngineResult<DeviceCaps>;
    /// Opens a stream that renders `reader`. It starts paused.
    fn open_stream(
        &self,
        plan: &OutputPlan,
        reader: StreamReader,
    ) -> EngineResult<Box<dyn OutputStream>>;
}

#[flutter_rust_bridge::frb(ignore)]
/// A device stream. Dropping it closes it.
pub trait OutputStream: Send {
    fn play(&self) -> EngineResult<()>;
    /// Stops the device callback, when the backend can.
    fn pause(&self) -> EngineResult<()>;
    fn shared(&self) -> &Arc<SharedState>;
    /// Frames the device still holds after the callback, when known.
    fn device_buffer_frames(&self) -> Option<u32>;
    fn plan(&self) -> &OutputPlan;
}

/// The track reaches the device untouched: a direct device, same rate and
/// channel count, and samples that fit the format exactly (no dither at
/// unity gain). Per track: tracks of different depths share a stream.
pub fn is_bit_perfect(plan: &OutputPlan, format: &SourceFormat) -> bool {
    let depth_fits = match (plan.format.int_bits(), format.bits_per_sample) {
        (Some(q), Some(n)) => n <= q,
        (None, Some(n)) => n <= 24, // f32 holds 24-bit integers exactly
        (_, None) => false,         // lossy or float: dithered or converted
    };
    plan.class == DeviceClass::Direct
        && format.channels == plan.channels
        && format.sample_rate == plan.sample_rate
        && depth_fits
}
