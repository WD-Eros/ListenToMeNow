//! Playback through the resampler (ADR-0001, D4, D5): gapless and
//! bit-identical to resampling the unsplit signal, exact lengths, segment
//! positions in output frames, seeks.

mod common;

use common::harness::{Harness, BLOCK};
use common::{noise, write_flac, Signal};
use rust_lib_listen_to_me_now::decode::resample::{scale, StreamResampler};
use rust_lib_listen_to_me_now::decode::{DecoderCmd, SourceRates};

const OUT: u32 = 48_000;
/// Frames after a flush that may still be fading in (5 ms is 240 frames).
const AFTER_FADE: usize = 300;

fn same_layout(channels: u16) -> u16 {
    channels
}

/// Desktop policy on a 48 kHz-only device: one stream per source rate.
fn to_48k(rate: u32) -> (u32, SourceRates) {
    (OUT, SourceRates::Only(rate))
}

/// Mixer-rate policy: one 48 kHz stream for every source rate.
fn mixer_48k(_: u32) -> (u32, SourceRates) {
    (OUT, SourceRates::Any)
}

/// Noise 12 dB below full scale. A band-limited resampler overshoots
/// full-scale noise (Gibbs), and the renderer would clip it: real music has
/// headroom, and the clip counter covers the rest.
fn quiet_noise(frames: usize, bits: u32, rate: u32, seed: u64) -> Signal {
    let mut signal = noise(frames, 2, bits, rate, seed);
    signal.samples.iter_mut().for_each(|s| *s /= 4);
    signal
}

fn split(signal: &Signal, at: usize) -> (Signal, Signal) {
    let ch = usize::from(signal.channels);
    let part = |range: std::ops::Range<usize>| Signal {
        samples: signal.samples[range.start * ch..range.end * ch].to_vec(),
        ..signal.clone()
    };
    (part(0..at), part(at..signal.frames()))
}

/// What the resampler makes of `samples` (exact f64 source values), as f32.
fn resampled(samples: &[f64], from: u32) -> Vec<f32> {
    let mut r = StreamResampler::new(from, OUT, 2).unwrap();
    let mut out = Vec::new();
    r.process(samples, &mut out).unwrap();
    r.finish(&mut out).unwrap();
    out.iter().map(|&x| x as f32).collect()
}

fn assert_ends_with(out: &[f32], expected: &[f32]) {
    assert!(out.len() >= expected.len(), "output too short");
    let got = &out[out.len() - expected.len()..];
    let first_bad = got.iter().zip(expected).position(|(a, b)| a != b);
    assert_eq!(first_bad, None, "output differs from the expected tail");
}

#[test]
fn a_split_played_through_the_resampler_equals_the_unsplit_signal() {
    let whole = quiet_noise(100_000, 24, 44_100, 81);
    let (a, b) = split(&whole, 41_234);
    let paths = vec![write_flac(&a, "rs_a.flac"), write_flac(&b, "rs_b.flac")];
    let played = Harness::<f32>::start_with(paths, same_layout, to_48k).finish();
    assert_eq!(played.failed, []);
    let boundary = scale(41_234, 44_100, OUT);
    assert_eq!(played.segments, [(0, 0), (1, boundary)]);
    assert_eq!(played.streams.len(), 1);
    let expected = resampled(&whole.expected_f64(), 44_100);
    assert_eq!(played.streams[0].len(), expected.len(), "exact length");
    assert!(
        played.streams[0] == expected,
        "not bit-identical to the unsplit signal"
    );
    assert_eq!(played.xruns, 0);
}

#[test]
fn a_mixer_rate_stream_takes_every_rate_without_reopening() {
    let a = quiet_noise(20_000, 16, 44_100, 82);
    let b = quiet_noise(15_000, 16, 48_000, 83);
    let c = quiet_noise(9_999, 16, 96_000, 84);
    let paths = vec![
        write_flac(&a, "mix_a.flac"),
        write_flac(&b, "mix_b.flac"),
        write_flac(&c, "mix_c.flac"),
    ];
    let played = Harness::<f32>::start_with(paths, same_layout, mixer_48k).finish();
    assert_eq!(played.streams.len(), 1, "no reconfiguration");
    let a_len = scale(20_000, 44_100, OUT);
    assert_eq!(played.segments, [(0, 0), (1, a_len), (2, a_len + 15_000)]);
    let out = &played.streams[0];
    let total = a_len + 15_000 + scale(9_999, 96_000, OUT);
    assert_eq!(out.len() as u64, total * 2, "exact total length");
    // A and C are flushed exactly at their ends; B passes untouched.
    let a_out = resampled(&a.expected_f64(), 44_100);
    assert!(out[..a_out.len()] == a_out[..], "first track");
    let b_range = 2 * a_len as usize..2 * (a_len as usize + 15_000);
    let b_exact: Vec<f32> = b.expected_f64().iter().map(|&x| x as f32).collect();
    assert!(
        out[b_range] == b_exact[..],
        "native-rate track is bit-exact"
    );
    assert_ends_with(out, &resampled(&c.expected_f64(), 96_000));
}

#[test]
fn a_seek_restarts_the_resampler_at_the_target() {
    let src = quiet_noise(200_000, 16, 44_100, 85);
    let paths = vec![write_flac(&src, "rs_seek.flac")];
    let mut h = Harness::<f32>::start_with(paths, same_layout, to_48k);
    h.run_until(|h| h.rendered.len() >= 10 * BLOCK * 2);
    h.send(DecoderCmd::Seek {
        of: 0,
        token: 4,
        frame: 120_000,
    });
    let h = h.finish();
    assert_eq!(h.segments.last().map(|s| s.0), Some(4));
    let fresh = resampled(&src.expected_f64()[2 * 120_000..], 44_100);
    assert_ends_with(&h.streams[0], &fresh[2 * AFTER_FADE..]);
}

#[test]
fn a_file_with_an_implausible_rate_is_skipped_not_fatal() {
    // A corrupt header claiming 1 Hz used to make rubato allocate gigabytes.
    let bad = common::temp_path("one_hz.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 1,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&bad, spec).unwrap();
    for i in 0..200 {
        w.write_sample(i as i16).unwrap();
    }
    w.finalize().unwrap();
    let good = quiet_noise(8_000, 16, 44_100, 86);
    let paths = vec![bad, write_flac(&good, "after_bad_rate.flac")];
    let played = Harness::<f32>::start_with(paths, same_layout, mixer_48k).finish();
    assert_eq!(played.failed.len(), 1);
    assert_eq!(played.failed[0].0, 0);
    assert_eq!(played.segments, [(1, 0)]);
    assert!(played.streams[0] == resampled(&good.expected_f64(), 44_100));
}

#[test]
fn a_broken_track_between_resampled_tracks_keeps_them_gapless() {
    let whole = quiet_noise(60_000, 16, 44_100, 87);
    let (a, c) = split(&whole, 25_001);
    let broken = common::temp_path("rs_broken.flac");
    std::fs::write(&broken, b"fLaC not really").unwrap();
    let paths = vec![
        write_flac(&a, "rs_gap_a.flac"),
        broken,
        write_flac(&c, "rs_gap_c.flac"),
    ];
    let played = Harness::<f32>::start_with(paths, same_layout, mixer_48k).finish();
    assert_eq!(played.failed.len(), 1);
    assert_eq!(played.segments, [(0, 0), (2, scale(25_001, 44_100, OUT))]);
    assert!(played.streams[0] == resampled(&whole.expected_f64(), 44_100));
}

#[test]
fn a_seek_in_a_mixer_rate_stream_lands_exactly() {
    let src = quiet_noise(200_000, 16, 96_000, 88);
    let paths = vec![write_flac(&src, "rs_any_seek.flac")];
    let mut h = Harness::<f32>::start_with(paths, same_layout, mixer_48k);
    h.run_until(|h| h.rendered.len() >= 10 * BLOCK * 2);
    h.send(DecoderCmd::Seek {
        of: 0,
        token: 6,
        frame: 150_000,
    });
    let h = h.finish();
    assert_eq!(h.segments.last().map(|s| s.0), Some(6));
    let fresh = resampled(&src.expected_f64()[2 * 150_000..], 96_000);
    assert_ends_with(&h.streams[0], &fresh[2 * AFTER_FADE..]);
}
