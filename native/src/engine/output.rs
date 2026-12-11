//! The control thread's side of the output device (ADR-0001, D4, D6):
//! opening with fallbacks, transport, and watching the callback's atomics.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::events::OutputInfo;
use crate::decode::{SourceFormat, SourceRates};
use crate::error::{EngineError, EngineResult};
use crate::output::protocol::{
    stream_channel, unpack_playhead, EndReason, StreamWriter, Transport,
};
use crate::output::quantize::{needs_dither, DitherInputs};
use crate::output::{
    is_bit_perfect, negotiate, DeviceCaps, DeviceProvider, OutputDevice, OutputStream, RatePolicy,
    SampleFormat,
};

/// Formats tried when a device rejects a negotiated plan (cpal's ALSA caps
/// are a cartesian product, not checked combinations).
const MAX_PLAN_ATTEMPTS: usize = 4;
/// How long a fade-out may take before a stream is closed anyway.
const FADE_WAIT: Duration = Duration::from_millis(50);

/// A stream ready for the decoder.
pub(super) struct Opened {
    pub writer: StreamWriter,
    pub accepts: SourceRates,
    /// The chosen device failed and the default device was used.
    pub fallback: Option<EngineError>,
}

/// What the callback reported since the last poll.
#[derive(Debug, Default)]
pub(super) struct Poll {
    /// (segment token, stream frames since the segment start).
    pub playhead: Option<(u16, u64)>,
    /// The end of the stream has been heard (device buffer played out).
    pub ended: Option<EndReason>,
    pub device_error: Option<u8>,
}

struct Live {
    stream: Box<dyn OutputStream>,
    device_paused: bool,
    /// The callback reached an End marker at this time.
    end_seen: Option<(EndReason, Instant)>,
}

pub(super) struct Output {
    devices: Box<dyn DeviceProvider>,
    /// The user's choice; `None` is the system default.
    wanted: Option<String>,
    device: Option<(Box<dyn OutputDevice>, DeviceCaps)>,
    live: Option<Live>,
    gain: f64,
}

impl Output {
    pub fn new(devices: Box<dyn DeviceProvider>) -> Self {
        Self {
            devices,
            wanted: None,
            device: None,
            live: None,
            gain: 1.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.live.is_some()
    }

    /// Chooses another device. The caller restarts playback on it.
    pub fn set_device(&mut self, id: Option<String>) {
        self.close();
        self.wanted = id;
        self.device = None;
    }

    pub fn set_gain(&mut self, gain: f64) {
        self.gain = gain;
        if let Some(live) = &self.live {
            live.stream.shared().set_gain(gain);
        }
    }

    /// Opens a stream for `format`, playing at once if `play`.
    pub fn open(&mut self, format: &SourceFormat, play: bool) -> EngineResult<Opened> {
        self.close();
        let fallback = self.ensure_device()?;
        let (device, caps) = self.device.as_ref().expect("device just opened");
        let mut caps = caps.clone();
        let mut attempt = 0;
        let (stream, writer) = loop {
            let plan = negotiate(&caps, format)?;
            let (writer, reader) = stream_channel(plan.sample_rate, plan.channels.into());
            match device.open_stream(&plan, reader) {
                Ok(stream) => break (stream, writer),
                Err(err) if attempt + 1 < MAX_PLAN_ATTEMPTS && caps.configs.len() > 1 => {
                    log::warn!("plan {plan:?} rejected ({err}); trying another format");
                    caps.configs.retain(|c| c.format != plan.format);
                    attempt += 1;
                }
                Err(err) => return Err(err),
            }
        };
        let accepts = match caps.policy {
            RatePolicy::SourceRate => SourceRates::Only(format.sample_rate),
            RatePolicy::MixerRate(_) => SourceRates::Any,
        };
        let shared = stream.shared();
        shared.set_gain(self.gain);
        let transport = if play {
            Transport::Playing
        } else {
            Transport::Paused
        };
        shared.set_transport(transport);
        if play {
            stream.play()?;
        }
        self.live = Some(Live {
            stream,
            device_paused: !play,
            end_seen: None,
        });
        Ok(Opened {
            writer,
            accepts,
            fallback,
        })
    }

    /// Opens the wanted device, or the default one if that fails. Returns
    /// the failure when it fell back.
    fn ensure_device(&mut self) -> EngineResult<Option<EngineError>> {
        if self.device.is_some() {
            return Ok(None);
        }
        let open = |id: Option<&str>| -> EngineResult<(Box<dyn OutputDevice>, DeviceCaps)> {
            let device = self.devices.open(id)?;
            let caps = device.caps()?;
            Ok((device, caps))
        };
        let (opened, fallback) = match open(self.wanted.as_deref()) {
            Ok(opened) => (opened, None),
            Err(err) if self.wanted.is_some() => {
                log::warn!("output device unavailable ({err}); using the default device");
                (open(None)?, Some(err))
            }
            Err(err) => return Err(err),
        };
        self.device = Some(opened);
        Ok(fallback)
    }

    pub fn set_playing(&mut self, playing: bool) -> EngineResult<()> {
        let Some(live) = self.live.as_mut() else {
            return Ok(());
        };
        if playing {
            live.stream.shared().set_transport(Transport::Playing);
            if live.device_paused {
                live.stream.play()?;
                live.device_paused = false;
            }
        } else {
            live.stream.shared().set_transport(Transport::Paused);
        }
        Ok(())
    }

    /// Fades out (briefly waiting for the callback) and closes the stream.
    pub fn close(&mut self) {
        let Some(live) = self.live.take() else {
            return;
        };
        let shared = live.stream.shared();
        if !live.device_paused {
            shared.set_transport(Transport::Paused);
            let deadline = Instant::now() + FADE_WAIT;
            while shared.transport_ack.load(Ordering::Acquire) != Transport::Paused as u8
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// A jump makes any end seen so far stale.
    pub fn forget_end(&mut self) {
        if let Some(live) = self.live.as_mut() {
            live.end_seen = None;
        }
    }

    /// Forgets the device after a failure, so the next open starts afresh.
    pub fn drop_device(&mut self) {
        self.live = None;
        self.device = None;
    }

    pub fn poll(&mut self) -> Poll {
        let Some(live) = self.live.as_mut() else {
            return Poll::default();
        };
        let shared = live.stream.shared();
        let error = shared.device_error.load(Ordering::Acquire);
        let mut poll = Poll {
            playhead: Some(unpack_playhead(shared.playhead.load(Ordering::Acquire))),
            ended: None,
            device_error: (error != 0).then_some(error),
        };
        // The pause fade is over: stop the device itself.
        let paused = shared.transport.load(Ordering::Acquire) == Transport::Paused as u8;
        let acked = shared.transport_ack.load(Ordering::Acquire) == Transport::Paused as u8;
        if paused && acked && !live.device_paused {
            if let Err(err) = live.stream.pause() {
                log::warn!("pausing the device: {err}");
            }
            live.device_paused = true;
        }
        // R8: an End is trusted only once the callback has handled every
        // flush (a jump), which clears a stale `stream_end`.
        let flush_pending =
            shared.flush_to.load(Ordering::Acquire) > shared.flush_done.load(Ordering::Acquire);
        let end = match shared.stream_end.load(Ordering::Acquire) {
            r if r == EndReason::EndOfQueue as u8 && !flush_pending => Some(EndReason::EndOfQueue),
            r if r == EndReason::Reconfigure as u8 && !flush_pending => {
                Some(EndReason::Reconfigure)
            }
            _ => None,
        };
        // The drain is timed only while the device plays (D6: pause holds).
        let end = end.filter(|_| !paused);
        live.end_seen = match (end, live.end_seen) {
            (Some(reason), Some((seen, at))) if seen == reason => Some((seen, at)),
            (Some(reason), _) => Some((reason, Instant::now())),
            (None, _) => None,
        };
        if let Some((reason, at)) = live.end_seen {
            if at.elapsed() >= drain_time(live.stream.as_ref()) {
                poll.ended = Some(reason);
            }
        }
        poll
    }

    /// Where the track is heard, if a stream is open.
    pub fn info(&self, format: &SourceFormat) -> Option<OutputInfo> {
        let live = self.live.as_ref()?;
        let (device, _) = self.device.as_ref()?;
        let plan = live.stream.plan();
        let resampling = format.sample_rate != plan.sample_rate;
        let dithering = needs_dither(DitherInputs {
            output_is_float: plan.format == SampleFormat::F32,
            output_bits: plan.format.int_bits().unwrap_or(32),
            source_bits: format.bits_per_sample,
            gain: self.gain,
            resampling,
            ramping: false,
        });
        Some(OutputInfo {
            device_name: device.info().name.clone(),
            class: plan.class,
            sample_rate: plan.sample_rate,
            sample_format: plan.format,
            resampling,
            dithering,
            bit_perfect: self.gain == 1.0 && is_bit_perfect(plan, format),
        })
    }

    /// See `DeviceProvider::routine_disconnects`.
    pub fn routine_disconnects(&self) -> bool {
        self.devices.routine_disconnects()
    }

    /// Output rate of the open stream.
    pub fn rate(&self) -> Option<u32> {
        self.live.as_ref().map(|l| l.stream.plan().sample_rate)
    }
}

/// Audio the device still holds once the callback reached the end: two
/// device buffers (ALSA keeps up to one queued) plus a margin.
fn drain_time(stream: &dyn OutputStream) -> Duration {
    let rate = u64::from(stream.plan().sample_rate.max(1));
    let frames = u64::from(stream.device_buffer_frames().unwrap_or(0));
    Duration::from_millis(2 * frames * 1000 / rate) + DRAIN_MARGIN
}

/// AAudio reports one burst as its buffer, while the client buffer, the
/// system mixer and Bluetooth hold far more (up to about 300 ms on A2DP):
/// wait long enough that closing the stream never cuts the last notes.
const DRAIN_MARGIN: Duration = if cfg!(target_os = "android") {
    Duration::from_millis(500)
} else {
    Duration::from_millis(20)
};

impl Drop for Output {
    fn drop(&mut self) {
        self.close();
    }
}
