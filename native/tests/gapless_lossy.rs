//! Gapless playback of lossy pairs (MP3 with a LAME tag, Ogg Vorbis): the
//! encoder delay and padding must be trimmed, so two halves of one chirp
//! play back at exactly the original length and alignment.
//! Fixtures: tests/fixtures/generate.sh.

mod common;

use std::path::PathBuf;

use common::harness::Harness;

const TOTAL_FRAMES: usize = 66_150; // 1.5 s at 44.1 kHz
const SPLIT: u64 = 30_001;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The chirp generate.sh encodes (left, right) at frame `i`.
fn chirp(i: usize) -> [f64; 2] {
    let t = i as f64 / 44_100.0;
    let tau = 2.0 * std::f64::consts::PI;
    [
        0.7 * (tau * (200.0 * t + 1500.0 * t * t)).sin(),
        0.5 * (tau * (300.0 * t + 1200.0 * t * t) + 0.3).sin(),
    ]
}

/// Largest error against the chirp shifted by `lag` frames: (away from the
/// split, within 1024 frames of it). The first and last 2048 frames are
/// left out (encoder edges at the very start and end).
fn errors(out: &[f32], lag: i64) -> (f64, f64) {
    let (mut away, mut near) = (0f64, 0f64);
    for (i, frame) in out.as_chunks::<2>().0.iter().enumerate() {
        let j = i as i64 + lag;
        if i < 2048 || i + 2048 > TOTAL_FRAMES || j < 0 {
            continue;
        }
        let want = chirp(j as usize);
        let err = (f64::from(frame[0]) - want[0])
            .abs()
            .max((f64::from(frame[1]) - want[1]).abs());
        if (i as i64 - SPLIT as i64).abs() < 1024 {
            near = near.max(err);
        } else {
            away = away.max(err);
        }
    }
    (away, near)
}

/// Measured (2026-12-06): at lag 0 the error is at most 0.071 away from the
/// split and 0.153 near it (each half is encoded on its own); a lag of one
/// frame raises both above 0.26. The bounds sit between the two.
const MAX_ERROR_AWAY: f64 = 0.15;
const MAX_ERROR_NEAR_SPLIT: f64 = 0.2;

fn assert_gapless(ext: &str) {
    let paths = vec![
        fixture(&format!("gapless_a.{ext}")),
        fixture(&format!("gapless_b.{ext}")),
    ];
    let played = Harness::<f32>::start(paths, |ch| ch).finish();
    assert_eq!(played.failed, []);
    assert_eq!(played.segments, [(0, 0), (1, SPLIT)], "{ext}: split frame");
    assert_eq!(played.streams.len(), 1);
    let out = &played.streams[0];
    assert_eq!(out.len() / 2, TOTAL_FRAMES, "{ext}: total length");
    let (away, near) = errors(out, 0);
    assert!(away < MAX_ERROR_AWAY, "{ext}: misaligned ({away:.4})");
    assert!(
        near < MAX_ERROR_NEAR_SPLIT,
        "{ext}: step at the split ({near:.4})"
    );
    // The bounds do detect a one-frame shift.
    for lag in [-1, 1] {
        let (away, near) = errors(out, lag);
        assert!(
            away > MAX_ERROR_AWAY && near > MAX_ERROR_NEAR_SPLIT,
            "{ext}: lag {lag}"
        );
    }
}

#[test]
fn mp3_pair_is_gapless() {
    assert_gapless("mp3");
}

#[test]
fn vorbis_pair_is_gapless() {
    assert_gapless("ogg");
}
