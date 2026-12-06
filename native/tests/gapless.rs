//! Gapless playback through the decoder thread and the renderer
//! (ADR-0001, D5, test strategy): consecutive tracks must come out as one
//! continuous signal, sample for sample.

mod common;

use common::harness::Harness;
use common::{noise, sine, temp_path, write_flac, write_wav, Signal};
use rust_lib_listen_to_me_now::error::EngineErrorKind;

/// Splits `signal` into consecutive parts at the given frames.
fn split(signal: &Signal, at: &[usize]) -> Vec<Signal> {
    let ch = usize::from(signal.channels);
    let mut bounds = vec![0];
    bounds.extend_from_slice(at);
    bounds.push(signal.frames());
    bounds
        .windows(2)
        .map(|w| Signal {
            samples: signal.samples[w[0] * ch..w[1] * ch].to_vec(),
            ..signal.clone()
        })
        .collect()
}

fn same_layout(channels: u16) -> u16 {
    channels
}

fn stereo(_: u16) -> u16 {
    2
}

/// Integer output of an N-bit signal at unity: the source, left-aligned.
fn left_aligned(signal: &Signal, output_bits: u32) -> Vec<i32> {
    let shift = output_bits - signal.bits;
    signal.samples.iter().map(|&s| s << shift).collect()
}

#[test]
fn a_flac_split_off_the_block_grid_plays_back_bit_exact() {
    let whole = noise(100_000, 2, 24, 44_100, 41);
    let parts = split(&whole, &[41_234]);
    let paths = vec![
        write_flac(&parts[0], "gapless_a.flac"),
        write_flac(&parts[1], "gapless_b.flac"),
    ];
    let played = Harness::<i32>::start(paths, same_layout).finish();
    assert_eq!(played.failed, []);
    assert_eq!(played.segments, [(0, 0), (1, 41_234)]);
    assert_eq!(played.streams.len(), 1, "no reconfiguration");
    assert!(
        played.streams[0] == left_aligned(&whole, 32),
        "output differs from the unsplit source"
    );
    assert_eq!(played.xruns, 0);
}

#[test]
fn mixed_containers_with_the_same_format_share_one_stream() {
    let whole = noise(60_000, 2, 16, 48_000, 42);
    let parts = split(&whole, &[10_001, 35_777]);
    let paths = vec![
        write_flac(&parts[0], "mixed_a.flac"),
        write_wav(&parts[1], "mixed_b.wav"),
        write_flac(&parts[2], "mixed_c.flac"),
    ];
    let played = Harness::<i16>::start(paths, same_layout).finish();
    assert_eq!(played.segments, [(0, 0), (1, 10_001), (2, 35_777)]);
    let expected: Vec<i16> = whole.samples.iter().map(|&s| s as i16).collect();
    assert_eq!(played.streams, [expected]);
}

#[test]
fn a_rate_change_ends_the_stream_and_continues_in_a_new_one() {
    let a = noise(20_000, 2, 16, 44_100, 43);
    let b = noise(15_000, 2, 16, 48_000, 44);
    let c = noise(12_345, 2, 16, 48_000, 45);
    let paths = vec![
        write_flac(&a, "rate_a.flac"),
        write_flac(&b, "rate_b.flac"),
        write_flac(&c, "rate_c.flac"),
    ];
    let played = Harness::<i32>::start(paths, same_layout).finish();
    assert_eq!(played.segments, [(0, 0), (1, 0), (2, 15_000)]);
    let mut bc = left_aligned(&b, 32);
    bc.extend(left_aligned(&c, 32));
    assert_eq!(played.streams.len(), 2);
    assert!(played.streams[0] == left_aligned(&a, 32), "first stream");
    assert!(
        played.streams[1] == bc,
        "second stream is B then C, gapless"
    );
    assert_eq!(played.xruns, 0);
}

#[test]
fn a_mono_track_continues_a_stereo_stream_duplicated() {
    let a = noise(9_000, 2, 16, 44_100, 46);
    let b = sine(7_000, 1, 16, 44_100, 440.0);
    let paths = vec![write_flac(&a, "mono_a.flac"), write_flac(&b, "mono_b.flac")];
    let played = Harness::<i16>::start(paths, stereo).finish();
    let mut expected: Vec<i16> = a.samples.iter().map(|&s| s as i16).collect();
    expected.extend(b.samples.iter().flat_map(|&s| [s as i16, s as i16]));
    assert_eq!(played.streams, [expected]);
}

#[test]
fn an_unreadable_track_is_skipped_without_a_gap() {
    let a = noise(8_000, 2, 16, 44_100, 47);
    let c = noise(6_000, 2, 16, 44_100, 48);
    let broken = temp_path("broken.flac");
    std::fs::write(&broken, b"fLaC but not really a flac file").unwrap();
    let paths = vec![
        write_flac(&a, "skip_a.flac"),
        broken,
        write_flac(&c, "skip_c.flac"),
    ];
    let played = Harness::<i16>::start(paths, same_layout).finish();
    assert_eq!(played.failed.len(), 1);
    assert_eq!(played.failed[0].0, 1);
    assert_ne!(played.failed[0].1, EngineErrorKind::Internal);
    assert_eq!(played.segments, [(0, 0), (2, 8_000)]);
    let mut expected: Vec<i16> = a.samples.iter().map(|&s| s as i16).collect();
    expected.extend(c.samples.iter().map(|&s| s as i16));
    assert_eq!(played.streams, [expected]);
}
