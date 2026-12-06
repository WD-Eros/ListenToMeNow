//! Output plan selection (ADR-0001, D3.4, D4): a pure function over our own
//! description of a device, independent of cpal, so it is table-tested.

use crate::decode::convert::ChannelMap;
use crate::decode::SourceFormat;
use crate::error::{EngineError, EngineErrorKind, EngineResult};
use crate::output::protocol::MAX_CHANNELS;

/// Sample formats the renderer can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    I16,
    I24,
    I32,
    F32,
}

impl SampleFormat {
    /// Integer depth in bits; `None` for float.
    pub fn int_bits(self) -> Option<u32> {
        match self {
            Self::I16 => Some(16),
            Self::I24 => Some(24),
            Self::I32 => Some(32),
            Self::F32 => None,
        }
    }
}

/// Whether the device is the hardware itself or a system mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceClass {
    /// Exclusive hardware access (ALSA `hw:`): what we send is what plays.
    Direct,
    /// A mixer sits in between (PipeWire, PulseAudio, AAudio, WASAPI shared).
    Shared,
}

/// How the stream rate is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RatePolicy {
    /// Open at the source rate when the device supports it (desktop).
    SourceRate,
    /// Always open at the mixer rate and resample in the engine (Android).
    MixerRate(u32),
}

/// One supported configuration: a channel count and format over a rate range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigRange {
    pub channels: u16,
    pub min_rate: u32,
    pub max_rate: u32,
    pub format: SampleFormat,
}

impl ConfigRange {
    fn supports(&self, channels: u16, rate: u32) -> bool {
        self.channels == channels && (self.min_rate..=self.max_rate).contains(&rate)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCaps {
    pub class: DeviceClass,
    pub policy: RatePolicy,
    pub configs: Vec<ConfigRange>,
}

/// The stream to open for a source on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputPlan {
    pub sample_rate: u32,
    pub channels: u16,
    pub format: SampleFormat,
    pub class: DeviceClass,
    pub channel_map: ChannelMap,
    /// The source rate differs from the stream rate.
    pub resample: bool,
}

impl OutputPlan {
    /// The path itself is transparent (D3.5); gain and dither still matter.
    pub fn transparent_path(&self) -> bool {
        self.class == DeviceClass::Direct && !self.resample && self.channel_map.is_identity()
    }
}

/// Chooses rate, channels and sample format for `source` on `caps`.
pub fn negotiate(caps: &DeviceCaps, source: &SourceFormat) -> EngineResult<OutputPlan> {
    let target = match caps.policy {
        RatePolicy::SourceRate => source.sample_rate,
        RatePolicy::MixerRate(rate) => rate,
    };
    let (channels, channel_map) = pick_channels(caps, source.channels, target)?;
    let sample_rate = pick_rate(caps, channels, target).ok_or_else(|| no_config(caps))?;
    let formats: Vec<SampleFormat> = caps
        .configs
        .iter()
        .filter(|c| c.supports(channels, sample_rate))
        .map(|c| c.format)
        .collect();
    let format =
        pick_format(caps.class, &formats, source.bits_per_sample).ok_or_else(|| no_config(caps))?;
    Ok(OutputPlan {
        sample_rate,
        channels,
        format,
        class: caps.class,
        channel_map,
        resample: sample_rate != source.sample_rate,
    })
}

/// The source layout if the device has it, else mono played as stereo.
/// A layout that plays at `target_rate` without resampling wins over one
/// that does not (a mono-only 16 kHz config must not beat native stereo).
fn pick_channels(
    caps: &DeviceCaps,
    source: u16,
    target_rate: u32,
) -> EngineResult<(u16, ChannelMap)> {
    let candidates: Vec<(u16, ChannelMap)> = [source, 2]
        .into_iter()
        .filter(|&n| usize::from(n) <= MAX_CHANNELS)
        .filter(|&n| caps.configs.iter().any(|c| c.channels == n))
        .filter_map(|n| ChannelMap::between(source, n).map(|map| (n, map)))
        .collect();
    let native =
        |&&(n, _): &&(u16, ChannelMap)| caps.configs.iter().any(|c| c.supports(n, target_rate));
    candidates
        .iter()
        .find(native)
        .or(candidates.first())
        .copied()
        .ok_or_else(|| {
            EngineError::new(
                EngineErrorKind::UnsupportedChannelLayout,
                format!("{source} channels cannot be played on this device"),
            )
        })
}

/// `target` if supported; else the smallest supported rate above it; else
/// the highest supported rate (D4).
fn pick_rate(caps: &DeviceCaps, channels: u16, target: u32) -> Option<u32> {
    let ranges = || caps.configs.iter().filter(|c| c.channels == channels);
    if ranges().any(|c| c.supports(channels, target)) {
        return Some(target);
    }
    ranges()
        .filter(|c| c.min_rate > target)
        .map(|c| c.min_rate)
        .min()
        .or_else(|| ranges().map(|c| c.max_rate).max())
}

/// D3.4. Direct: the deepest integer format, F32 only if that integer
/// format is shallower than the source. Shared: F32, else the deepest
/// integer format.
fn pick_format(
    class: DeviceClass,
    formats: &[SampleFormat],
    source_bits: Option<u32>,
) -> Option<SampleFormat> {
    let deepest_int = formats
        .iter()
        .copied()
        .filter_map(|f| f.int_bits().map(|bits| (bits, f)))
        .max_by_key(|&(bits, _)| bits);
    let has_float = formats.contains(&SampleFormat::F32);
    match (class, deepest_int) {
        (DeviceClass::Shared, _) if has_float => Some(SampleFormat::F32),
        (DeviceClass::Direct, Some((bits, _)))
            if has_float && source_bits.is_some_and(|n| n > bits) =>
        {
            Some(SampleFormat::F32)
        }
        (_, Some((_, format))) => Some(format),
        (_, None) if has_float => Some(SampleFormat::F32),
        (_, None) => None,
    }
}

fn no_config(caps: &DeviceCaps) -> EngineError {
    EngineError::new(
        EngineErrorKind::DeviceUnavailable,
        format!("no usable output configuration among {:?}", caps.configs),
    )
}

#[cfg(test)]
#[path = "negotiate_tests.rs"]
mod tests;
