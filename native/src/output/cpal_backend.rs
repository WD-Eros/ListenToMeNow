//! Real audio devices through cpal (ADR-0001, D4, D7): enumeration, device
//! capabilities for `negotiate`, and one typed stream per `OutputPlan`.
//!
//! Device ids are cpal's `DeviceId` strings (`alsa:hw:CARD=PCH,DEV=0`). On
//! Linux a bare ALSA name (`hw:0,0`, `default`) is accepted too. A device is
//! `Direct` only when it is an ALSA `hw:` PCM: everything else (default,
//! pipewire, pulse, plughw) has a converter or mixer in between.
//!
//! On Android (AAudio) every device is `Shared` and streams open at the
//! mixer rate (D4, MixerRate), once the Kotlin bootstrap has handed over
//! the app context (D9).
//!
//! cpal's ALSA I24 is 4-byte S24_LE only and our `I24` is not a cpal sample
//! type, so devices are offered as I16, I32 or F32 (ADR D2).

use std::str::FromStr;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::backend::{DeviceProvider, OutputDevice, OutputDeviceInfo, OutputStream};
use super::negotiate::{
    ConfigRange, DeviceCaps, DeviceClass, OutputPlan, RatePolicy, SampleFormat,
};
use super::protocol::{DeviceError, SharedState, StreamReader};
use super::quantize::OutputSample;
use super::render::Renderer;
use crate::error::{EngineError, EngineErrorKind, EngineResult};

#[flutter_rust_bridge::frb(ignore)]
/// The cpal devices of the default host.
#[derive(Debug, Default, Clone, Copy)]
pub struct CpalProvider {}

impl DeviceProvider for CpalProvider {
    fn list(&self) -> EngineResult<Vec<OutputDeviceInfo>> {
        list_output_devices()
    }

    fn open(&self, id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>> {
        Ok(Box::new(CpalDevice::open(id)?))
    }
}

/// A device opened for capability queries and streams.
pub struct CpalDevice {
    device: cpal::Device,
    info: OutputDeviceInfo,
}

/// Lists the output devices of the default host.
pub fn list_output_devices() -> EngineResult<Vec<OutputDeviceInfo>> {
    ensure_host_ready()?;
    let host = cpal::default_host();
    let default = host.default_output_device();
    let default_id = default
        .as_ref()
        .and_then(|d| d.id().ok())
        .map(|id| id.to_string());
    let devices = host.output_devices().map_err(device_error)?;
    let mut listed: Vec<OutputDeviceInfo> = devices
        .filter_map(|device| describe(&device, default_id.as_deref()).ok())
        .filter(|info| !is_numeric_card_alias(&info.id))
        .collect();
    // AAudio lists the routes (speaker, headset...) but not its default
    // device, the one that follows the system's routing.
    if let Some(device) = default {
        if !listed.iter().any(|info| info.is_default) {
            if let Ok(info) = describe(&device, default_id.as_deref()) {
                listed.insert(0, info);
            }
        }
    }
    Ok(listed)
}

/// cpal's AAudio host panics without the Android context: refuse to touch
/// it until the bootstrap has run.
fn ensure_host_ready() -> EngineResult<()> {
    #[cfg(target_os = "android")]
    if !crate::platform::android::context_ready() {
        return Err(EngineError::new(
            EngineErrorKind::DeviceUnavailable,
            "the Android audio bootstrap did not run",
        ));
    }
    Ok(())
}

/// SourceRate on desktop. MixerRate on Android, where AAudio would
/// otherwise resample with a quality that varies by OS version (D4).
fn rate_policy() -> RatePolicy {
    #[cfg(target_os = "android")]
    return RatePolicy::MixerRate(crate::platform::android::mixer_rate());
    #[cfg(not(target_os = "android"))]
    RatePolicy::SourceRate
}

impl CpalDevice {
    /// Opens `id`, or the default output device when `id` is `None`.
    pub fn open(id: Option<&str>) -> EngineResult<Self> {
        ensure_host_ready()?;
        let host = cpal::default_host();
        let device = match id {
            None => host.default_output_device(),
            Some(id) => {
                let wanted = parse_id(id)?;
                // Exact match first: cpal's lookup canonicalizes some ids
                // (`sysdefault:CARD=PCH`) into ones that match nothing.
                let exact = host
                    .output_devices()
                    .map_err(device_error)?
                    .find(|d| d.id().ok().as_ref() == Some(&wanted));
                exact.or_else(|| host.device_by_id(&wanted)).or_else(|| {
                    // The default device is not always enumerated (AAudio,
                    // plain ALSA), yet `list_output_devices` offers it.
                    host.default_output_device()
                        .filter(|d| d.id().ok().as_ref() == Some(&wanted))
                })
            }
        }
        .ok_or_else(|| {
            EngineError::new(
                EngineErrorKind::DeviceUnavailable,
                format!("no output device {}", id.unwrap_or("(default)")),
            )
        })?;
        let default_id = host
            .default_output_device()
            .and_then(|d| d.id().ok())
            .map(|id| id.to_string());
        let info = describe(&device, default_id.as_deref())?;
        Ok(Self { device, info })
    }
}

impl OutputDevice for CpalDevice {
    fn info(&self) -> &OutputDeviceInfo {
        &self.info
    }

    /// What the device accepts, in `negotiate`'s terms.
    fn caps(&self) -> EngineResult<DeviceCaps> {
        let configs = self
            .device
            .supported_output_configs()
            .map_err(device_error)?
            .filter_map(|range| {
                Some(ConfigRange {
                    channels: range.channels(),
                    min_rate: range.min_sample_rate(),
                    max_rate: range.max_sample_rate(),
                    format: sample_format(range.sample_format())?,
                })
            })
            .collect();
        Ok(DeviceCaps {
            class: self.info.class,
            policy: rate_policy(),
            configs,
        })
    }

    /// Opens a stream for `plan` that renders `reader`. It starts paused.
    fn open_stream(
        &self,
        plan: &OutputPlan,
        reader: StreamReader,
    ) -> EngineResult<Box<dyn OutputStream>> {
        let shared = Arc::clone(&reader.shared);
        let stream = match plan.format {
            SampleFormat::I16 => self.build::<i16>(plan, reader),
            SampleFormat::I32 => self.build::<i32>(plan, reader),
            SampleFormat::F32 => self.build::<f32>(plan, reader),
            SampleFormat::I24 => Err(EngineError::new(
                EngineErrorKind::Internal,
                "I24 is never offered by the cpal backend",
            )),
        }?;
        Ok(Box::new(CpalStream {
            stream,
            shared,
            plan: *plan,
        }))
    }
}

impl CpalDevice {
    fn build<T>(&self, plan: &OutputPlan, reader: StreamReader) -> EngineResult<cpal::Stream>
    where
        T: OutputSample + cpal::SizedSample + Send + 'static,
    {
        let config = cpal::StreamConfig {
            channels: plan.channels,
            sample_rate: plan.sample_rate,
            buffer_size: cpal::BufferSize::Default,
        };
        let errors = Arc::clone(&reader.shared);
        let mut renderer = Renderer::<T>::new(reader, plan.sample_rate);
        let stream = self
            .device
            .build_output_stream::<T, _, _>(
                config,
                move |out: &mut [T], _| renderer.render(out),
                move |err| match err.kind() {
                    // cpal recovers from these by itself: keep playing.
                    cpal::ErrorKind::Xrun => {
                        errors.xruns.fetch_add(1, Ordering::Relaxed);
                    }
                    cpal::ErrorKind::DeviceChanged => {}
                    kind => {
                        let code = if kind == cpal::ErrorKind::DeviceNotAvailable {
                            DeviceError::Disconnected
                        } else {
                            DeviceError::Failed
                        };
                        errors.device_error.store(code as u8, Ordering::Release);
                    }
                },
                None,
            )
            .map_err(device_error)?;
        stream.pause().ok(); // some backends start playing at once
        Ok(stream)
    }
}

/// A running device stream. Dropping it closes the device.
pub struct CpalStream {
    stream: cpal::Stream,
    shared: Arc<SharedState>,
    plan: OutputPlan,
}

impl OutputStream for CpalStream {
    fn play(&self) -> EngineResult<()> {
        self.stream.play().map_err(device_error)
    }

    /// Stops the device callback. Some backends cannot (UnsupportedOperation):
    /// the renderer then keeps writing silence, which is fine (D6).
    fn pause(&self) -> EngineResult<()> {
        match self.stream.pause() {
            Err(err) if err.kind() == cpal::ErrorKind::UnsupportedOperation => Ok(()),
            other => other.map_err(device_error),
        }
    }

    fn shared(&self) -> &Arc<SharedState> {
        &self.shared
    }

    /// Frames the device buffers after the callback, when known: audio the
    /// callback has rendered is heard up to this much later.
    fn device_buffer_frames(&self) -> Option<u32> {
        self.stream.buffer_size().ok()
    }

    fn plan(&self) -> &OutputPlan {
        &self.plan
    }
}

fn describe(device: &cpal::Device, default_id: Option<&str>) -> EngineResult<OutputDeviceInfo> {
    let id = device.id().map_err(device_error)?;
    let name = device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| id.id().to_owned());
    let id_string = id.to_string();
    Ok(OutputDeviceInfo {
        class: class_of(&id_string),
        is_default: default_id == Some(id_string.as_str()),
        id: id_string,
        name,
    })
}

/// ALSA lists each card twice: `hw:CARD=PCH,...` and `hw:CARD=0,...`. The
/// index changes when USB devices are replugged, so a saved id could
/// silently point to another card: only the named form is listed.
fn is_numeric_card_alias(id: &str) -> bool {
    id.split_once("CARD=")
        .and_then(|(_, rest)| rest.split(',').next())
        .is_some_and(|card| !card.is_empty() && card.bytes().all(|b| b.is_ascii_digit()))
}

/// `Direct` for raw ALSA hardware PCMs, `Shared` for everything else.
fn class_of(id: &str) -> DeviceClass {
    match id.strip_prefix("alsa:") {
        Some(pcm) if pcm.starts_with("hw:") => DeviceClass::Direct,
        _ => DeviceClass::Shared,
    }
}

/// Accepts cpal's `host:device` ids, and bare ALSA PCM names on Linux.
fn parse_id(id: &str) -> EngineResult<cpal::DeviceId> {
    let full = if cfg!(target_os = "linux") && !id.starts_with("alsa:") {
        format!("alsa:{id}")
    } else {
        id.to_owned()
    };
    cpal::DeviceId::from_str(&full).map_err(|err| {
        EngineError::new(
            EngineErrorKind::InvalidArgument,
            format!("bad device id {id:?}: {err}"),
        )
    })
}

fn sample_format(format: cpal::SampleFormat) -> Option<SampleFormat> {
    match format {
        cpal::SampleFormat::I16 => Some(SampleFormat::I16),
        cpal::SampleFormat::I32 => Some(SampleFormat::I32),
        cpal::SampleFormat::F32 => Some(SampleFormat::F32),
        _ => None,
    }
}

fn device_error(err: cpal::Error) -> EngineError {
    let kind = match err.kind() {
        cpal::ErrorKind::DeviceBusy => EngineErrorKind::DeviceBusy,
        cpal::ErrorKind::PermissionDenied => EngineErrorKind::AccessDenied,
        // The device exists but refused this configuration (cpal's caps
        // are not always valid as combinations).
        cpal::ErrorKind::UnsupportedConfig | cpal::ErrorKind::InvalidInput => {
            EngineErrorKind::UnsupportedFormat
        }
        _ => EngineErrorKind::DeviceUnavailable,
    };
    EngineError::new(kind, err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_raw_alsa_hardware_is_direct() {
        assert_eq!(class_of("alsa:hw:CARD=PCH,DEV=0"), DeviceClass::Direct);
        assert_eq!(class_of("alsa:hw:CARD=0,DEV=0"), DeviceClass::Direct);
        for shared in [
            "alsa:plughw:CARD=PCH,DEV=0",
            "alsa:default",
            "alsa:pipewire",
            "wasapi:{0.0.0.00000000}.{abc}",
            "hw:0,0",
        ] {
            assert_eq!(class_of(shared), DeviceClass::Shared, "{shared}");
        }
    }

    #[test]
    fn only_formats_the_renderer_can_hand_to_cpal_are_offered() {
        assert_eq!(
            sample_format(cpal::SampleFormat::I16),
            Some(SampleFormat::I16)
        );
        assert_eq!(
            sample_format(cpal::SampleFormat::I32),
            Some(SampleFormat::I32)
        );
        assert_eq!(
            sample_format(cpal::SampleFormat::F32),
            Some(SampleFormat::F32)
        );
        assert_eq!(sample_format(cpal::SampleFormat::I24), None);
        assert_eq!(sample_format(cpal::SampleFormat::U8), None);
    }

    #[test]
    fn numeric_card_aliases_are_recognised() {
        assert!(is_numeric_card_alias("alsa:hw:CARD=0,DEV=0"));
        assert!(is_numeric_card_alias("alsa:plughw:CARD=12,DEV=3"));
        assert!(!is_numeric_card_alias("alsa:hw:CARD=PCH,DEV=0"));
        assert!(!is_numeric_card_alias("alsa:hw:CARD=H340,DEV=0"));
        assert!(!is_numeric_card_alias("alsa:default"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn bare_alsa_names_are_accepted() {
        let id = parse_id("hw:CARD=PCH,DEV=0").unwrap();
        assert_eq!(id.to_string(), "alsa:hw:CARD=PCH,DEV=0");
        assert_eq!(
            parse_id("alsa:default").unwrap().to_string(),
            "alsa:default"
        );
    }
}
