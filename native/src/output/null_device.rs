//! A device without a sound card (ADR-0001, D7): a thread renders the
//! stream at the device pace (or faster, for tests). It backs the engine
//! tests, CI, and the debug-only `"null"` device.
//!
//! `NullControl` is the test's side: it records what was played and which
//! streams were opened, and injects failures.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::backend::{DeviceProvider, OutputDevice, OutputDeviceInfo, OutputStream};
use super::negotiate::SampleFormat;
use super::negotiate::{ConfigRange, DeviceCaps, DeviceClass, OutputPlan, RatePolicy};
use super::protocol::{DeviceError, SharedState, StreamReader};
use super::quantize::OutputSample;
use super::render::Renderer;
use crate::error::{EngineError, EngineErrorKind, EngineResult};

/// Frames rendered per period (about 10 ms at 48 kHz).
const PERIOD_FRAMES: usize = 512;

/// How the null devices behave.
#[derive(Debug, Clone)]
pub struct NullConfig {
    /// Device ids; the first is the default.
    pub ids: Vec<String>,
    pub caps: DeviceCaps,
    /// Playback speed: 1.0 is real time.
    pub speed: f64,
    /// Keep the rendered samples (as f64) for inspection.
    pub capture: bool,
    /// Disconnects are route changes, as on Android.
    pub routine_disconnects: bool,
}

impl Default for NullConfig {
    /// One device, `"null"`: any layout up to 8 channels, any rate, f32.
    fn default() -> Self {
        Self {
            ids: vec!["null".into()],
            caps: DeviceCaps {
                class: DeviceClass::Shared,
                policy: RatePolicy::SourceRate,
                configs: (1..=8)
                    .map(|channels| ConfigRange {
                        channels,
                        min_rate: 8_000,
                        max_rate: 768_000,
                        format: SampleFormat::F32,
                    })
                    .collect(),
            },
            speed: 1.0,
            capture: false,
            routine_disconnects: false,
        }
    }
}

/// Shared between the provider, its streams and the test.
#[derive(Debug, Default)]
pub struct NullControl {
    state: Mutex<NullState>,
}

#[derive(Debug, Default)]
pub struct NullState {
    /// (device id, plan) of every stream opened, in order.
    pub opened: Vec<(String, OutputPlan)>,
    /// Device ids that refuse to open (busy).
    pub busy: HashSet<String>,
    /// Samples rendered by every stream, in order (with `capture`).
    pub played: Vec<f64>,
    /// Shared state of the latest stream, to inject device errors.
    pub latest: Option<Arc<SharedState>>,
}

impl NullControl {
    pub fn lock(&self) -> MutexGuard<'_, NullState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Makes the latest stream report a device failure, as cpal's error
    /// callback would.
    pub fn fail_latest(&self, error: DeviceError) {
        if let Some(shared) = self.lock().latest.as_ref() {
            shared.device_error.store(error as u8, Ordering::Release);
        }
    }
}

pub struct NullProvider {
    config: NullConfig,
    control: Arc<NullControl>,
}

impl NullProvider {
    pub fn new(config: NullConfig) -> (Self, Arc<NullControl>) {
        let control = Arc::new(NullControl::default());
        let provider = Self {
            config,
            control: Arc::clone(&control),
        };
        (provider, control)
    }

    fn info(&self, id: &str) -> OutputDeviceInfo {
        OutputDeviceInfo {
            id: id.to_owned(),
            name: format!("Null output ({id})"),
            class: self.config.caps.class,
            is_default: self.config.ids.first().map(String::as_str) == Some(id),
        }
    }
}

impl DeviceProvider for NullProvider {
    fn routine_disconnects(&self) -> bool {
        self.config.routine_disconnects
    }

    fn list(&self) -> EngineResult<Vec<OutputDeviceInfo>> {
        Ok(self.config.ids.iter().map(|id| self.info(id)).collect())
    }

    fn open(&self, id: Option<&str>) -> EngineResult<Box<dyn OutputDevice>> {
        let id = id.or(self.config.ids.first().map(String::as_str));
        let Some(id) = id.filter(|id| self.config.ids.iter().any(|known| known == id)) else {
            return Err(EngineError::new(
                EngineErrorKind::DeviceUnavailable,
                format!("no null device {id:?}"),
            ));
        };
        if self.control.lock().busy.contains(id) {
            return Err(EngineError::new(
                EngineErrorKind::DeviceBusy,
                format!("null device {id} is busy"),
            ));
        }
        Ok(Box::new(NullDevice {
            info: self.info(id),
            config: self.config.clone(),
            control: Arc::clone(&self.control),
        }))
    }
}

struct NullDevice {
    info: OutputDeviceInfo,
    config: NullConfig,
    control: Arc<NullControl>,
}

impl OutputDevice for NullDevice {
    fn info(&self) -> &OutputDeviceInfo {
        &self.info
    }

    fn caps(&self) -> EngineResult<DeviceCaps> {
        Ok(self.config.caps.clone())
    }

    fn open_stream(
        &self,
        plan: &OutputPlan,
        reader: StreamReader,
    ) -> EngineResult<Box<dyn OutputStream>> {
        let shared = Arc::clone(&reader.shared);
        {
            let mut state = self.control.lock();
            state.opened.push((self.info.id.clone(), *plan));
            state.latest = Some(Arc::clone(&shared));
        }
        let flags = Arc::new(Flags::default());
        let pacer = Pacer {
            flags: Arc::clone(&flags),
            control: self.config.capture.then(|| Arc::clone(&self.control)),
            period: Duration::from_secs_f64(
                PERIOD_FRAMES as f64 / f64::from(plan.sample_rate) / self.config.speed,
            ),
        };
        let thread = match plan.format {
            SampleFormat::I16 => pacer.spawn::<i16>(reader, plan.sample_rate),
            SampleFormat::I32 => pacer.spawn::<i32>(reader, plan.sample_rate),
            SampleFormat::F32 => pacer.spawn::<f32>(reader, plan.sample_rate),
            SampleFormat::I24 => Err(EngineError::new(
                EngineErrorKind::Internal,
                "I24 is never offered by the null backend",
            )),
        }?;
        Ok(Box::new(NullStream {
            shared,
            plan: *plan,
            flags,
            thread: Some(thread),
        }))
    }
}

#[derive(Debug, Default)]
struct Flags {
    playing: AtomicBool,
    stop: AtomicBool,
}

struct Pacer {
    flags: Arc<Flags>,
    control: Option<Arc<NullControl>>,
    period: Duration,
}

impl Pacer {
    fn spawn<T>(self, reader: StreamReader, rate: u32) -> EngineResult<JoinHandle<()>>
    where
        T: OutputSample + Copy + Into<f64> + Send + 'static,
    {
        let channels = reader.channels;
        let mut renderer = Renderer::<T>::new(reader, rate);
        std::thread::Builder::new()
            .name("ltmn-null-out".into())
            .spawn(move || {
                let mut buffer = vec![T::silence(); PERIOD_FRAMES * channels];
                let mut next = Instant::now();
                while !self.flags.stop.load(Ordering::Acquire) {
                    if !self.flags.playing.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(1));
                        next = Instant::now();
                        continue;
                    }
                    renderer.render(&mut buffer);
                    if let Some(control) = &self.control {
                        control
                            .lock()
                            .played
                            .extend(buffer.iter().map(|&s| s.into()));
                    }
                    next += self.period;
                    if let Some(wait) = next.checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                }
            })
            .map_err(|err| EngineError::new(EngineErrorKind::Internal, err.to_string()))
    }
}

struct NullStream {
    shared: Arc<SharedState>,
    plan: OutputPlan,
    flags: Arc<Flags>,
    thread: Option<JoinHandle<()>>,
}

impl OutputStream for NullStream {
    fn play(&self) -> EngineResult<()> {
        self.flags.playing.store(true, Ordering::Release);
        Ok(())
    }

    fn pause(&self) -> EngineResult<()> {
        self.flags.playing.store(false, Ordering::Release);
        Ok(())
    }

    fn shared(&self) -> &Arc<SharedState> {
        &self.shared
    }

    fn device_buffer_frames(&self) -> Option<u32> {
        Some(PERIOD_FRAMES as u32)
    }

    fn plan(&self) -> &OutputPlan {
        &self.plan
    }
}

impl Drop for NullStream {
    fn drop(&mut self) {
        self.flags.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
