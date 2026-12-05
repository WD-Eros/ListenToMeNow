use super::*;

/// Decoder-side conversion (symphonia): integer sample / 2^(N-1).
fn to_f64(sample: i32, source_bits: u32) -> f64 {
    sample as f64 / (1u64 << (source_bits - 1)) as f64
}

fn int_range(bits: u32) -> std::ops::RangeInclusive<i32> {
    let half = 1i32 << (bits - 1);
    -half..=half - 1
}

#[test]
fn i16_is_exact_for_every_16_bit_value() {
    for s in int_range(16) {
        let (out, clipped) = i16::quantize(to_f64(s, 16), 0.0);
        assert_eq!(i32::from(out), s);
        assert!(!clipped);
    }
}

#[test]
fn i24_is_exact_for_every_24_bit_value() {
    for s in int_range(24) {
        let (out, clipped) = I24::quantize(to_f64(s, 24), 0.0);
        assert_eq!(out, I24(s), "sample {s}");
        assert!(!clipped);
    }
}

#[test]
fn i32_left_aligns_every_24_bit_value() {
    for s in int_range(24) {
        let (out, clipped) = i32::quantize(to_f64(s, 24), 0.0);
        assert_eq!(out, s << 8, "sample {s}");
        assert!(!clipped);
    }
}

#[test]
fn i32_left_aligns_every_16_bit_value() {
    for s in int_range(16) {
        assert_eq!(i32::quantize(to_f64(s, 16), 0.0).0, s << 16);
    }
}

#[test]
fn i24_left_aligns_every_16_bit_value() {
    for s in int_range(16) {
        assert_eq!(I24::quantize(to_f64(s, 16), 0.0).0, I24(s << 8));
    }
}

#[test]
fn i32_is_exact_for_extreme_32_bit_values() {
    for s in [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX] {
        assert_eq!(i32::quantize(to_f64(s, 32), 0.0).0, s, "sample {s}");
    }
}

#[test]
fn f32_is_exact_for_every_24_bit_value() {
    for s in int_range(24) {
        let y = to_f64(s, 24);
        let (out, clipped) = f32::quantize(y, 0.0);
        assert_eq!(f64::from(out), y, "sample {s}");
        assert!(!clipped);
    }
}

#[test]
fn full_scale_clips_and_reports_it() {
    assert_eq!(i16::quantize(1.0, 0.0), (i16::MAX, true));
    assert_eq!(i16::quantize(-1.5, 0.0), (i16::MIN, true));
    assert_eq!(I24::quantize(2.0, 0.0), (I24((1 << 23) - 1), true));
    assert_eq!(i32::quantize(1.0, 0.0), (i32::MAX, true));
    assert_eq!(f32::quantize(1.25, 0.0), (1.0, true));
    assert_eq!(f32::quantize(-1.25, 0.0), (-1.0, true));
}

#[test]
fn nan_renders_as_silence() {
    assert_eq!(i16::quantize(f64::NAN, 0.0).0, 0);
    assert_eq!(i32::quantize(f64::NAN, 0.0).0, 0);
    assert_eq!(f32::quantize(f64::NAN, 0.0).0, 0.0);
}

#[test]
fn float_output_ignores_dither() {
    assert_eq!(f32::quantize(0.25, 0.9).0, 0.25);
}

#[test]
fn dither_is_added_in_lsb_units() {
    // 0.4 LSB rounds down, 0.4 + 0.3 = 0.7 LSB rounds up.
    let y = 0.4 / 32768.0;
    assert_eq!(i16::quantize(y, 0.0).0, 0);
    assert_eq!(i16::quantize(y, 0.3).0, 1);
}

fn unity() -> DitherInputs {
    DitherInputs {
        output_is_float: false,
        output_bits: 24,
        source_bits: Some(24),
        gain: 1.0,
        resampling: false,
        ramping: false,
    }
}

#[test]
fn no_dither_on_the_bit_perfect_path() {
    assert!(!needs_dither(unity()));
    assert!(!needs_dither(DitherInputs {
        output_bits: 32,
        source_bits: Some(16),
        ..unity()
    }));
}

#[test]
fn dither_whenever_the_signal_is_altered() {
    assert!(needs_dither(DitherInputs {
        gain: 0.5,
        ..unity()
    }));
    assert!(needs_dither(DitherInputs {
        resampling: true,
        ..unity()
    }));
    assert!(needs_dither(DitherInputs {
        ramping: true,
        ..unity()
    }));
    assert!(needs_dither(DitherInputs {
        source_bits: Some(24),
        output_bits: 16,
        ..unity()
    }));
}

#[test]
fn float_output_is_never_dithered() {
    let float = DitherInputs {
        output_is_float: true,
        ..unity()
    };
    assert!(!needs_dither(DitherInputs { gain: 0.5, ..float }));
    assert!(!needs_dither(DitherInputs {
        resampling: true,
        ..float
    }));
}

#[test]
fn tpdf_stays_within_one_lsb_and_is_centered() {
    let mut tpdf = Tpdf::new(42);
    let n = 200_000;
    let mut sum = 0.0;
    for _ in 0..n {
        let d = tpdf.next_lsb();
        assert!((-1.0..1.0).contains(&d), "out of range: {d}");
        sum += d;
    }
    assert!((sum / n as f64).abs() < 0.01, "mean {}", sum / n as f64);
}

#[test]
fn tpdf_is_triangular() {
    // Triangular density: |d| < 0.5 holds 75 % of the mass (uniform would be 50 %).
    let mut tpdf = Tpdf::new(7);
    let n = 200_000;
    let inner = (0..n).filter(|_| tpdf.next_lsb().abs() < 0.5).count();
    let ratio = inner as f64 / n as f64;
    assert!((ratio - 0.75).abs() < 0.01, "ratio {ratio}");
}

#[test]
fn tpdf_zero_seed_still_produces_noise() {
    let mut tpdf = Tpdf::new(0);
    let values: Vec<f64> = (0..8).map(|_| tpdf.next_lsb()).collect();
    assert!(values.iter().any(|&d| d != values[0]));
}

#[test]
fn dithered_error_stays_within_one_and_a_half_lsb() {
    let mut tpdf = Tpdf::new(1);
    let scale = 32768.0;
    for s in int_range(16).step_by(7) {
        let y = to_f64(s, 16) * 0.5; // -6 dB: not representable exactly
        let (out, clipped) = i16::quantize(y, tpdf.next_lsb());
        assert!(!clipped);
        let err = f64::from(out) - y * scale;
        assert!(err.abs() <= 1.5, "error {err} for sample {s}");
    }
}

#[test]
fn lossy_sources_are_always_dithered_on_integer_outputs() {
    // Lossy decoders produce non-integer samples: no bit depth to preserve.
    let lossy = DitherInputs {
        source_bits: None,
        ..unity()
    };
    assert!(needs_dither(lossy));
    assert!(needs_dither(DitherInputs {
        output_bits: 32,
        ..lossy
    }));
    assert!(!needs_dither(DitherInputs {
        output_is_float: true,
        ..lossy
    }));
}

#[test]
fn dither_does_not_report_full_scale_samples_as_clipped() {
    let max = 32767.0 / 32768.0;
    for d in [0.5, 0.99, -0.99] {
        let (top, top_clipped) = i16::quantize(max, d);
        let (bottom, bottom_clipped) = i16::quantize(-1.0, d);
        assert!(!top_clipped && !bottom_clipped, "dither {d}");
        assert!(top >= i16::MAX - 1, "dither {d}: {top}");
        assert!(bottom <= i16::MIN + 1, "dither {d}: {bottom}");
    }
}

#[test]
fn values_that_round_past_full_scale_are_clipped() {
    assert!(i16::quantize(32767.5 / 32768.0, 0.0).1);
    assert!(i16::quantize(-32768.5 / 32768.0, 0.0).1);
    assert!(!i16::quantize(32767.4 / 32768.0, 0.0).1);
}

fn correlation(pairs: &[(f64, f64)]) -> f64 {
    let n = pairs.len() as f64;
    let (sx, sy) = pairs
        .iter()
        .fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let (mx, my) = (sx / n, sy / n);
    let cov: f64 = pairs.iter().map(|(x, y)| (x - mx) * (y - my)).sum();
    let vx: f64 = pairs.iter().map(|(x, _)| (x - mx).powi(2)).sum();
    let vy: f64 = pairs.iter().map(|(_, y)| (y - my).powi(2)).sum();
    cov / (vx * vy).sqrt()
}

#[test]
fn small_related_seeds_give_unrelated_first_samples() {
    // Channel generators are seeded with small integers: the first dither
    // value of seed 2k must not be predictable from the one of seed k.
    let first = |seed: u64| Tpdf::new(seed).next_lsb();
    let pairs: Vec<(f64, f64)> = (1..=512u64).map(|k| (first(k), first(2 * k))).collect();
    let corr = correlation(&pairs);
    assert!(corr.abs() < 0.15, "correlation {corr}");
}

#[test]
fn dithered_error_uses_irrational_inputs() {
    // s * 0.5 inputs only give errors in multiples of 0.5 LSB: use an
    // irrational gain so rounding and dither are really exercised.
    let mut tpdf = Tpdf::new(1);
    let (mut max_err, mut sum, mut n) = (0.0f64, 0.0, 0.0);
    for s in int_range(16).step_by(7) {
        let y = to_f64(s, 16) * std::f64::consts::FRAC_1_PI;
        let (out, clipped) = i16::quantize(y, tpdf.next_lsb());
        assert!(!clipped);
        let err = f64::from(out) - y * 32768.0;
        max_err = max_err.max(err.abs());
        sum += err;
        n += 1.0;
    }
    assert!(max_err <= 1.5 && max_err > 1.0, "max err {max_err}");
    assert!((sum / n).abs() < 0.02, "mean err {}", sum / n);
}

fn mean_out<T: OutputSample>(lsb: f64, to_i: fn(T) -> i64) -> f64 {
    let y = lsb / (1u64 << (T::BITS - 1)) as f64;
    let mut tpdf = Tpdf::new(1);
    let n = 100_000;
    let sum: f64 = (0..n)
        .map(|_| to_i(T::quantize(y, tpdf.next_lsb()).0) as f64)
        .sum();
    sum / n as f64
}

#[test]
fn dithered_output_is_unbiased_for_every_format_and_sign() {
    // E[round(x + TPDF)] == x only if rounding is symmetric and every
    // integer format applies the dither.
    for lsb in [0.3, -0.3, 0.5, -0.5, 100.7, -100.7] {
        for (name, mean) in [
            ("i16", mean_out::<i16>(lsb, i64::from)),
            ("i24", mean_out::<I24>(lsb, |s| i64::from(s.0))),
            ("i32", mean_out::<i32>(lsb, i64::from)),
        ] {
            assert!(
                (mean - lsb).abs() < 0.01,
                "{name}: mean {mean} for {lsb} LSB"
            );
        }
    }
}

#[test]
fn dither_is_added_in_lsb_units_for_every_format_and_sign() {
    assert_eq!(i16::quantize(-0.4 / 32_768.0, -0.3).0, -1);
    assert_eq!(I24::quantize(0.4 / 8_388_608.0, 0.3).0, I24(1));
    assert_eq!(I24::quantize(-0.4 / 8_388_608.0, -0.3).0, I24(-1));
    assert_eq!(i32::quantize(0.4 / 2_147_483_648.0, 0.3).0, 1);
    assert_eq!(i32::quantize(-0.4 / 2_147_483_648.0, -0.3).0, -1);
}

#[test]
fn tpdf_seeds_are_honoured_and_reproducible() {
    let seq = |seed| {
        let mut t = Tpdf::new(seed);
        (0..16).map(|_| t.next_lsb().to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(seq(5), seq(5));
    assert_ne!(seq(5), seq(6));
    assert_ne!(seq(0), seq(1));
}

#[test]
fn tpdf_variance_is_one_sixth() {
    // Sum of two uniforms of width 1: variance 2 * 1/12.
    let mut tpdf = Tpdf::new(3);
    let n = 200_000;
    let var = (0..n).map(|_| tpdf.next_lsb().powi(2)).sum::<f64>() / n as f64;
    assert!((var - 1.0 / 6.0).abs() < 0.0017, "var {var}");
}

#[test]
fn lower_clip_and_infinities_for_every_format() {
    assert_eq!(I24::quantize(-2.0, 0.0), (I24(-(1 << 23)), true));
    assert_eq!(i32::quantize(-2.0, 0.0), (i32::MIN, true));
    assert_eq!(i16::quantize(f64::INFINITY, 0.0), (i16::MAX, true));
    assert_eq!(i16::quantize(f64::NEG_INFINITY, 0.0), (i16::MIN, true));
    assert_eq!(i32::quantize(f64::INFINITY, 0.0), (i32::MAX, true));
    assert_eq!(f32::quantize(f64::INFINITY, 0.0), (1.0, true));
    assert_eq!(i16::quantize(32767.6 / 32768.0, 0.0), (i16::MAX, true));
}

#[test]
fn full_scale_32_bit_values_are_not_clipped() {
    assert!(!i32::quantize(to_f64(i32::MAX, 32), 0.0).1);
    assert!(!i32::quantize(to_f64(i32::MIN, 32), 0.0).1);
}

#[test]
fn constants_and_silence() {
    assert_eq!(<i16 as OutputSample>::BITS, 16);
    assert_eq!(<I24 as OutputSample>::BITS, 24);
    assert_eq!(<i32 as OutputSample>::BITS, 32);
    assert_eq!(<f32 as OutputSample>::BITS, 24);
    let is_float = [
        <i16 as OutputSample>::IS_FLOAT,
        <I24 as OutputSample>::IS_FLOAT,
        <i32 as OutputSample>::IS_FLOAT,
        <f32 as OutputSample>::IS_FLOAT,
    ];
    assert_eq!(is_float, [false, false, false, true]);
    assert_eq!(i16::silence(), 0);
    assert_eq!(I24::silence(), I24(0));
    assert_eq!(i32::silence(), 0);
    assert_eq!(f32::silence(), 0.0);
}

#[test]
fn float_output_is_never_dithered_even_when_deeper_or_ramping() {
    let float = DitherInputs {
        output_is_float: true,
        ..unity()
    };
    assert!(!needs_dither(DitherInputs {
        source_bits: Some(32),
        ..float
    }));
    assert!(!needs_dither(DitherInputs {
        ramping: true,
        ..float
    }));
    assert!(needs_dither(DitherInputs {
        source_bits: Some(32),
        ..unity()
    }));
}
