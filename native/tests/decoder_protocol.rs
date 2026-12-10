//! Decoder protocol edge cases found in adversarial review (2026-12-06):
//! ends after a flush, stale answers, ignored seeks, duplicate ends.

mod common;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use common::{noise, temp_path, write_flac, write_wav};
use rust_lib_listen_to_me_now::decode::{DecoderCmd, DecoderEvent, DecoderHandle, SourceRates};
use rust_lib_listen_to_me_now::error::EngineErrorKind;
use rust_lib_listen_to_me_now::output::null_backend::ManualOutput;
use rust_lib_listen_to_me_now::output::protocol::{stream_channel, unpack_playhead, EndReason};

/// Collects events until one matches `hit` (panics after 10 s).
fn wait_for(
    events: &Receiver<DecoderEvent>,
    hit: impl Fn(&DecoderEvent) -> bool,
) -> Vec<DecoderEvent> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    loop {
        assert!(Instant::now() < deadline, "timed out; saw {seen:?}");
        if let Ok(event) = events.recv_timeout(Duration::from_millis(5)) {
            let done = hit(&event);
            seen.push(event);
            if done {
                return seen;
            }
        }
    }
}

/// Events that arrive within `ms`.
fn quiet_for(events: &Receiver<DecoderEvent>, ms: u64) -> Vec<DecoderEvent> {
    std::thread::sleep(Duration::from_millis(ms));
    events.try_iter().collect()
}

struct Session {
    decoder: DecoderHandle,
    events: Receiver<DecoderEvent>,
    out: ManualOutput<i16>,
}

impl Session {
    /// Track 0 (`path`, 44.1 kHz stereo) playing in a matching stream.
    fn playing(path: PathBuf) -> Self {
        let (tx, events) = mpsc::channel();
        let decoder = DecoderHandle::spawn(tx).unwrap();
        decoder
            .send(DecoderCmd::Play {
                token: 0,
                path,
                start_frame: 0,
            })
            .unwrap();
        wait_for(&events, |e| {
            matches!(e, DecoderEvent::NeedStream { token: 0, .. })
        });
        let (writer, reader) = stream_channel(44_100, 2);
        let mut out = ManualOutput::new(reader, 44_100);
        decoder
            .send(DecoderCmd::Attach {
                token: 0,
                writer,
                accepts: SourceRates::Only(44_100),
            })
            .unwrap();
        wait_for(&events, |e| {
            matches!(e, DecoderEvent::NeedNext { after: 0 })
        });
        wait_for_frames(&out, 4_096);
        out.pull(2_048);
        Self {
            decoder,
            events,
            out,
        }
    }

    fn send(&self, cmd: DecoderCmd) {
        self.decoder.send(cmd).unwrap();
    }

    /// Renders until the stream reports an end; returns the reason.
    fn drain(&mut self) -> u8 {
        for _ in 0..1_000 {
            let end = self.out.shared().stream_end.load(Ordering::Acquire);
            if end != 0 {
                return end;
            }
            self.out.pull(512);
        }
        0
    }
}

fn wait_for_frames(out: &ManualOutput<i16>, frames: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while out.buffered_frames() < frames {
        assert!(Instant::now() < deadline, "decoder too slow");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn long(name: &str, rate: u32, seed: u64) -> PathBuf {
    write_flac(&noise(200_000, 2, 16, rate, seed), name)
}

fn short(name: &str, seed: u64) -> PathBuf {
    write_flac(&noise(5_000, 2, 16, 44_100, seed), name)
}

#[test]
fn skipping_to_another_rate_ends_the_old_stream_visibly() {
    let mut s = Session::playing(long("proto_a.flac", 44_100, 1));
    s.send(DecoderCmd::Play {
        token: 1,
        path: long("proto_b48.flac", 48_000, 2),
        start_frame: 0,
    });
    wait_for(&s.events, |e| matches!(e, DecoderEvent::Ended { .. }));
    assert_eq!(s.drain(), EndReason::Reconfigure as u8);
}

#[test]
fn skipping_to_a_missing_last_track_ends_the_queue_visibly() {
    let mut s = Session::playing(long("proto_a2.flac", 44_100, 3));
    s.send(DecoderCmd::Play {
        token: 1,
        path: temp_path("proto_missing.flac"),
        start_frame: 0,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::NeedNext { after: 1 })
    });
    s.send(DecoderCmd::NoNext { after: 1 });
    wait_for(&s.events, |e| matches!(e, DecoderEvent::Ended { .. }));
    assert_eq!(s.drain(), EndReason::EndOfQueue as u8);
}

#[test]
fn a_stale_attach_does_not_move_the_playing_track() {
    let mut s = Session::playing(long("proto_a3.flac", 44_100, 4));
    s.send(DecoderCmd::Play {
        token: 1,
        path: long("proto_b3.flac", 48_000, 5),
        start_frame: 0,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::NeedStream { token: 1, .. })
    });
    // The user skips again before the controller answered.
    s.send(DecoderCmd::Play {
        token: 2,
        path: long("proto_c3.flac", 44_100, 6),
        start_frame: 0,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::SegmentQueued { token: 2, .. })
    });
    let (writer, _reader) = stream_channel(48_000, 2);
    s.send(DecoderCmd::Attach {
        token: 1,
        writer,
        accepts: SourceRates::Only(48_000),
    });
    let later = quiet_for(&s.events, 200);
    assert!(
        !later.iter().any(|e| matches!(
            e,
            DecoderEvent::SegmentQueued { .. } | DecoderEvent::NeedStream { .. }
        )),
        "stale attach acted on: {later:?}"
    );
    for _ in 0..40 {
        s.out.pull(512);
    }
    assert_eq!(
        unpack_playhead(s.out.shared().playhead.load(Ordering::Acquire)).0,
        2
    );
}

#[test]
fn a_stale_answer_to_need_next_is_ignored() {
    let s = Session::playing(short("proto_short.flac", 7));
    s.send(DecoderCmd::Play {
        token: 2,
        path: temp_path("proto_gone.flac"),
        start_frame: 0,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::NeedNext { after: 2 })
    });
    // A late answer about track 0: must not start track 1.
    s.send(DecoderCmd::SetNext {
        after: 0,
        token: 1,
        path: short("proto_other.flac", 8),
    });
    s.send(DecoderCmd::NoNext { after: 2 });
    let seen = wait_for(&s.events, |e| matches!(e, DecoderEvent::Ended { .. }));
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, DecoderEvent::SegmentQueued { token: 1, .. })),
        "stale SetNext started a track: {seen:?}"
    );
}

#[test]
fn a_seek_for_a_track_no_longer_decoded_is_reported() {
    let a = short("proto_seek_a.flac", 9);
    let b = long("proto_seek_b.flac", 44_100, 10);
    let s = Session::playing(a);
    s.send(DecoderCmd::SetNext {
        after: 0,
        token: 1,
        path: b,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::SegmentQueued { token: 1, .. })
    });
    // Track 0 is still audible, but the decoder has moved on to track 1.
    s.send(DecoderCmd::Seek {
        of: 0,
        token: 5,
        frame: 1_000,
    });
    let seen = wait_for(&s.events, |e| matches!(e, DecoderEvent::SeekIgnored { .. }));
    assert!(matches!(
        seen.last(),
        Some(DecoderEvent::SeekIgnored { token: 5 })
    ));
    assert!(!seen
        .iter()
        .any(|e| matches!(e, DecoderEvent::SegmentQueued { token: 5, .. })));
    // A seek for the track being decoded still works.
    s.send(DecoderCmd::Seek {
        of: 1,
        token: 6,
        frame: 1_000,
    });
    wait_for(&s.events, |e| {
        matches!(e, DecoderEvent::SegmentQueued { token: 6, .. })
    });
}

#[test]
fn a_repeated_no_next_ends_the_queue_once() {
    let mut s = Session::playing(short("proto_once.flac", 11));
    s.send(DecoderCmd::NoNext { after: 0 });
    s.send(DecoderCmd::NoNext { after: 0 });
    let mut ends = wait_for(&s.events, |e| matches!(e, DecoderEvent::Ended { .. })).len();
    ends = ends.min(1);
    ends += quiet_for(&s.events, 200)
        .iter()
        .filter(|e| matches!(e, DecoderEvent::Ended { .. }))
        .count();
    assert_eq!(ends, 1);
    assert_eq!(s.drain(), EndReason::EndOfQueue as u8);
}

#[test]
fn the_queue_end_is_reported_even_without_a_stream() {
    let (tx, events) = mpsc::channel();
    let decoder = DecoderHandle::spawn(tx).unwrap();
    decoder
        .send(DecoderCmd::Play {
            token: 0,
            path: temp_path("proto_none.flac"),
            start_frame: 0,
        })
        .unwrap();
    wait_for(&events, |e| {
        matches!(e, DecoderEvent::NeedNext { after: 0 })
    });
    decoder.send(DecoderCmd::NoNext { after: 0 }).unwrap();
    let seen = wait_for(&events, |e| matches!(e, DecoderEvent::Ended { .. }));
    assert!(matches!(
        seen.last(),
        Some(DecoderEvent::Ended {
            reason: EndReason::EndOfQueue,
            ..
        })
    ));
}

#[test]
fn more_channels_than_a_stream_can_carry_is_a_skipped_track() {
    let ten = noise(2_000, 10, 16, 48_000, 12);
    let (tx, events) = mpsc::channel();
    let decoder = DecoderHandle::spawn(tx).unwrap();
    decoder
        .send(DecoderCmd::Play {
            token: 0,
            path: write_wav(&ten, "proto_ten.wav"),
            start_frame: 0,
        })
        .unwrap();
    let seen = wait_for(&events, |e| matches!(e, DecoderEvent::NeedNext { .. }));
    assert!(
        seen.iter().any(|e| matches!(e, DecoderEvent::TrackFailed { token: 0, error }
            if matches!(error.kind, EngineErrorKind::UnsupportedChannelLayout | EngineErrorKind::UnsupportedFormat))),
        "{seen:?}"
    );
    assert!(!seen
        .iter()
        .any(|e| matches!(e, DecoderEvent::NeedStream { .. })));
}
