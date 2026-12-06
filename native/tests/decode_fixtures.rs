//! Real-codec fixtures (tests/fixtures/generate.sh, ffmpeg 6.1): seek
//! accuracy and format detection for lossy and container-specific paths.

mod common;

use std::path::{Path, PathBuf};

use common::{noise, temp_path, write_flac};
use rust_lib_listen_to_me_now::decode::source::TrackSource;
use rust_lib_listen_to_me_now::error::EngineErrorKind;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn decode_all(source: &mut TrackSource) -> Vec<f64> {
    let mut out = Vec::new();
    while source.read_into(&mut out).expect("decode") > 0 {}
    out
}

/// Where `decoded` starts inside `full`, searching `target ± tolerance` frames.
fn start_frame(
    full: &[f64],
    decoded: &[f64],
    ch: usize,
    target: usize,
    tolerance: usize,
) -> Option<usize> {
    let lo = target.saturating_sub(tolerance);
    let hi = (target + tolerance).min(full.len() / ch);
    (lo..=hi).find(|&f| full[f * ch..] == *decoded)
}

/// Seeks (always after reaching end of stream, then mid-stream) must land
/// on the requested frame, i.e. return exactly the tail of a full decode.
fn check_seek_accuracy(name: &str, tolerance: usize) {
    let path = fixture(name);
    let mut source = TrackSource::open(&path).expect("open");
    let ch = usize::from(source.format().channels);
    let full = decode_all(&mut source);
    let frames = full.len() / ch;
    assert!(frames > 60_000, "{name}: decoded only {frames} frames");
    for target in [1, 4097, 30_000, 2, frames - 100, 60_000] {
        source
            .seek_to_frame(target as u64)
            .unwrap_or_else(|e| panic!("{name}: seek {target}: {e}"));
        let decoded = decode_all(&mut source);
        let start = start_frame(&full, &decoded, ch, target, tolerance);
        assert!(
            start.is_some_and(|s| s.abs_diff(target) <= tolerance),
            "{name}: seek to {target} returned {} frames, start {start:?}",
            decoded.len() / ch
        );
    }
}

#[test]
fn vorbis_seek_is_sample_accurate() {
    check_seek_accuracy("vorbis.ogg", 0);
}

#[test]
fn mp3_seek_is_sample_accurate() {
    check_seek_accuracy("lame.mp3", 0);
}

#[test]
fn alac_seek_is_sample_accurate() {
    check_seek_accuracy("alac24.m4a", 0);
}

#[test]
fn aac_seek_lands_on_the_target_after_end_of_stream() {
    // symphonia's AAC decoder keeps random state (noise substitution), so
    // a seek cannot reproduce a continuous decode bit for bit. Check the
    // position instead: right length, and a near-identical waveform (a
    // misplaced chirp would differ by orders of magnitude more).
    let mut source = TrackSource::open(&fixture("aac.m4a")).expect("open");
    let full = decode_all(&mut source);
    for target in [4097usize, 30_000, 60_000] {
        source.seek_to_frame(target as u64).expect("seek");
        let decoded = decode_all(&mut source);
        assert_eq!(
            decoded.len(),
            full.len() - target * 2,
            "aac: length after seek {target}"
        );
        let max_diff = decoded
            .iter()
            .zip(&full[target * 2..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(max_diff < 0.01, "aac: seek {target} max diff {max_diff}");
    }
}

#[test]
fn mkv_seek_is_accurate_to_its_millisecond_timestamps() {
    // Matroska stores ms timestamps: 1 ms = 44.1 frames of ambiguity.
    check_seek_accuracy("flac.mkv", 45);
}

#[test]
fn alac_is_reported_as_24_bit_lossless() {
    let source = TrackSource::open(&fixture("alac24.m4a")).unwrap();
    assert_eq!(source.format().codec, "alac");
    assert_eq!(source.format().bits_per_sample, Some(24));
}

#[test]
fn lossy_codecs_have_no_bit_depth() {
    for name in ["vorbis.ogg", "lame.mp3", "aac.m4a"] {
        let source = TrackSource::open(&fixture(name)).unwrap();
        assert_eq!(source.format().bits_per_sample, None, "{name}");
    }
}

#[test]
fn truncated_flac_plays_what_it_has_then_ends() {
    let signal = noise(40_000, 2, 16, 44_100, 21);
    let bytes = std::fs::read(write_flac(&signal, "whole.flac")).unwrap();
    let path = temp_path("truncated.flac");
    std::fs::write(&path, &bytes[..bytes.len() * 2 / 3]).unwrap();
    let mut source = TrackSource::open(&path).unwrap();
    let decoded = decode_all(&mut source);
    let frames = decoded.len() / 2;
    assert!(frames > 16_000 && frames < 40_000, "{frames} frames");
    assert!(decoded == signal.expected_f64()[..decoded.len()]);
}

#[test]
fn unreadable_file_is_reported_as_access_denied() {
    use std::os::unix::fs::PermissionsExt;
    let path = temp_path("no-permission.flac");
    std::fs::write(&path, b"fLaC").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = TrackSource::open(&path);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    if std::fs::File::open(&path).is_ok() && nix_is_root() {
        return; // root ignores permissions: nothing to test
    }
    assert_eq!(result.unwrap_err().kind, EngineErrorKind::AccessDenied);
}

fn nix_is_root() -> bool {
    std::env::var("USER").is_ok_and(|u| u == "root")
}

#[test]
fn directory_is_an_invalid_argument() {
    let dir = temp_path("a-directory.flac");
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(
        TrackSource::open(&dir).unwrap_err().kind,
        EngineErrorKind::InvalidArgument
    );
}
