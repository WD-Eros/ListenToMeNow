use std::fmt::Debug;
use std::sync::atomic::Ordering;

use super::*;
use crate::output::protocol::{stream_channel, unpack_playhead, StreamWriter};
use crate::output::quantize::I24;

/// 1 kHz makes the 5 ms ramp exactly 5 frames.
const RATE: u32 = 1000;
const RAMP: usize = 5;

fn segment(at: u64, token: u16, bits: u8) -> Marker {
    Marker::Segment {
        at,
        token,
        source_bits: Some(bits),
        resampling: false,
    }
}

/// Mono 24-bit ramp signal: sample i = (i + offset) * 1000, all distinct.
fn ramp_signal(frames: usize, offset: i32) -> Vec<f64> {
    (0..frames as i32)
        .map(|i| f64::from((i + offset) * 1000) / 8_388_608.0)
        .collect()
}

fn as_ints(signal: &[f64]) -> Vec<i32> {
    signal.iter().map(|&x| (x * 8_388_608.0) as i32).collect()
}

fn setup(channels: usize) -> (StreamWriter, Renderer<I24>) {
    let (writer, reader) = stream_channel(RATE, channels);
    (writer, Renderer::new(reader, RATE))
}

fn render(r: &mut Renderer<I24>, frames: usize, channels: usize) -> Vec<i32> {
    let mut out = vec![I24(-1); frames * channels];
    r.render(&mut out);
    out.into_iter().map(|s| s.0).collect()
}

#[test]
fn unity_playback_is_bit_perfect() {
    let (mut w, mut r) = setup(2);
    let signal: Vec<f64> = (0..400)
        .map(|i| f64::from(i * 20_000 - 4_000_000) / 8_388_608.0)
        .collect();
    assert!(w.push_marker(segment(0, 1, 24)));
    assert_eq!(w.push_frames(&signal), 200);
    let out = render(&mut r, 200, 2);
    assert_eq!(out, as_ints(&signal));
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn segment_markers_switch_tokens_at_the_exact_frame() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 7, 24));
    w.push_frames(&ramp_signal(30, 0));
    w.push_marker(segment(30, 8, 24));
    w.push_frames(&ramp_signal(20, 100));
    let out = render(&mut r, 29, 1);
    assert_eq!(
        unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed)),
        (7, 29)
    );
    assert_eq!(out[28], 28_000);
    render(&mut r, 1, 1);
    assert_eq!(
        unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed)),
        (7, 30)
    );
    let out = render(&mut r, 5, 1);
    assert_eq!(
        out,
        vec![100_000, 101_000, 102_000, 103_000, 104_000],
        "gapless: no fade at the boundary"
    );
    assert_eq!(
        unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed)),
        (8, 5)
    );
}

#[test]
fn underrun_renders_silence_counts_once_and_fades_back_in() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    let out = render(&mut r, 20, 1);
    assert_eq!(&out[..10], &as_ints(&ramp_signal(10, 1))[..]);
    assert!(out[10..].iter().all(|&s| s == 0));
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 1);
    w.push_frames(&ramp_signal(20, 1000));
    let out = render(&mut r, 20, 1);
    let expected = as_ints(&ramp_signal(20, 1000));
    assert!(
        out[0].abs() < expected[0],
        "first frame after underrun must fade in"
    );
    assert_eq!(
        &out[RAMP..],
        &expected[RAMP..],
        "exact again after the ramp"
    );
}

#[test]
fn pause_fades_out_holds_position_and_resumes_on_the_same_frame() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    let signal = ramp_signal(100, 1);
    w.push_frames(&signal);
    render(&mut r, 10, 1);
    r.input.shared.set_transport(Transport::Paused);
    let out = render(&mut r, 20, 1);
    // RAMP frames are consumed: levels 4/5 .. 1/5, then 0.
    assert!(
        out[..RAMP - 1].iter().all(|&s| s != 0),
        "fade-out uses real audio"
    );
    assert!(out[RAMP..].iter().all(|&s| s == 0), "silence once faded");
    assert_eq!(
        r.input.shared.transport_ack.load(Ordering::Relaxed),
        Transport::Paused as u8
    );
    let paused_at = r.input.shared.read_pos.load(Ordering::Relaxed);
    assert_eq!(paused_at, 10 + RAMP as u64);
    render(&mut r, 50, 1);
    assert_eq!(
        r.input.shared.read_pos.load(Ordering::Relaxed),
        paused_at,
        "pause consumes nothing"
    );
    r.input.shared.set_transport(Transport::Playing);
    let out = render(&mut r, 20, 1);
    let expected = as_ints(&signal[paused_at as usize..paused_at as usize + 20]);
    assert!(out[0].abs() < expected[0]);
    assert_eq!(&out[RAMP..], &expected[RAMP..]);
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn flush_discards_old_audio_and_markers_then_plays_the_new_segment() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(200, 1));
    render(&mut r, 50, 1);
    // Seek: the decoder flushes, then writes the new segment.
    w.request_flush();
    let new_start = w.write_pos();
    w.push_marker(segment(new_start, 2, 24));
    let new_audio = ramp_signal(100, 5000);
    w.push_frames(&new_audio);
    let out = render(&mut r, 40, 1);
    let old = as_ints(&ramp_signal(200, 1));
    assert_eq!(
        out[0].signum(),
        old[50].signum(),
        "ramp-down uses old audio"
    );
    assert!(out[0].abs() < old[50] && out[0].abs() > 0);
    let new = as_ints(&new_audio);
    // After RAMP frames of fade-out, the new segment fades in, then is exact.
    assert_eq!(&out[2 * RAMP..], &new[RAMP..40 - RAMP]);
    let (token, frames) = unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed));
    assert_eq!((token, frames), (2, 40 - RAMP as u64));
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn flush_before_new_data_arrives_is_not_an_underrun() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(50, 1));
    render(&mut r, 10, 1);
    w.request_flush();
    let out = render(&mut r, 30, 1);
    assert!(out[RAMP..].iter().all(|&s| s == 0));
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn end_marker_stops_audio_and_reports_the_reason() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    w.push_marker(Marker::End {
        at: 10,
        reason: EndReason::EndOfQueue,
    });
    let out = render(&mut r, 30, 1);
    assert!(out[10..].iter().all(|&s| s == 0));
    assert_eq!(
        r.input.shared.stream_end.load(Ordering::Relaxed),
        EndReason::EndOfQueue as u8
    );
    assert_eq!(
        r.input.shared.xruns.load(Ordering::Relaxed),
        0,
        "the end is not an underrun"
    );
}

#[test]
fn reduced_gain_is_dithered_and_close_to_the_scaled_signal() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    let signal = ramp_signal(200, 1);
    w.push_frames(&signal);
    r.input.shared.set_gain(0.5);
    render(&mut r, 100, 1); // gain ramps during this callback
    let out = render(&mut r, 100, 1);
    let expected = as_ints(&signal[100..]);
    let exact = out
        .iter()
        .zip(&expected)
        .filter(|(o, e)| **o == **e / 2)
        .count();
    for (o, e) in out.iter().zip(&expected) {
        assert!((f64::from(*o) - f64::from(*e) * 0.5).abs() <= 1.5);
    }
    assert!(exact < 100, "dither must perturb some samples");
}

#[test]
fn partial_trailing_frame_is_silenced() {
    let (mut w, mut r) = setup(2);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    let mut out = vec![I24(-1); 5];
    r.render(&mut out);
    assert_eq!(out[4], I24(0));
}

// --- Regressions found by adversarial review -------------------------------

fn max_abs(out: &[i32]) -> i32 {
    out.iter().map(|s| s.abs()).max().unwrap_or(0)
}

#[test]
fn pause_right_after_an_underrun_stays_bounded_and_holds_position() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    render(&mut r, 20, 1); // underrun
    w.push_frames(&ramp_signal(500, 1000));
    r.input.shared.set_transport(Transport::Paused);
    let out = render(&mut r, 20, 1);
    assert!(
        max_abs(&out) <= 1_600_000,
        "output exceeds the signal: {}",
        max_abs(&out)
    );
    let held = r.input.shared.read_pos.load(Ordering::Relaxed);
    render(&mut r, 400, 1);
    assert_eq!(
        r.input.shared.read_pos.load(Ordering::Relaxed),
        held,
        "pause must not consume"
    );
    assert_eq!(
        r.input.shared.transport_ack.load(Ordering::Relaxed),
        Transport::Paused as u8
    );
}

#[test]
fn seek_right_after_an_underrun_stays_bounded() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    render(&mut r, 20, 1); // underrun
    w.push_frames(&ramp_signal(50, 1000));
    w.request_flush();
    let out = render(&mut r, 5, 1);
    assert!(
        max_abs(&out) <= 1_060_000,
        "output exceeds the signal: {}",
        max_abs(&out)
    );
}

#[test]
fn stale_end_marker_does_not_survive_a_seek() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(100, 1));
    w.push_marker(Marker::End {
        at: 100,
        reason: EndReason::EndOfQueue,
    });
    render(&mut r, 20, 1);
    w.request_flush(); // the user seeks back inside the last track
    w.push_marker(segment(w.write_pos(), 2, 24));
    w.push_frames(&ramp_signal(100, 3000));
    let out = render(&mut r, 50, 1);
    assert_eq!(
        r.input.shared.stream_end.load(Ordering::Relaxed),
        0,
        "stale End applied"
    );
    assert!(
        out[40..].iter().all(|&s| s != 0),
        "new audio must keep playing"
    );
    assert_eq!(
        unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed)).0,
        2
    );
}

#[test]
fn end_marker_right_after_a_flush_is_kept() {
    // Seeking past the end of the last track: flush, Segment, End at once.
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(100, 1));
    render(&mut r, 20, 1);
    w.request_flush();
    let at = w.write_pos();
    w.push_marker(segment(at, 2, 24));
    w.push_marker(Marker::End {
        at,
        reason: EndReason::EndOfQueue,
    });
    render(&mut r, 30, 1);
    assert_eq!(
        r.input.shared.stream_end.load(Ordering::Relaxed),
        EndReason::EndOfQueue as u8
    );
}

#[test]
fn flush_with_less_than_a_ramp_left_still_fades_the_new_audio_in() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(22, 1));
    render(&mut r, 20, 1); // 2 old frames left
    w.request_flush();
    w.push_marker(segment(w.write_pos(), 2, 24));
    let new = as_ints(&ramp_signal(50, 5000));
    w.push_frames(&ramp_signal(50, 5000));
    let out = render(&mut r, 2 + 2 * RAMP, 1);
    assert!(
        out[..2].iter().all(|&s| s < 30_000),
        "only the 2 old frames fade out"
    );
    assert!(
        out[2].abs() < new[0],
        "first new frame must be attenuated: {}",
        out[2]
    );
    assert_eq!(out[2 + RAMP], new[RAMP], "exact once faded in");
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn flush_with_less_than_a_ramp_left_and_no_new_data_is_not_an_underrun() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(22, 1));
    render(&mut r, 20, 1);
    w.request_flush();
    render(&mut r, 10, 1);
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn playhead_is_frozen_between_a_flush_and_the_new_segment() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(200, 1));
    render(&mut r, 50, 1);
    w.request_flush(); // the decoder is still seeking: no Segment yet
    render(&mut r, 10, 1);
    let (token, frames) = unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed));
    assert_eq!(token, 1);
    assert!(frames <= 50 + RAMP as u64, "playhead jumped to {frames}");
}

#[test]
fn non_finite_gain_is_ignored() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    let signal = ramp_signal(200, 1);
    w.push_frames(&signal);
    for bad in [f64::NAN, f64::INFINITY] {
        r.input.shared.set_gain(bad);
        render(&mut r, 10, 1);
    }
    r.input.shared.set_gain(1.0);
    render(&mut r, 10, 1);
    let out = render(&mut r, 10, 1);
    assert_eq!(out, as_ints(&signal[30..40]));
}

#[test]
fn a_callback_before_the_first_data_is_not_an_underrun() {
    let (mut w, mut r) = setup(1);
    render(&mut r, 10, 1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(20, 1));
    render(&mut r, 10, 1);
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

// --- Coverage additions from test-authenticity audit ------------------------
// ---------------- proposed additions ----------------

fn lcg_ints(n: usize, bits: u32) -> Vec<i64> {
    let half = 1i64 << (bits - 1);
    let mut x: u64 = 0x1234_5678_9abc_def1;
    let mut v = vec![-half, half - 1, 1, -1, 0];
    while v.len() < n {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        v.push(((x >> 20) as i64).rem_euclid(2 * half) - half);
    }
    v
}

fn run<T: OutputSample + Default + Debug>(
    rate: u32,
    ch: usize,
    seg: Marker,
    audio: &[f64],
    frames: usize,
) -> (Vec<T>, Renderer<T>, StreamWriter) {
    let (mut w, rd) = stream_channel(rate, ch);
    let mut r = Renderer::<T>::new(rd, rate);
    assert!(w.push_marker(seg));
    w.push_frames(audio);
    let mut out = vec![T::default(); frames * ch];
    r.render(&mut out);
    (out, r, w)
}

fn exact_case<T, F>(src_bits: u8, expect: F)
where
    T: OutputSample + Default + Debug + PartialEq,
    F: Fn(i64) -> T,
{
    let ints = lcg_ints(512, u32::from(src_bits));
    let half = (1i64 << (src_bits - 1)) as f64;
    let audio: Vec<f64> = ints.iter().map(|&s| s as f64 / half).collect();
    let (out, r, _w) = run::<T>(RATE, 2, segment(0, 1, src_bits), &audio, 256);
    let want: Vec<T> = ints.iter().map(|&s| expect(s)).collect();
    assert_eq!(out, want);
    assert_eq!(r.input.shared.clipped.load(Ordering::Relaxed), 0);
}

#[test]
fn unity_is_bit_exact_for_every_output_type_and_source_depth() {
    exact_case::<i16, _>(16, |s| s as i16);
    exact_case::<I24, _>(16, |s| I24((s << 8) as i32));
    exact_case::<I24, _>(24, |s| I24(s as i32));
    exact_case::<i32, _>(16, |s| (s << 16) as i32);
    exact_case::<i32, _>(24, |s| (s << 8) as i32);
    exact_case::<i32, _>(32, |s| s as i32);
    exact_case::<f32, _>(16, |s| (s as f64 / 32768.0) as f32);
    exact_case::<f32, _>(24, |s| (s as f64 / 8388608.0) as f32);
}

#[test]
fn dither_engages_when_the_d3_rule_says_so() {
    // Unity, so only the segment flags can switch dither on.
    let mk = |bits: Option<u8>, resampling| Marker::Segment {
        at: 0,
        token: 1,
        source_bits: bits,
        resampling,
    };
    let ints = lcg_ints(512, 16);
    let audio: Vec<f64> = ints.iter().map(|&s| s as f64 / 32768.0).collect();
    let exact: Vec<I24> = ints
        .iter()
        .take(512)
        .map(|&s| I24((s << 8) as i32))
        .collect();
    let go = |m| run::<I24>(RATE, 2, m, &audio, 256).0;
    assert_eq!(go(mk(Some(16), false)), exact, "control: exact");
    assert_ne!(go(mk(None, false)), exact, "lossy source must be dithered");
    assert_ne!(go(mk(Some(16), true)), exact, "resampling must be dithered");
    // N > Q
    let audio24: Vec<f64> = lcg_ints(512, 24)
        .iter()
        .map(|&s| s as f64 / 8388608.0)
        .collect();
    let (o, _, _) = run::<i16>(RATE, 2, mk(Some(24), false), &audio24, 256);
    let rounded: Vec<i16> = lcg_ints(512, 24)
        .iter()
        .take(512)
        .map(|&s| (s as f64 / 256.0).round() as i16)
        .collect();
    assert_ne!(
        o, rounded,
        "24-bit -> i16 must be dithered, not plainly rounded"
    );
    // f32 never dithered, even lossy
    let (f, _, _) = run::<f32>(RATE, 2, mk(None, true), &audio, 256);
    assert!(f.iter().zip(&audio).all(|(o, a)| *o == *a as f32));
    // Channels use independent generators (identical input, lossy => dithered).
    let same = vec![0.123_456_7; 2 * 256];
    let (st, _, _) = run::<I24>(RATE, 2, mk(None, false), &same, 256);
    assert!(
        st.chunks(2).any(|f| f[0] != f[1]),
        "L/R dither must be decorrelated"
    );
}

#[test]
fn dither_runs_during_a_ramp_even_at_unity() {
    // 48 kHz -> 240-frame ramp. DC = 240*k so every ramp level lands on an exact integer.
    let dc = 240.0 * 1000.0 / 8_388_608.0;
    let (mut w, rd) = stream_channel(48_000, 1);
    let mut r = Renderer::<I24>::new(rd, 48_000);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&vec![dc; 2000]);
    let mut out = vec![I24(0); 240];
    r.render(&mut out); // steady
    assert!(out.iter().all(|s| s.0 == 240_000));
    r.input.shared.set_transport(Transport::Paused);
    r.render(&mut out); // 240-frame fade-out
    let off = out
        .iter()
        .enumerate()
        .filter(|(i, s)| s.0 != 1000 * (239 - *i as i32))
        .count();
    assert!(
        off > 20,
        "fade must be dithered: {off} samples off the ideal ramp"
    );
}

#[test]
fn clip_counter_counts_samples_beyond_full_scale_only() {
    let audio = [
        2.0,
        -2.0,
        0.5,
        0.5,
        1.0,
        -1.0,
        8_388_607.0 / 8_388_608.0,
        -1.0,
    ];
    let (_, r, mut w) = run::<I24>(RATE, 2, segment(0, 1, 24), &audio, 4);
    // 2.0, -2.0 clip; +1.0 clips (max is 1-2^-23); -1.0 is representable
    assert_eq!(r.input.shared.clipped.load(Ordering::Relaxed), 3);
    let (_, r2, _) = run::<f32>(RATE, 2, segment(0, 1, 24), &audio, 4);
    // f32 counts |y| > 1 only: just 2.0 and -2.0.
    assert_eq!(r2.input.shared.clipped.load(Ordering::Relaxed), 2);
    // accumulates across callbacks
    w.push_frames(&[3.0, 3.0]);
    let mut rr = r;
    let mut out = vec![I24(0); 2];
    rr.render(&mut out);
    assert_eq!(rr.input.shared.clipped.load(Ordering::Relaxed), 5);
    // full-scale at unity with no clipping stays at zero
    let (_, r3, _) = run::<I24>(
        RATE,
        1,
        segment(0, 1, 24),
        &[-1.0, 8_388_607.0 / 8_388_608.0],
        2,
    );
    assert_eq!(r3.input.shared.clipped.load(Ordering::Relaxed), 0);
}

#[test]
fn pause_ack_waits_for_the_fade_and_is_not_spurious() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(100, 1));
    let ack = |r: &Renderer<I24>| r.input.shared.transport_ack.load(Ordering::Relaxed);
    render(&mut r, 10, 1);
    r.input.shared.set_transport(Transport::Paused);
    render(&mut r, RAMP - 2, 1);
    assert_eq!(
        ack(&r),
        Transport::Playing as u8,
        "mid-fade is not yet paused"
    );
    render(&mut r, 4, 1);
    assert_eq!(ack(&r), Transport::Paused as u8);
    r.input.shared.set_transport(Transport::Playing);
    render(&mut r, 1, 1);
    assert_eq!(ack(&r), Transport::Playing as u8);
}

#[test]
fn flush_while_playing_never_acks_paused() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(50, 1));
    render(&mut r, 10, 1);
    w.request_flush(); // fade-out ends with ramp_pos == 0, no new data, transport Playing
    render(&mut r, 30, 1);
    assert_eq!(
        r.input.shared.transport_ack.load(Ordering::Relaxed),
        Transport::Playing as u8
    );
}

#[test]
fn stale_markers_below_flush_to_are_dropped() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    // Old-queue markers pending in the ring when the seek happens.
    w.push_marker(segment(120, 9, 24));
    w.push_marker(Marker::End {
        at: 120,
        reason: EndReason::EndOfQueue,
    });
    w.push_frames(&ramp_signal(150, 1));
    render(&mut r, 10, 1);
    w.request_flush();
    w.push_marker(segment(w.write_pos(), 2, 24));
    w.push_frames(&ramp_signal(60, 5000));
    render(&mut r, 40, 1);
    assert_eq!(
        r.input.shared.stream_end.load(Ordering::Relaxed),
        0,
        "stale End must not end the stream"
    );
    assert_eq!(
        unpack_playhead(r.input.shared.playhead.load(Ordering::Relaxed)).0,
        2,
        "stale Segment must not win"
    );
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn gain_ramps_over_one_callback_and_returns_to_exact_unity() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&vec![0.5; 400]); // 4_194_304
    r.input.shared.set_gain(0.2);
    let out = render(&mut r, 100, 1);
    assert!(
        out[0] > 3_500_000 && out[0] < 4_194_304,
        "starts near the old gain, not the target: {}",
        out[0]
    );
    assert!(
        out.windows(2).all(|p| p[1] <= p[0] + 2),
        "monotonic decrease"
    );
    assert!((out[99] - 838_861).abs() <= 2, "lands on the target gain");
    let out = render(&mut r, 100, 1);
    assert!(out.iter().all(|&s| (s - 838_861).abs() <= 2));
}

#[test]
fn after_any_gain_ramp_unity_is_exactly_one_again() {
    for start in [0.1, 0.3, 0.7, 0.9, 1.0 / 3.0] {
        for frames in [3usize, 7, 100, 333, 441] {
            let (mut w, mut r) = setup(1);
            w.push_marker(segment(0, 1, 24));
            w.push_frames(&vec![0.5; 4 * frames + 8]);
            r.input.shared.set_gain(start);
            render(&mut r, frames, 1);
            r.input.shared.set_gain(1.0);
            render(&mut r, frames, 1);
            let out = render(&mut r, frames, 1);
            assert!(
                out.iter().all(|&s| s == 4_194_304),
                "start={start} frames={frames}"
            );
        }
    }
}

// --- cpal backend review (2026-12-06) ------------------------------------

#[test]
fn callbacks_before_the_first_data_neither_fade_nor_count_an_underrun() {
    // A device stream starts before the decoder has filled the ring: the
    // first audio must still come out bit-exact, without a fade-in.
    let (mut w, mut r) = setup(1);
    assert_eq!(render(&mut r, 16, 1), vec![0; 16]);
    w.push_marker(segment(0, 1, 24));
    let signal = ramp_signal(20, 1);
    w.push_frames(&signal);
    assert_eq!(render(&mut r, 20, 1), as_ints(&signal));
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 0);
}

#[test]
fn audio_returning_after_a_real_underrun_still_fades_in() {
    let (mut w, mut r) = setup(1);
    w.push_marker(segment(0, 1, 24));
    w.push_frames(&ramp_signal(10, 1));
    render(&mut r, 10, 1);
    render(&mut r, 4, 1); // underrun
    let signal = ramp_signal(10, 11);
    w.push_frames(&signal);
    let out = render(&mut r, 10, 1);
    assert_ne!(
        out[0],
        as_ints(&signal)[0],
        "first frame back must be faded"
    );
    assert_eq!(out[5..], as_ints(&signal)[5..], "full level after 5 frames");
    assert_eq!(r.input.shared.xruns.load(Ordering::Relaxed), 1);
}
