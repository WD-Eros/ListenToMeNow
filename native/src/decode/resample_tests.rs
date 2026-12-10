//! Resampler contract: exact length, alignment, chunk independence, and a
//! recorded quality floor (ADR-0001, D4, test strategy).

use super::*;
use std::f64::consts::PI;

/// Interleaved stereo sine (right channel phase-shifted) at `rate`.
fn sine(frames: usize, rate: u32, freq: f64, amp: f64) -> Vec<f64> {
    (0..frames)
        .flat_map(|i| {
            let t = i as f64 / f64::from(rate);
            [
                amp * (2.0 * PI * freq * t).sin(),
                amp * (2.0 * PI * freq * t + 1.0).sin(),
            ]
        })
        .collect()
}

fn resample_all(input: &[f64], from: u32, to: u32, pieces: &[usize]) -> Vec<f64> {
    let mut r = StreamResampler::new(from, to, 2).unwrap();
    let mut out = Vec::new();
    let mut rest = input;
    let mut i = 0;
    while !rest.is_empty() {
        let n = (pieces[i % pieces.len()] * 2).min(rest.len());
        r.process(&rest[..n], &mut out).unwrap();
        rest = &rest[n..];
        i += 1;
    }
    r.finish(&mut out).unwrap();
    out
}

#[test]
fn scale_rounds_to_nearest_in_integers() {
    assert_eq!(scale(44_100, 44_100, 48_000), 48_000);
    assert_eq!(scale(1, 44_100, 48_000), 1); // 1.088
    assert_eq!(scale(11, 48_000, 44_100), 10); // 10.106
    assert_eq!(scale(441, 88_200, 48_000), 240); // 240.0
                                                 // No overflow on long streams (days of audio at 384 kHz).
    let long = u64::from(u32::MAX) * 1000;
    let exact = long as f64 * 384_000.0 / 44_100.0;
    assert!((scale(long, 44_100, 384_000) as f64 - exact).abs() <= 1.0);
}

#[test]
fn output_length_is_exact_for_every_rate_pair() {
    let pairs = [
        (44_100, 48_000),
        (48_000, 44_100),
        (96_000, 48_000),
        (44_100, 96_000),
        (88_200, 44_100),
        (192_000, 44_100),
    ];
    for (from, to) in pairs {
        for frames in [1, 1_000, 4_095, 4_096, 4_097, 30_001] {
            let input = sine(frames, from, 440.0, 0.5);
            let out = resample_all(&input, from, to, &[frames]);
            let expected = scale(frames as u64, from, to) as usize;
            assert_eq!(out.len() / 2, expected, "{from}->{to}, {frames} frames");
        }
    }
}

#[test]
fn packet_sizes_do_not_change_a_single_bit() {
    let input = sine(50_000, 44_100, 997.0, 0.7);
    let whole = resample_all(&input, 44_100, 48_000, &[50_000]);
    for pieces in [&[1_152][..], &[4_096], &[1, 7, 4_095, 333], &[10_000, 1]] {
        let out = resample_all(&input, 44_100, 48_000, pieces);
        assert!(out == whole, "pieces {pieces:?}");
    }
}

/// Largest error against the ideal sine at the output rate, shifted by
/// `lag` frames, ignoring `edge` frames at both ends; and the SNR in dB.
fn error_vs_ideal(out: &[f64], to: u32, freq: f64, amp: f64, lag: i64, edge: usize) -> (f64, f64) {
    let ideal = sine(out.len() / 2 + 4, to, freq, amp);
    let (mut max, mut noise, mut signal) = (0f64, 0f64, 0f64);
    for i in edge..out.len() / 2 - edge {
        let j = (i as i64 + lag) as usize;
        for c in 0..2 {
            let want = ideal[2 * j + c];
            let err = out[2 * i + c] - want;
            max = max.max(err.abs());
            noise += err * err;
            signal += want * want;
        }
    }
    (max, 10.0 * (signal / noise).log10())
}

/// Quality floor. Measured 2026-12-10 with `--nocapture`: 218-222 dB SNR
/// on a 1 kHz sine for every pair below (f64 throughout), and -214 dB of
/// aliasing residue. The bounds leave a margin under those values.
const MIN_SNR_DB: f64 = 200.0;

#[test]
fn output_is_aligned_with_the_input_and_clean() {
    for (from, to) in [
        (44_100, 48_000),
        (96_000, 48_000),
        (48_000, 44_100),
        (44_100, 96_000),
    ] {
        let input = sine(from as usize, from, 1_000.0, 0.5);
        let out = resample_all(&input, from, to, &[1_000]);
        let edge = to as usize / 20; // 50 ms: start-up and flush transients
        let (max, snr) = error_vs_ideal(&out, to, 1_000.0, 0.5, 0, edge);
        println!("{from}->{to}: max error {max:.2e}, SNR {snr:.1} dB");
        assert!(snr > MIN_SNR_DB, "{from}->{to}: SNR {snr:.1} dB");
        let (shifted, _) = error_vs_ideal(&out, to, 1_000.0, 0.5, 1, edge);
        assert!(
            shifted > 1e3 * max,
            "{from}->{to}: a 1-frame lag must be visible"
        );
    }
}

#[test]
fn content_above_the_new_nyquist_is_removed() {
    // 30 kHz at 96 kHz cannot exist at 44.1 kHz: it must not fold back.
    let input = sine(96_000, 96_000, 30_000.0, 0.5);
    let out = resample_all(&input, 96_000, 44_100, &[96_000]);
    let edge = 2_205;
    let peak = out[2 * edge..out.len() - 2 * edge]
        .iter()
        .fold(0f64, |m, &x| m.max(x.abs()));
    let db = 20.0 * (peak / 0.5).log10();
    println!("30 kHz -> 44.1 kHz: residue {db:.1} dB");
    assert!(db < -200.0, "aliasing residue {db:.1} dB");
}

#[test]
fn reset_starts_a_fresh_aligned_stream() {
    let input = sine(20_000, 44_100, 1_000.0, 0.5);
    let mut r = StreamResampler::new(44_100, 48_000, 2).unwrap();
    let mut first = Vec::new();
    r.process(&input[..10_000], &mut first).unwrap();
    r.reset();
    let mut out = Vec::new();
    r.process(&input, &mut out).unwrap();
    r.finish(&mut out).unwrap();
    assert!(out == resample_all(&input, 44_100, 48_000, &[20_000]));
}

#[test]
fn rate_pairs_that_would_need_a_huge_fft_are_refused() {
    for (from, to) in [(1, 48_000), (7, 48_000), (3, 1_000_001)] {
        let err = StreamResampler::new(from, to, 2).unwrap_err();
        assert_eq!(err.kind, EngineErrorKind::UnsupportedFormat, "{from}->{to}");
    }
    // Every rate a real file uses still works, against both output rates.
    let rates = [
        8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200,
    ];
    for from in rates
        .into_iter()
        .chain([96_000, 176_400, 192_000, 352_800, 384_000, 768_000])
    {
        for to in [44_100, 48_000] {
            assert!(StreamResampler::new(from, to, 2).is_ok(), "{from}->{to}");
        }
    }
}
