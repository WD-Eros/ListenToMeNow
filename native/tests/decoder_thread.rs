//! Seek, skip and failure handling of the decoder thread, rendered through
//! a manual output (ADR-0001, D1, D6).

mod common;

use common::harness::{Harness, BLOCK};
use common::{noise, temp_path, write_flac, Signal};
use rust_lib_listen_to_me_now::decode::DecoderCmd;
use rust_lib_listen_to_me_now::error::EngineErrorKind;

/// Frames after a flush that may still be fading in (5 ms is 221 frames).
const AFTER_FADE: usize = 300;

fn same_layout(channels: u16) -> u16 {
    channels
}

fn as_i16(samples: &[i32]) -> Vec<i16> {
    samples.iter().map(|&s| s as i16).collect()
}

/// Source frames `from..` of a 16-bit stereo signal, as rendered in i16.
fn tail(signal: &Signal, from: usize) -> Vec<i16> {
    as_i16(&signal.samples[from * 2..])
}

/// The output ends with `expected`, exactly.
fn assert_ends_with(out: &[i16], expected: &[i16]) {
    assert!(out.len() >= expected.len(), "output too short");
    let got = &out[out.len() - expected.len()..];
    let first_bad = got.iter().zip(expected).position(|(a, b)| a != b);
    assert_eq!(first_bad, None, "output differs from the expected tail");
}

#[test]
fn a_seek_resumes_exactly_at_the_target_frame() {
    // 4.5 s: longer than the 2 s ring, so the seek lands mid-decode.
    let src = noise(200_000, 2, 16, 44_100, 51);
    let mut h = Harness::<i16>::start(vec![write_flac(&src, "seek.flac")], same_layout);
    h.run_until(|h| h.rendered.len() >= 20 * BLOCK * 2);
    h.send(DecoderCmd::Seek {
        of: 0,
        token: 7,
        frame: 150_000,
    });
    let h = h.finish();
    assert_eq!(h.failed, []);
    assert_eq!(h.segments.len(), 2);
    assert_eq!(h.segments[1].0, 7);
    assert_eq!(h.xruns, 0);
    assert_ends_with(&h.streams[0], &tail(&src, 150_000 + AFTER_FADE));
}

#[test]
fn the_playhead_counts_frames_of_the_new_segment() {
    let src = noise(200_000, 2, 16, 44_100, 52);
    let mut h = Harness::<i16>::start(vec![write_flac(&src, "playhead.flac")], same_layout);
    h.run_until(|h| h.rendered.len() >= 10 * BLOCK * 2);
    h.send(DecoderCmd::Seek {
        of: 0,
        token: 3,
        frame: 120_000,
    });
    h.run_until(|h| h.playhead().0 == 3 && h.playhead().1 >= 4_000);
    // Everything rendered since the segment started matches the source.
    let (_, frames) = h.playhead();
    let frames = frames as usize;
    let since_fade = &src.samples[(120_000 + AFTER_FADE) * 2..(120_000 + frames) * 2];
    let rendered = &h.rendered[..];
    assert_ends_with(rendered, &as_i16(since_fade));
}

#[test]
fn play_during_playback_skips_to_another_track() {
    let a = noise(200_000, 2, 16, 44_100, 53);
    let b = noise(30_000, 2, 16, 44_100, 54);
    let b_path = write_flac(&b, "skip_target.flac");
    let mut h = Harness::<i16>::start(vec![write_flac(&a, "skip_from.flac")], same_layout);
    h.run_until(|h| h.rendered.len() >= 10 * BLOCK * 2);
    h.send(DecoderCmd::Play {
        token: 5,
        path: b_path,
        start_frame: 1_234,
    });
    let h = h.finish();
    assert_eq!(h.failed, []);
    assert_eq!(h.segments.last().map(|s| s.0), Some(5));
    assert_eq!(h.streams.len(), 1, "same format: same stream");
    assert_ends_with(&h.streams[0], &tail(&b, 1_234 + AFTER_FADE));
}

#[test]
fn seeking_past_the_end_continues_with_the_next_track() {
    let a = noise(200_000, 2, 16, 44_100, 55);
    let b = noise(20_000, 2, 16, 44_100, 56);
    let paths = vec![
        write_flac(&a, "past_end_a.flac"),
        write_flac(&b, "past_end_b.flac"),
    ];
    let mut h = Harness::<i16>::start(paths, same_layout);
    h.run_until(|h| h.segments.len() == 1 && h.rendered.len() >= 4 * BLOCK * 2);
    h.send(DecoderCmd::Seek {
        of: 0,
        token: 9,
        frame: 10_000_000,
    });
    let h = h.finish();
    assert_eq!(h.failed, []);
    let tokens: Vec<u16> = h.segments.iter().map(|s| s.0).collect();
    assert_eq!(tokens, [0, 9, 1]);
    assert_eq!(
        h.segments[1].1, h.segments[2].1,
        "nothing decoded past the end"
    );
    assert_ends_with(&h.streams[0], &tail(&b, AFTER_FADE));
}

#[test]
fn a_missing_first_track_is_reported_and_the_next_one_plays() {
    let b = noise(15_000, 2, 16, 44_100, 57);
    let paths = vec![
        temp_path("does_not_exist.flac"),
        write_flac(&b, "after_missing.flac"),
    ];
    let h = Harness::<i16>::start(paths, same_layout).finish();
    assert_eq!(h.failed, [(0, EngineErrorKind::FileNotFound)]);
    assert_eq!(h.segments, [(1, 0)]);
    assert_eq!(h.streams, [as_i16(&b.samples)]);
}
