//! Platform glue (ADR-0001, D9). On Android the Kotlin `AudioBootstrap`
//! hands the app context to Rust (cpal's AAudio host needs it) and reports
//! the mixer rate, which the MixerRate policy opens every stream at (D4).

#[cfg(target_os = "android")]
pub mod android;

/// Mixer rate used when Android does not report one.
pub const FALLBACK_MIXER_RATE: u32 = 48_000;

/// The mixer rate to use for a value read from
/// `AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE` (`0` when absent).
pub fn mixer_rate_from(reported: i32) -> u32 {
    match u32::try_from(reported) {
        Ok(rate) if (8_000..=192_000).contains(&rate) => rate,
        _ => FALLBACK_MIXER_RATE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plausible_mixer_rates_are_kept() {
        for rate in [8_000, 44_100, 48_000, 96_000, 192_000] {
            assert_eq!(mixer_rate_from(rate as i32), rate);
        }
    }

    #[test]
    fn missing_or_absurd_mixer_rates_fall_back_to_48_khz() {
        // Above 192 kHz, cpal's AAudio rate list has no match.
        for raw in [0, -1, 7_999, 192_001, 384_000, i32::MIN, i32::MAX] {
            assert_eq!(mixer_rate_from(raw), FALLBACK_MIXER_RATE, "{raw}");
        }
    }
}
