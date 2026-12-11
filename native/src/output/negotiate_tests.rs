//! Table tests for `negotiate` with device descriptions modelled on real
//! hardware (ADR-0001, test strategy).

use super::*;
use SampleFormat::{F32, I16, I24, I32};

fn discrete(channels: u16, rates: &[u32], formats: &[SampleFormat]) -> Vec<ConfigRange> {
    rates
        .iter()
        .flat_map(|&rate| {
            formats.iter().map(move |&format| ConfigRange {
                channels,
                min_rate: rate,
                max_rate: rate,
                format,
            })
        })
        .collect()
}

fn ranged(channels: &[u16], min: u32, max: u32, formats: &[SampleFormat]) -> Vec<ConfigRange> {
    channels
        .iter()
        .flat_map(|&channels| {
            formats.iter().map(move |&format| ConfigRange {
                channels,
                min_rate: min,
                max_rate: max,
                format,
            })
        })
        .collect()
}

/// Laptop codec through ALSA `hw:` (S16_LE and S32_LE).
fn alc256() -> DeviceCaps {
    DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: discrete(2, &[44_100, 48_000, 88_200, 96_000, 192_000], &[I16, I32]),
    }
}

/// USB headset that only does 44.1 kHz / 16-bit.
fn h340() -> DeviceCaps {
    DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: discrete(2, &[44_100], &[I16]),
    }
}

/// PipeWire default device: any rate, mixer-native float.
fn pipewire() -> DeviceCaps {
    DeviceCaps {
        class: DeviceClass::Shared,
        policy: RatePolicy::SourceRate,
        configs: ranged(&[1, 2], 8_000, 384_000, &[I16, I32, F32]),
    }
}

/// Android AAudio: I16/F32, opened at the 48 kHz mixer rate.
fn aaudio() -> DeviceCaps {
    DeviceCaps {
        class: DeviceClass::Shared,
        policy: RatePolicy::MixerRate(48_000),
        configs: ranged(&[1, 2], 8_000, 192_000, &[I16, F32]),
    }
}

fn source(rate: u32, channels: u16, bits: Option<u32>) -> SourceFormat {
    SourceFormat {
        codec: if bits.is_some() { "flac" } else { "mp3" }.into(),
        sample_rate: rate,
        channels,
        bits_per_sample: bits,
        total_frames: None,
    }
}

fn plan(caps: &DeviceCaps, src: &SourceFormat) -> (u32, u16, SampleFormat, bool, bool) {
    let p = negotiate(caps, src).expect("a plan");
    assert_eq!(p.class, caps.class);
    (
        p.sample_rate,
        p.channels,
        p.format,
        p.resample,
        p.transparent_path(),
    )
}

#[test]
fn direct_device_plays_hires_at_source_rate_in_deepest_integer() {
    let caps = alc256();
    assert_eq!(
        plan(&caps, &source(96_000, 2, Some(24))),
        (96_000, 2, I32, false, true)
    );
    assert_eq!(
        plan(&caps, &source(44_100, 2, Some(16))),
        (44_100, 2, I32, false, true)
    );
}

#[test]
fn unsupported_rates_go_to_the_next_rate_up_else_the_highest() {
    let caps = alc256();
    assert_eq!(
        plan(&caps, &source(22_050, 2, Some(16))),
        (44_100, 2, I32, true, false)
    );
    assert_eq!(
        plan(&caps, &source(176_400, 2, Some(24))),
        (192_000, 2, I32, true, false)
    );
    assert_eq!(
        plan(&caps, &source(384_000, 2, Some(32))),
        (192_000, 2, I32, true, false)
    );
}

#[test]
fn a_limited_usb_device_gets_44k1_16_bit() {
    assert_eq!(
        plan(&h340(), &source(96_000, 2, Some(24))),
        (44_100, 2, I16, true, false)
    );
}

#[test]
fn mono_plays_as_stereo_when_the_device_has_no_mono() {
    let p = negotiate(&h340(), &source(44_100, 1, Some(16))).unwrap();
    assert_eq!((p.channels, p.channel_map), (2, ChannelMap::MonoToStereo));
    assert!(!p.transparent_path());
    let p = negotiate(&pipewire(), &source(44_100, 1, Some(16))).unwrap();
    assert_eq!((p.channels, p.channel_map), (1, ChannelMap::Identity));
}

#[test]
fn shared_devices_get_float_and_never_a_transparent_path() {
    assert_eq!(
        plan(&pipewire(), &source(96_000, 2, Some(24))),
        (96_000, 2, F32, false, false)
    );
}

#[test]
fn mixer_rate_policy_always_opens_at_the_mixer_rate() {
    assert_eq!(
        plan(&aaudio(), &source(44_100, 2, Some(16))),
        (48_000, 2, F32, true, false)
    );
    assert_eq!(
        plan(&aaudio(), &source(48_000, 2, None)),
        (48_000, 2, F32, false, false)
    );
}

/// What cpal 0.18 reports for AAudio's default device: its 15 fixed rates
/// for channel counts 1, 2, 4, 6 and 8, in I16 and F32.
fn cpal_aaudio_default(mixer_rate: u32) -> DeviceCaps {
    const RATES: [u32; 15] = [
        5_512, 8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 64_000,
        88_200, 96_000, 176_400, 192_000,
    ];
    DeviceCaps {
        class: DeviceClass::Shared,
        policy: RatePolicy::MixerRate(mixer_rate),
        configs: [1, 2, 4, 6, 8]
            .into_iter()
            .flat_map(|channels| discrete(channels, &RATES, &[I16, F32]))
            .collect(),
    }
}

#[test]
fn cpal_aaudio_caps_open_at_the_mixer_rate_in_float() {
    for mixer in [44_100, 48_000, 96_000] {
        for (rate, bits) in [(44_100, Some(16)), (48_000, Some(24)), (96_000, None)] {
            let got = plan(&cpal_aaudio_default(mixer), &source(rate, 2, bits));
            assert_eq!(
                got,
                (mixer, 2, F32, rate != mixer, false),
                "{rate} on {mixer}"
            );
        }
    }
    // A 5.1 source keeps its six channels on the default device.
    assert_eq!(
        plan(&cpal_aaudio_default(48_000), &source(44_100, 6, Some(24))).1,
        6
    );
}

#[test]
fn direct_prefers_float_only_when_integers_are_shallower_than_the_source() {
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: discrete(2, &[48_000], &[I16, F32]),
    };
    assert_eq!(plan(&caps, &source(48_000, 2, Some(24))).2, F32);
    assert_eq!(plan(&caps, &source(48_000, 2, Some(16))).2, I16);
    assert_eq!(plan(&caps, &source(48_000, 2, None)).2, I16);
    let deep = DeviceCaps {
        configs: discrete(2, &[48_000], &[I16, I24, F32]),
        ..caps.clone()
    };
    assert_eq!(plan(&deep, &source(48_000, 2, Some(24))).2, I24);
    let float_only = DeviceCaps {
        configs: discrete(2, &[48_000], &[F32]),
        ..caps
    };
    assert_eq!(plan(&float_only, &source(48_000, 2, Some(16))).2, F32);
}

#[test]
fn shared_without_float_uses_the_deepest_integer() {
    let caps = DeviceCaps {
        class: DeviceClass::Shared,
        policy: RatePolicy::SourceRate,
        configs: discrete(2, &[44_100], &[I16, I24]),
    };
    assert_eq!(plan(&caps, &source(44_100, 2, Some(16))).2, I24);
}

#[test]
fn formats_are_chosen_among_configs_valid_at_the_chosen_rate() {
    // 96 kHz only in 16-bit, 48 kHz in 32-bit: a 96 kHz source gets I16.
    let mut configs = discrete(2, &[96_000], &[I16]);
    configs.extend(discrete(2, &[48_000], &[I32]));
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs,
    };
    assert_eq!(
        plan(&caps, &source(96_000, 2, Some(24))),
        (96_000, 2, I16, false, true)
    );
}

#[test]
fn impossible_layouts_and_empty_devices_are_errors() {
    let surround = negotiate(&pipewire(), &source(48_000, 6, Some(24))).unwrap_err();
    assert_eq!(surround.kind, EngineErrorKind::UnsupportedChannelLayout);
    let empty = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: Vec::new(),
    };
    let err = negotiate(&empty, &source(44_100, 2, Some(16))).unwrap_err();
    assert_eq!(err.kind, EngineErrorKind::UnsupportedChannelLayout);
}

#[test]
fn layouts_beyond_the_stream_limit_are_refused_not_planned() {
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: ranged(&[2, 10], 48_000, 48_000, &[I32]),
    };
    let err = negotiate(&caps, &source(48_000, 10, Some(24))).unwrap_err();
    assert_eq!(err.kind, EngineErrorKind::UnsupportedChannelLayout);
}

#[test]
fn a_layout_at_the_native_rate_beats_one_that_needs_resampling() {
    let mut configs = discrete(1, &[16_000], &[I16]);
    configs.extend(ranged(&[2], 44_100, 48_000, &[I16]));
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs,
    };
    let p = negotiate(&caps, &source(44_100, 1, Some(16))).unwrap();
    assert_eq!(
        (p.sample_rate, p.channels, p.channel_map, p.resample),
        (44_100, 2, ChannelMap::MonoToStereo, false)
    );
}
