//! Commands racing the engine's own progress (step 7 review): jumps during
//! the final drain, stops while the decoder finishes, skips while paused,
//! tracks shorter than a device period, commands without a queue.

mod common;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use common::engine_rig::*;
use rust_lib_listen_to_me_now::engine::{Command, EngineEvent, PlaybackState};
use rust_lib_listen_to_me_now::error::EngineErrorKind;
use rust_lib_listen_to_me_now::output::null_device::NullConfig;

/// A null device at `speed` times real time that keeps what it plays.
fn paced(speed: f64) -> Rig {
    Rig::start(NullConfig {
        speed,
        capture: true,
        ..NullConfig::default()
    })
}

fn count(haystack: &[f64], needle: &[f64]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|w| *w == needle)
        .count()
}

/// Waits until the callback has reached the stream's last End marker.
fn wait_stream_end(rig: &Rig) {
    let deadline = Instant::now() + WAIT;
    loop {
        let shared = rig.control.lock().latest.clone();
        if shared.is_some_and(|s| s.stream_end.load(Ordering::Acquire) != 0) {
            return;
        }
        assert!(Instant::now() < deadline, "the stream never ended");
        std::thread::yield_now();
    }
}

fn wait_stream_open(rig: &Rig) {
    let deadline = Instant::now() + WAIT;
    while rig.control.lock().opened.is_empty() {
        assert!(Instant::now() < deadline, "no stream opened");
        std::thread::yield_now();
    }
}

#[test]
fn a_seek_while_the_last_audio_drains_is_honoured() {
    let a = track_of(0.05, 44_100, 100);
    let mut rig = paced(0.05);
    rig.queue(vec![flac(&a, "race_drain_seek.flac")], 0);
    wait_stream_end(&rig);
    rig.send(Command::Seek { position_ms: 0 });
    rig.wait_for("end of queue", is_queue_end);
    let played = rig.control.lock().played.clone();
    // An excerpt past the 5 ms fade-in that follows the seek.
    let excerpt = &a.expected_f64()[2 * 600..2 * 600 + 64];
    let heard = count(&played, excerpt);
    assert_eq!(heard, 2, "the seek back to 0 was dropped");
}

#[test]
fn a_new_queue_while_the_last_audio_drains_is_played() {
    let a = track_of(0.05, 44_100, 160);
    let b = track_of(0.05, 44_100, 161);
    let mut rig = paced(0.05);
    rig.queue(vec![flac(&a, "race_drain_q1.flac")], 0);
    wait_stream_end(&rig);
    rig.queue(vec![flac(&b, "race_drain_q2.flac")], 0);
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0, 0], "the new queue's track was announced");
    let played = rig.control.lock().played.clone();
    assert_eq!(count(&played, &b.expected_f64()[..64]), 1);
}

#[test]
fn stop_is_never_followed_by_queue_ended() {
    let path = flac(&track_of(0.3, 44_100, 150), "race_stop.flac");
    for delay_us in [0u64, 500, 1_000, 2_000, 4_000, 8_000, 12_000] {
        let mut rig = paced(0.01);
        rig.queue(vec![path.clone()], 0);
        wait_stream_open(&rig);
        std::thread::sleep(Duration::from_micros(delay_us));
        rig.send(Command::Stop);
        rig.wait_for("stopped", state(PlaybackState::Stopped));
        let after = rig.idle(Duration::from_millis(200));
        assert!(
            !after.iter().any(is_queue_end),
            "QueueEnded after Stop ({delay_us} us)"
        );
    }
}

#[test]
fn skipping_past_the_end_ends_the_queue_once() {
    let mut rig = paced(0.01);
    rig.queue(vec![flac(&track_of(0.3, 44_100, 131), "race_qe.flac")], 0);
    wait_stream_open(&rig);
    rig.send(Command::SkipNext);
    rig.wait_for("end of queue", is_queue_end);
    let after = rig.idle(Duration::from_millis(300));
    assert!(!after.iter().any(is_queue_end), "second QueueEnded");
}

#[test]
fn previous_after_a_paused_skip_goes_back_a_track() {
    let tracks: Vec<PathBuf> = (0..3)
        .map(|i| {
            flac(
                &track_of(5.0, 44_100, 110 + i),
                &format!("race_prev{i}.flac"),
            )
        })
        .collect();
    let mut rig = Rig::fast();
    rig.queue(tracks, 0);
    rig.wait_for("late in track 0", position_at_least(0, 3_500));
    rig.send(Command::Pause);
    rig.wait_for("paused", state(PlaybackState::Paused));
    rig.send(Command::SkipNext);
    rig.send(Command::SkipPrevious); // track 1 is at 0 ms: back to track 0
    rig.send(Command::Play);
    let heard = rig.wait_for(
        "playback",
        |e| matches!(e, EngineEvent::Position { position_ms, .. } if *position_ms >= 200),
    );
    assert!(
        matches!(heard, EngineEvent::Position { queue_index: 0, .. }),
        "{heard:?}"
    );
}

#[test]
fn a_device_change_after_a_paused_skip_starts_the_new_track_at_zero() {
    let tracks: Vec<PathBuf> = (0..2)
        .map(|i| {
            flac(
                &track_of(5.0, 44_100, 120 + i),
                &format!("race_dev{i}.flac"),
            )
        })
        .collect();
    let mut rig = Rig::fast();
    rig.queue(tracks, 0);
    rig.wait_for("into track 0", position_at_least(0, 2_000));
    rig.send(Command::Pause);
    rig.wait_for("paused", state(PlaybackState::Paused));
    rig.send(Command::SkipNext);
    rig.send(Command::SetOutputDevice(None));
    rig.send(Command::Play);
    let heard = rig.wait_for("track 1", |e| {
        matches!(e, EngineEvent::Position { queue_index: 1, .. })
    });
    let EngineEvent::Position { position_ms, .. } = heard else {
        unreachable!()
    };
    assert!(position_ms < 500, "track 1 started at {position_ms} ms");
}

#[test]
fn commands_without_a_queue_do_nothing_but_play_reports_it() {
    let mut rig = Rig::fast();
    rig.send(Command::SkipNext);
    rig.send(Command::SkipPrevious);
    rig.send(Command::Seek { position_ms: 1_000 });
    let quiet = rig.idle(Duration::from_millis(200));
    assert!(
        quiet.iter().all(|e| matches!(
            e,
            EngineEvent::StateChanged {
                state: PlaybackState::Idle
            }
        )),
        "{quiet:?}"
    );
    rig.send(Command::Play);
    let err = rig.wait_for("error", |e| matches!(e, EngineEvent::Error { .. }));
    assert!(matches!(
        err,
        EngineEvent::Error {
            kind: EngineErrorKind::InvalidArgument,
            ..
        }
    ));
}

#[test]
fn a_track_shorter_than_a_device_period_is_announced() {
    let a = track_of(0.5, 44_100, 140);
    let b = track_of(0.02, 44_100, 141);
    let c = track_of(0.5, 44_100, 142);
    let mut rig = Rig::fast();
    let paths = vec![
        flac(&a, "race_short0.flac"),
        flac(&b, "race_short1.flac"),
        flac(&c, "race_short2.flac"),
    ];
    rig.queue(paths, 0);
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0, 1, 2]);
}

#[test]
fn pausing_during_the_final_drain_keeps_the_tail() {
    let a = track_of(0.05, 44_100, 170);
    let mut rig = paced(0.05);
    rig.queue(vec![flac(&a, "race_drain_pause.flac")], 0);
    wait_stream_end(&rig);
    rig.send(Command::Pause);
    rig.wait_for("paused", state(PlaybackState::Paused));
    let quiet = rig.idle(Duration::from_millis(800));
    assert!(!quiet.iter().any(is_queue_end), "ended while paused");
    rig.send(Command::Play);
    rig.wait_for("end of queue", is_queue_end);
}
