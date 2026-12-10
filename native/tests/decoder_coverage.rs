//! Proposed additional tests (audit). Each one is written to kill a
//! specific surviving mutant; the mutant is named in the doc comment.
//! Drives the decoder thread by hand (`Rig`) so the test, not a race,
//! decides when each answer and each render happens.

mod common;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use common::harness::{Harness, BLOCK};
use common::{noise, temp_path, write_flac, Signal};
use rust_lib_listen_to_me_now::decode::convert::ChannelMap;
use rust_lib_listen_to_me_now::decode::{
    DecoderCmd, DecoderEvent, DecoderHandle, SourceFormat, SourceRates,
};
use rust_lib_listen_to_me_now::error::EngineErrorKind;
use rust_lib_listen_to_me_now::output::null_backend::ManualOutput;
use rust_lib_listen_to_me_now::output::protocol::{stream_channel, EndReason, StreamWriter};
use rust_lib_listen_to_me_now::output::{
    negotiate, ConfigRange, DeviceCaps, DeviceClass, RatePolicy, SampleFormat,
};

const WAIT: Duration = Duration::from_secs(5);

/// A hand-driven decoder thread + one i16 stream. Nothing is rendered and
/// no request is answered unless the test says so.
struct Rig {
    dec: DecoderHandle,
    ev: Receiver<DecoderEvent>,
    out: ManualOutput<i16>,
    /// The stream for the first track, attached when it asks for one.
    first_stream: Option<StreamWriter>,
    /// Rate of the stream being rendered (the source rate it accepts).
    out_rate: u32,
    pub log: Vec<DecoderEvent>,
    pub rendered: Vec<i16>,
}

impl Rig {
    fn new(rate: u32, channels: usize) -> Self {
        let (tx, ev) = mpsc::channel();
        let dec = DecoderHandle::spawn(tx).expect("spawn");
        let (writer, reader) = stream_channel(rate, channels);
        let out = ManualOutput::new(reader, rate);
        Self {
            dec,
            ev,
            out,
            first_stream: Some(writer),
            out_rate: rate,
            log: Vec::new(),
            rendered: Vec::new(),
        }
    }

    /// Sends `Play`; the first one also answers its `NeedStream`.
    fn play(&mut self, cmd: DecoderCmd) {
        let DecoderCmd::Play { token, .. } = cmd else {
            panic!("not a Play")
        };
        self.send(cmd);
        if let Some(writer) = self.first_stream.take() {
            self.expect(
                "first NeedStream",
                |e| matches!(e, DecoderEvent::NeedStream { token: t, .. } if *t == token),
            );
            let accepts = SourceRates::Only(self.out_rate);
            self.send(DecoderCmd::Attach {
                token,
                writer,
                accepts,
            });
        }
    }

    /// Hands the decoder a new stream (answer to `NeedStream`) and renders it from now on.
    fn attach_new_stream(&mut self, token: u16, rate: u32, channels: usize) {
        let (writer, reader) = stream_channel(rate, channels);
        self.out = ManualOutput::new(reader, rate);
        self.rendered.clear();
        self.out_rate = rate;
        let accepts = SourceRates::Only(rate);
        self.send(DecoderCmd::Attach {
            token,
            writer,
            accepts,
        });
    }

    fn send(&self, cmd: DecoderCmd) {
        self.dec.send(cmd).unwrap();
    }

    /// Next event matching `want` (earlier ones are kept in `log`).
    fn expect(&mut self, what: &str, want: impl Fn(&DecoderEvent) -> bool) -> usize {
        if let Some(i) = self.log.iter().position(&want) {
            return i;
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.ev.recv_timeout(left) {
                Ok(e) => {
                    let hit = want(&e);
                    self.log.push(e);
                    if hit {
                        return self.log.len() - 1;
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!("no event: {what}; got {:?}", self.log),
                Err(RecvTimeoutError::Disconnected) => panic!("decoder gone: {what}"),
            }
        }
    }

    fn wait_buffered(&self, frames: usize) {
        let deadline = Instant::now() + WAIT;
        while self.out.buffered_frames() < frames {
            assert!(
                Instant::now() < deadline,
                "ring never reached {frames} frames"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// (stale, playable) buffered frames: stale ones sit below a pending
    /// flush point and will be dropped.
    fn buffered_split(&self) -> (usize, usize) {
        let shared = self.out.shared();
        let read = shared.read_pos.load(Ordering::Acquire);
        let flush = shared.flush_to.load(Ordering::Acquire);
        let stale = flush.saturating_sub(read) as usize;
        (stale, self.out.buffered_frames().saturating_sub(stale))
    }

    /// Renders like a device that is never late. During a flush it renders
    /// one frame at a time once new audio follows the stale frames, so the
    /// renderer is not starved into silence while the decoder refills (that
    /// would shift the output). A ring full of stale audio leaves no room
    /// for the decoder: after a short wait it renders anyway, which frees a
    /// slot while the fade-out consumes the old track.
    fn pull_when_ready(&mut self, stale_wait: &mut u32) {
        let (stale, playable) = self.buffered_split();
        if stale > 0 {
            if playable > 0 || *stale_wait >= 50 {
                self.pull(1);
                *stale_wait = 0;
            } else {
                *stale_wait += 1;
                std::thread::sleep(Duration::from_millis(1));
            }
        } else if playable >= BLOCK {
            self.pull(BLOCK);
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn pull(&mut self, frames: usize) {
        let block = self.out.pull(frames);
        self.rendered.extend(block);
    }

    /// Renders until the End marker is reached; the output stops exactly
    /// there. Fails (panics) if the stream never ends.
    fn play_to_end(&mut self, answer_nonext: bool) -> u32 {
        let shared = std::sync::Arc::clone(self.out.shared());
        let deadline = Instant::now() + WAIT;
        let end = |e: &DecoderEvent| {
            matches!(
                e,
                DecoderEvent::Ended {
                    reason: EndReason::EndOfQueue,
                    ..
                }
            )
        };
        let mut ended = self.log.iter().any(end);
        // NoNext answers the latest NeedNext; an answer to an older one
        // is stale and ignored by the decoder.
        let last_need_next = self.log.iter().rev().find_map(|e| match e {
            DecoderEvent::NeedNext { after } => Some(*after),
            _ => None,
        });
        if let (true, Some(after)) = (answer_nonext, last_need_next) {
            self.send(DecoderCmd::NoNext { after });
        }
        let mut stale_wait = 0;
        while !ended {
            assert!(Instant::now() < deadline, "never ended: {:?}", self.log);
            while let Ok(e) = self.ev.try_recv() {
                if let (true, DecoderEvent::NeedNext { after }) = (answer_nonext, &e) {
                    self.send(DecoderCmd::NoNext { after: *after });
                }
                ended |= end(&e);
                self.log.push(e);
            }
            self.pull_when_ready(&mut stale_wait);
        }
        while self.out.buffered_frames() >= BLOCK {
            self.pull(BLOCK);
        }
        for _ in 0..BLOCK * 4 {
            let frame = self.out.pull(1);
            if shared.stream_end.load(Ordering::Acquire) != 0 {
                return shared.xruns.load(Ordering::Acquire);
            }
            self.rendered.extend(frame);
        }
        panic!("End marker not reached after the buffered frames");
    }
}

fn as_i16(s: &Signal) -> Vec<i16> {
    s.samples.iter().map(|&x| x as i16).collect()
}

fn path_of(s: &Signal, name: &str) -> PathBuf {
    write_flac(s, name)
}

fn is_segment(token: u16) -> impl Fn(&DecoderEvent) -> bool {
    move |e| matches!(e, DecoderEvent::SegmentQueued { token: t, .. } if *t == token)
}

// ---------------------------------------------------------------------
// 1. Seek / Play must DISCARD what is already buffered.
//    Kills: seek without discard_buffered / request_flush; play without
//    discard_buffered. The existing tests only look at the END of the
//    output (`assert_ends_with`), which is identical when the old audio
//    is simply played out before the jump.
// ---------------------------------------------------------------------

/// Frames of old audio that were rendered before the new audio started,
/// given that the new audio is the last `new_frames` frames of the output.
fn old_frames(rig: &Rig, new_frames: usize) -> usize {
    rig.rendered.len() / 2 - new_frames
}

#[test]
fn a_seek_drops_the_buffered_audio_instead_of_playing_it_out() {
    let src = noise(200_000, 2, 16, 44_100, 61);
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 0,
        path: path_of(&src, "pk_seek.flac"),
        start_frame: 0,
    });
    rig.wait_buffered(80_000); // ring (88 200 frames) is nearly full of old audio
    for _ in 0..10 {
        rig.pull(BLOCK);
    }
    rig.send(DecoderCmd::Seek {
        of: 0,
        token: 7,
        frame: 150_000,
    });
    // Nothing is rendered until the decoder has acted on the seek.
    let i = rig.expect("seek segment", is_segment(7));
    let at = match &rig.log[i] {
        DecoderEvent::SegmentQueued { at, .. } => *at as usize,
        _ => unreachable!(),
    };
    rig.play_to_end(true);
    let old = old_frames(&rig, 200_000 - 150_000);
    // 10 blocks were rendered before the seek, plus at most the 5 ms ramp-down.
    assert!(
        old <= 10 * BLOCK + 1_000,
        "old audio kept playing: {old} frames before the seek target"
    );
    assert!(
        at > old + 50_000,
        "the flush discarded ~{} buffered frames",
        at - old
    );
    assert_eq!(
        &rig.rendered[rig.rendered.len() - 2 * 49_000..],
        &as_i16(&src)[2 * 151_000..]
    );
}

#[test]
fn play_during_playback_drops_the_buffered_audio_of_the_old_track() {
    let a = noise(200_000, 2, 16, 44_100, 62);
    let b = noise(30_000, 2, 16, 44_100, 63);
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 0,
        path: path_of(&a, "pk_play_a.flac"),
        start_frame: 0,
    });
    rig.wait_buffered(80_000);
    for _ in 0..10 {
        rig.pull(BLOCK);
    }
    rig.play(DecoderCmd::Play {
        token: 5,
        path: path_of(&b, "pk_play_b.flac"),
        start_frame: 1_234,
    });
    rig.expect("play segment", is_segment(5));
    rig.play_to_end(true);
    let old = old_frames(&rig, 30_000 - 1_234);
    assert!(
        old <= 10 * BLOCK + 1_000,
        "old track kept playing: {old} frames"
    );
    // The new track starts at frame 1 234 (not 0): same length and content
    // from the end of the 5 ms fade-in on. Kills: start_frame ignored by `play`.
    let tail = &rig.rendered[2 * (old + 300)..];
    assert!(
        tail == &as_i16(&b)[2 * (1_234 + 300)..],
        "new track not played from frame 1234"
    );
}

// ---------------------------------------------------------------------
// 2. SegmentQueued must carry the track-relative start frame (control
//    maps playhead -> queue offset with it; the harness drops it).
//    Kills: start_frame: 0 in queue_segment; seek not updating start_frame.
// ---------------------------------------------------------------------
#[test]
fn segment_events_report_where_in_the_track_each_segment_starts() {
    let src = noise(60_000, 2, 16, 44_100, 64);
    let path = path_of(&src, "pk_start.flac");
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 5,
        path,
        start_frame: 1_234,
    });
    let i = rig.expect("play segment", is_segment(5));
    assert!(matches!(
        &rig.log[i],
        DecoderEvent::SegmentQueued {
            start_frame: 1_234,
            at: 0,
            ..
        }
    ));
    rig.send(DecoderCmd::Seek {
        of: 5,
        token: 6,
        frame: 40_000,
    });
    let i = rig.expect("seek segment", is_segment(6));
    assert!(matches!(
        &rig.log[i],
        DecoderEvent::SegmentQueued {
            start_frame: 40_000,
            ..
        }
    ));
}

// ---------------------------------------------------------------------
// 3. D5 pre-open: the next file is probed as soon as the current one
//    starts, so a broken next track is reported while the first is still
//    playing, with nothing rendered at all.
//    Kills: NeedNext sent only when the current track finishes.
// ---------------------------------------------------------------------
#[test]
fn a_broken_next_track_is_reported_before_the_current_one_ends() {
    let a = noise(300_000, 2, 16, 44_100, 65); // longer than the 2 s ring
    let broken = temp_path("pk_broken.flac");
    std::fs::write(&broken, b"fLaC but not really a flac file").unwrap();
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 0,
        path: path_of(&a, "pk_preopen.flac"),
        start_frame: 0,
    });
    rig.expect("NeedNext", |e| {
        matches!(e, DecoderEvent::NeedNext { after: 0 })
    });
    rig.send(DecoderCmd::SetNext {
        after: 0,
        token: 1,
        path: broken,
    });
    // No frame has been rendered: track 0 cannot have finished decoding.
    let i = rig.expect("failure of track 1", |e| {
        matches!(e, DecoderEvent::TrackFailed { token: 1, .. })
    });
    assert!(rig.out.buffered_frames() < 300_000);
    assert!(i < rig.log.len());
}

// ---------------------------------------------------------------------
// 4. Slow controller: the answer to NeedNext arrives AFTER the current
//    track was fully decoded (decoder parked in `Next::Requested`).
//    Both answers must continue gaplessly / end the queue at once.
//    Kills: set_next / set_no_next ignoring the "already finished" case.
//    Passes on correct code whichever side of the race the decoder is.
// ---------------------------------------------------------------------
#[test]
fn a_late_answer_to_need_next_still_continues_gaplessly_and_ends_the_queue() {
    let a = noise(5_000, 2, 16, 44_100, 66);
    let b = noise(4_000, 2, 16, 44_100, 67);
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 0,
        path: path_of(&a, "pk_late_a.flac"),
        start_frame: 0,
    });
    rig.expect("NeedNext 0", |e| {
        matches!(e, DecoderEvent::NeedNext { after: 0 })
    });
    rig.wait_buffered(5_000);
    std::thread::sleep(Duration::from_millis(150)); // decoder reaches EOF of A and parks
    rig.send(DecoderCmd::SetNext {
        after: 0,
        token: 1,
        path: path_of(&b, "pk_late_b.flac"),
    });
    let i = rig.expect("segment 1", is_segment(1));
    assert!(matches!(
        &rig.log[i],
        DecoderEvent::SegmentQueued {
            at: 5_000,
            start_frame: 0,
            ..
        }
    ));
    rig.expect("NeedNext 1", |e| {
        matches!(e, DecoderEvent::NeedNext { after: 1 })
    });
    rig.wait_buffered(9_000);
    std::thread::sleep(Duration::from_millis(150)); // B is finished too
    rig.send(DecoderCmd::NoNext { after: 1 });
    let i = rig.expect("Ended", |e| matches!(e, DecoderEvent::Ended { .. }));
    assert!(matches!(
        &rig.log[i],
        DecoderEvent::Ended {
            at: 9_000,
            reason: EndReason::EndOfQueue
        }
    ));
    let xruns = rig.play_to_end(false);
    let mut want = as_i16(&a);
    want.extend(as_i16(&b));
    assert_eq!(rig.rendered, want);
    assert_eq!(xruns, 0);
}

// ---------------------------------------------------------------------
// 5. Dither must follow D3.3: lossy source or N > Q on an integer output.
//    The harness tests only ever check output that must be bit-exact, so
//    a wrong `source_bits` in the Segment marker is invisible.
//    Kills: source_bits: Some(8) / lossy reported as 16-bit.
// ---------------------------------------------------------------------
fn differing(a: &[i16], reference: impl Iterator<Item = f64>) -> (usize, f64) {
    let mut n = 0;
    let mut worst = 0f64;
    for (&got, want) in a.iter().zip(reference) {
        let d = (f64::from(got) - want).abs();
        worst = worst.max(d);
        if d > 0.5 + 1e-9 {
            n += 1; // plain rounding is never more than half a LSB away
        }
    }
    (n, worst)
}

#[test]
fn a_24_bit_source_on_a_16_bit_output_is_dithered() {
    let src = noise(50_000, 2, 24, 44_100, 68);
    let played = Harness::<i16>::start(vec![write_flac(&src, "pk_24to16.flac")], |c| c).finish();
    let out = &played.streams[0];
    assert_eq!(out.len(), src.samples.len());
    // Plain rounding of s / 256 would be within 0.5; TPDF dither adds up to +-1 LSB.
    let (far, worst) = differing(out, src.samples.iter().map(|&s| f64::from(s) / 256.0));
    assert!(far > out.len() / 10, "no dither: only {far} samples moved");
    assert!(worst <= 2.0, "dither error out of bounds: {worst}");
}

#[test]
fn a_lossy_source_on_a_16_bit_output_is_dithered() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let paths = || vec![dir.join("gapless_a.mp3"), dir.join("gapless_b.mp3")];
    let float = Harness::<f32>::start(paths(), |c| c).finish();
    let int = Harness::<i16>::start(paths(), |c| c).finish();
    let (f, i) = (&float.streams[0], &int.streams[0]);
    assert_eq!(f.len(), i.len());
    let (far, worst) = differing(i, f.iter().map(|&x| f64::from(x) * 32768.0));
    assert!(
        far > i.len() / 10,
        "no dither on a lossy source: {far} samples moved"
    );
    assert!(worst <= 2.0, "dither error out of bounds: {worst}");
}

// ---------------------------------------------------------------------
// 6. Channel-count change forces a new stream (the other D4 reconfigure
//    trigger; only the rate change is tested today).
// ---------------------------------------------------------------------
#[test]
fn a_channel_count_change_that_does_not_fit_opens_a_new_stream() {
    let mono = common::sine(9_000, 1, 16, 44_100, 440.0);
    let stereo = noise(7_000, 2, 16, 44_100, 69);
    let paths = vec![
        write_flac(&mono, "pk_ch_a.flac"),
        write_flac(&stereo, "pk_ch_b.flac"),
    ];
    let played = Harness::<i16>::start(paths, |c| c).finish();
    assert_eq!(played.streams, [as_i16(&mono), as_i16(&stereo)]);
    assert_eq!(played.segments, [(0, 0), (1, 0)]);
    assert_eq!(played.xruns, 0);
}

// ---------------------------------------------------------------------
// 7. convert / negotiate gaps (pure functions, public API).
// ---------------------------------------------------------------------
#[test]
fn mono_is_only_widened_to_exactly_two_channels() {
    // Kills: `(1, _) => MonoToStereo` (a mono file on a 6-channel stream
    // would be written as 2-channel frames into a 6-channel ring).
    assert_eq!(ChannelMap::between(1, 6), None);
    assert_eq!(ChannelMap::between(1, 3), None);
    assert_eq!(ChannelMap::between(1, 1), Some(ChannelMap::Identity));
    assert_eq!(ChannelMap::between(3, 2), None);
    assert!(!ChannelMap::MonoToStereo.is_identity());
}

fn cfg(channels: u16, min: u32, max: u32, format: SampleFormat) -> ConfigRange {
    ConfigRange {
        channels,
        min_rate: min,
        max_rate: max,
        format,
    }
}

fn src(rate: u32, channels: u16, bits: Option<u32>) -> SourceFormat {
    SourceFormat {
        codec: "x".into(),
        sample_rate: rate,
        channels,
        bits_per_sample: bits,
        total_frames: None,
    }
}

#[test]
fn rate_fallback_only_looks_at_configs_with_the_chosen_channel_count() {
    // Kills: pick_rate not filtering by channel count. Stereo tops out at
    // 48 kHz, 6-channel goes to 192 kHz: a 96 kHz stereo source gets 48 kHz.
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: vec![
            cfg(2, 44_100, 48_000, SampleFormat::I32),
            cfg(6, 44_100, 192_000, SampleFormat::I32),
        ],
    };
    let plan = negotiate(&caps, &src(96_000, 2, Some(24))).expect("a plan");
    assert_eq!(
        (plan.sample_rate, plan.channels, plan.resample),
        (48_000, 2, true)
    );
    // ... and the next-rate-up search too: 6-channel min is 8 kHz, stereo 44.1 kHz.
    let caps = DeviceCaps {
        configs: vec![
            cfg(6, 8_000, 8_000, SampleFormat::I32),
            cfg(2, 48_000, 48_000, SampleFormat::I32),
        ],
        ..caps
    };
    let plan = negotiate(&caps, &src(22_050, 2, Some(16))).expect("a plan");
    assert_eq!(plan.sample_rate, 48_000);
}

#[test]
fn an_unplayable_layout_is_refused_whatever_the_device_offers() {
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: vec![cfg(6, 44_100, 48_000, SampleFormat::I32)],
    };
    // mono on a device that only has 6 channels must not become "stereo".
    let err = negotiate(&caps, &src(44_100, 1, Some(16))).unwrap_err();
    assert_eq!(err.kind, EngineErrorKind::UnsupportedChannelLayout);
}

// ---------------------------------------------------------------------
// 8. Reconfigure handshake, driven by hand.
//    Kills: NeedStream carrying the wrong token (the harness ignores it);
//    Seek on a track that waits for its stream not updating start_frame /
//    token (the harness never seeks in that window).
// ---------------------------------------------------------------------
#[test]
fn need_stream_names_the_waiting_track_and_a_seek_while_waiting_is_honoured() {
    let a = noise(3_000, 2, 16, 44_100, 70);
    let b = noise(20_000, 2, 16, 48_000, 71);
    let mut rig = Rig::new(44_100, 2);
    rig.play(DecoderCmd::Play {
        token: 0,
        path: path_of(&a, "pk_wait_a.flac"),
        start_frame: 0,
    });
    rig.expect("NeedNext 0", |e| {
        matches!(e, DecoderEvent::NeedNext { after: 0 })
    });
    rig.send(DecoderCmd::SetNext {
        after: 0,
        token: 1,
        path: path_of(&b, "pk_wait_b.flac"),
    });
    let i = rig.expect("NeedStream", |e| {
        matches!(e, DecoderEvent::NeedStream { token: 1, .. })
    });
    match &rig.log[i] {
        DecoderEvent::NeedStream { token, format } => {
            assert_eq!(
                (*token, format.sample_rate, format.channels),
                (1, 48_000, 2)
            );
        }
        _ => unreachable!(),
    }
    // The old stream ends with A (Reconfigure) ...
    rig.expect("Ended", |e| {
        matches!(
            e,
            DecoderEvent::Ended {
                reason: EndReason::Reconfigure,
                ..
            }
        )
    });
    // ... and the user seeks B before its stream exists.
    rig.send(DecoderCmd::Seek {
        of: 1,
        token: 2,
        frame: 12_000,
    });
    // Asked again under the new token; the stream goes to that request.
    rig.expect("NeedStream 2", |e| {
        matches!(e, DecoderEvent::NeedStream { token: 2, .. })
    });
    rig.attach_new_stream(2, 48_000, 2);
    let i = rig.expect("segment 2", is_segment(2));
    assert!(matches!(
        &rig.log[i],
        DecoderEvent::SegmentQueued {
            at: 0,
            start_frame: 12_000,
            ..
        }
    ));
    rig.play_to_end(true);
    assert_eq!(rig.rendered, as_i16(&b)[2 * 12_000..]);
}

#[test]
fn formats_of_other_channel_counts_and_ties_between_depths_do_not_leak_in() {
    // Kills: `supports` ignoring the channel count (stereo would be given the
    // mono-only F32), and I24 reported as 32 bits deep (a tie with I32 that
    // the listing order decides).
    let caps = DeviceCaps {
        class: DeviceClass::Shared,
        policy: RatePolicy::SourceRate,
        configs: vec![
            cfg(1, 44_100, 44_100, SampleFormat::F32),
            cfg(2, 44_100, 44_100, SampleFormat::I16),
        ],
    };
    assert_eq!(
        negotiate(&caps, &src(44_100, 2, Some(16))).unwrap().format,
        SampleFormat::I16
    );
    let caps = DeviceCaps {
        class: DeviceClass::Direct,
        policy: RatePolicy::SourceRate,
        configs: vec![
            cfg(2, 48_000, 48_000, SampleFormat::I32),
            cfg(2, 48_000, 48_000, SampleFormat::I24),
        ],
    };
    assert_eq!(
        negotiate(&caps, &src(48_000, 2, Some(24))).unwrap().format,
        SampleFormat::I32
    );
}
