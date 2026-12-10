//! The whole engine without a sound card (ADR-0001, step 7): control
//! thread + decoder thread + a paced null device. Checks the event order
//! the UI relies on, transport, seeks, skips, queue end, output changes
//! and the device-failure paths. The null device renders 8x real time.

mod common;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use common::engine_rig::*;
use rust_lib_listen_to_me_now::engine::{Command, EngineEvent, PlaybackState};
use rust_lib_listen_to_me_now::error::EngineErrorKind;
use rust_lib_listen_to_me_now::output::null_device::NullConfig;
use rust_lib_listen_to_me_now::output::protocol::DeviceError;
use rust_lib_listen_to_me_now::output::{ConfigRange, DeviceClass, SampleFormat};

#[test]
fn a_queue_plays_gapless_in_order_and_ends() {
    let (a, b) = (track_of(1.0, 44_100, 1), track_of(0.7, 44_100, 2));
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_a.flac"), flac(&b, "ef_b.flac")], 0);
    rig.wait_for("end of queue", is_queue_end);
    rig.wait_for("stopped", state(PlaybackState::Stopped));
    assert_eq!(rig.tracks(), [0, 1]);
    assert_eq!(
        rig.states(),
        [
            PlaybackState::Idle, // replayed on subscribe
            PlaybackState::Buffering,
            PlaybackState::Playing,
            PlaybackState::Stopped
        ]
    );
    // Positions only grow within a track, and reach its end.
    let mut last = (0, 0);
    for e in &rig.log {
        if let EngineEvent::Position {
            queue_index,
            position_ms,
        } = *e
        {
            assert!((queue_index, position_ms) >= last, "position went back");
            last = (queue_index, position_ms);
        }
    }
    assert!(last.0 == 1 && last.1 >= 600, "last position {last:?}");
    // The device received both tracks back to back, sample for sample.
    let whole: Vec<f64> = [a.expected_f64(), b.expected_f64()].concat();
    let played = rig.control.lock().played.clone();
    let start = find(&played, &whole[..64]).expect("first track played");
    assert!(
        played[start..start + whole.len()] == whole[..],
        "not gapless"
    );
    assert_eq!(rig.control.lock().opened.len(), 1, "one stream for both");
}

#[test]
fn pause_holds_the_position_and_play_resumes_it() {
    let a = track_of(3.0, 44_100, 3);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_pause.flac")], 0);
    rig.wait_for("some playback", position_at_least(0, 500));
    rig.send(Command::Pause);
    rig.wait_for("paused", state(PlaybackState::Paused));
    rig.idle(Duration::from_millis(100)); // the fade-out ends
    let before = rig.control.lock().played.len();
    let quiet = rig.idle(Duration::from_millis(300));
    assert!(
        !quiet
            .iter()
            .any(|e| matches!(e, EngineEvent::Position { .. })),
        "positions while paused: {quiet:?}"
    );
    assert_eq!(
        rig.control.lock().played.len(),
        before,
        "device kept running"
    );
    rig.send(Command::Play);
    rig.wait_for("playing", state(PlaybackState::Playing));
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0], "no track change on resume");
}

#[test]
fn a_seek_reports_the_target_then_continues_from_it() {
    let a = track_of(4.0, 44_100, 4);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_seek.flac")], 0);
    rig.wait_for("some playback", position_at_least(0, 300));
    rig.send(Command::Seek { position_ms: 3_000 });
    rig.wait_for("target position", |e| {
        matches!(
            e,
            EngineEvent::Position {
                position_ms: 3_000,
                ..
            }
        )
    });
    let after = rig.idle(Duration::from_millis(150));
    for e in &after {
        if let EngineEvent::Position { position_ms, .. } = e {
            assert!(*position_ms >= 3_000, "heard the old place: {position_ms}");
        }
    }
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0], "a seek is not a track change");
    assert!(!rig.states().contains(&PlaybackState::Paused));
}

#[test]
fn skips_move_through_the_queue() {
    let tracks: Vec<PathBuf> = (0..3)
        .map(|i| flac(&track_of(5.0, 44_100, 10 + i), &format!("ef_skip{i}.flac")))
        .collect();
    let mut rig = Rig::fast();
    rig.queue(tracks, 1);
    rig.wait_for("track 1", track(1));
    rig.send(Command::SkipNext);
    rig.wait_for("track 2", track(2));
    rig.wait_for("into track 2", position_at_least(2, 200));
    rig.send(Command::SkipPrevious); // early in the track: previous one
    rig.wait_for("track 1 again", track(1));
    rig.wait_for("well into track 1", position_at_least(1, 3_500));
    rig.send(Command::SkipPrevious); // late in the track: restart it
    rig.wait_for("restart", |e| {
        matches!(e, EngineEvent::Position { queue_index: 1, position_ms } if *position_ms < 500)
    });
    rig.send(Command::SkipNext);
    rig.wait_for("track 2 again", track(2));
    rig.send(Command::SkipNext); // past the last track
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [1, 2, 1, 2]);
}

#[test]
fn a_missing_file_is_reported_and_skipped() {
    let a = track_of(0.5, 44_100, 20);
    let c = track_of(0.5, 44_100, 21);
    let missing = common::temp_path("ef_missing.flac");
    let _ = std::fs::remove_file(&missing);
    let mut rig = Rig::fast();
    rig.queue(
        vec![flac(&a, "ef_ok_a.flac"), missing, flac(&c, "ef_ok_c.flac")],
        0,
    );
    let err = rig.wait_for("error", |e| matches!(e, EngineEvent::Error { .. }));
    let EngineEvent::Error {
        kind, queue_index, ..
    } = err
    else {
        unreachable!()
    };
    assert_eq!(
        (kind, queue_index),
        (EngineErrorKind::FileNotFound, Some(1))
    );
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0, 2]);
}

#[test]
fn a_queue_of_broken_files_ends_without_a_device() {
    let missing = common::temp_path("ef_none.flac");
    let _ = std::fs::remove_file(&missing);
    let mut rig = Rig::fast();
    rig.queue(vec![missing], 0);
    rig.wait_for("end of queue", is_queue_end);
    assert!(rig.control.lock().opened.is_empty(), "no device was needed");
}

#[test]
fn a_rate_change_reopens_the_device_at_the_new_rate() {
    let a = track_of(0.5, 44_100, 30);
    let b = track_of(0.5, 96_000, 31);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_r44.flac"), flac(&b, "ef_r96.flac")], 0);
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0, 1]);
    let rates: Vec<u32> = rig
        .control
        .lock()
        .opened
        .iter()
        .map(|o| o.1.sample_rate)
        .collect();
    assert_eq!(rates, [44_100, 96_000]);
    let outputs: Vec<u32> = rig
        .log
        .iter()
        .filter_map(|e| match e {
            EngineEvent::OutputChanged { output } => Some(output.sample_rate),
            _ => None,
        })
        .collect();
    assert_eq!(outputs, [44_100, 96_000]);
}

/// A direct 48 kHz-only device taking I32, like the dev PC's codec.
fn direct_48k() -> NullConfig {
    let mut config = NullConfig {
        speed: SPEED,
        ..NullConfig::default()
    };
    config.caps.class = DeviceClass::Direct;
    config.caps.configs = vec![ConfigRange {
        channels: 2,
        min_rate: 48_000,
        max_rate: 48_000,
        format: SampleFormat::I32,
    }];
    config
}

fn last_output(rig: &Rig) -> rust_lib_listen_to_me_now::engine::OutputInfo {
    rig.log
        .iter()
        .rev()
        .find_map(|e| match e {
            EngineEvent::OutputChanged { output } => Some(output.clone()),
            _ => None,
        })
        .expect("an OutputChanged")
}

#[test]
fn output_info_follows_the_track_and_the_volume() {
    let native = track_of(2.0, 48_000, 40);
    let mut rig = Rig::start(direct_48k());
    rig.queue(vec![flac(&native, "ef_bp.flac")], 0);
    rig.wait_for("output", |e| matches!(e, EngineEvent::OutputChanged { .. }));
    let out = last_output(&rig);
    assert!(
        out.bit_perfect && !out.dithering && !out.resampling,
        "{out:?}"
    );
    rig.send(Command::SetVolume(0.5));
    rig.wait_for(
        "output after volume",
        |e| matches!(e, EngineEvent::OutputChanged { output } if !output.bit_perfect),
    );
    assert!(last_output(&rig).dithering, "reduced volume is dithered");
    rig.send(Command::SetVolume(1.0));
    rig.wait_for(
        "bit-perfect again",
        |e| matches!(e, EngineEvent::OutputChanged { output } if output.bit_perfect),
    );
}

#[test]
fn a_resampled_track_reports_positions_in_its_own_time() {
    let a = track_of(1.5, 44_100, 41);
    let mut rig = Rig::start(direct_48k());
    rig.queue(vec![flac(&a, "ef_rs.flac")], 0);
    rig.wait_for("end of queue", is_queue_end);
    let out = last_output(&rig);
    assert!(out.resampling && !out.bit_perfect && out.sample_rate == 48_000);
    let last = rig
        .log
        .iter()
        .filter_map(|e| match e {
            EngineEvent::Position { position_ms, .. } => Some(*position_ms),
            _ => None,
        })
        .max()
        .unwrap();
    // Track time, not stream time: never past the 1.5 s of the file.
    assert!((1_300..=1_500).contains(&last), "last position {last} ms");
}

#[test]
fn a_lost_device_is_reported_and_playback_resumes_on_a_new_stream() {
    let a = track_of(4.0, 44_100, 50);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_lost.flac")], 0);
    rig.wait_for("into the track", position_at_least(0, 1_000));
    rig.control.fail_latest(DeviceError::Disconnected);
    let err = rig.wait_for("device error", |e| matches!(e, EngineEvent::Error { .. }));
    assert!(matches!(
        err,
        EngineEvent::Error {
            kind: EngineErrorKind::DeviceUnavailable,
            ..
        }
    ));
    rig.wait_for("resumed further on", position_at_least(0, 1_500));
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.control.lock().opened.len(), 2, "a second stream");
}

#[test]
fn a_busy_device_falls_back_to_the_default_one() {
    let a = track_of(0.5, 44_100, 60);
    let mut rig = Rig::start(NullConfig {
        ids: vec!["null".into(), "null:b".into()],
        speed: SPEED,
        ..NullConfig::default()
    });
    rig.control.lock().busy.insert("null:b".into());
    rig.send(Command::SetOutputDevice(Some("null:b".into())));
    rig.queue(vec![flac(&a, "ef_busy.flac")], 0);
    let err = rig.wait_for("busy", |e| matches!(e, EngineEvent::Error { .. }));
    assert!(matches!(
        err,
        EngineEvent::Error {
            kind: EngineErrorKind::DeviceBusy,
            ..
        }
    ));
    rig.wait_for("end of queue", is_queue_end);
    let opened = rig.control.lock().opened.clone();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].0, "null");
}

#[test]
fn a_new_subscriber_gets_the_current_state_at_once() {
    let a = track_of(3.0, 44_100, 70);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_sub.flac")], 0);
    rig.wait_for("playing", position_at_least(0, 300));
    let (tx, late) = mpsc::channel();
    rig.send(Command::Subscribe(Box::new(tx)));
    let first: Vec<EngineEvent> = (0..4)
        .map(|_| late.recv_timeout(WAIT).expect("replayed event"))
        .collect();
    assert!(matches!(
        first[0],
        EngineEvent::StateChanged {
            state: PlaybackState::Playing
        }
    ));
    assert!(matches!(first[1], EngineEvent::OutputChanged { .. }));
    assert!(matches!(
        first[2],
        EngineEvent::TrackChanged { queue_index: 0, .. }
    ));
    assert!(matches!(
        first[3],
        EngineEvent::Position { queue_index: 0, .. }
    ));
}

#[test]
fn stop_then_play_starts_the_track_over() {
    let a = track_of(3.0, 44_100, 80);
    let mut rig = Rig::fast();
    rig.queue(vec![flac(&a, "ef_stop.flac")], 0);
    rig.wait_for("into the track", position_at_least(0, 1_000));
    rig.send(Command::Stop);
    rig.wait_for("stopped", state(PlaybackState::Stopped));
    rig.send(Command::Play);
    rig.wait_for(
        "restarted",
        |e| matches!(e, EngineEvent::Position { position_ms, .. } if *position_ms < 500),
    );
    rig.wait_for("end of queue", is_queue_end);
}

#[test]
fn without_autoplay_nothing_plays_until_play() {
    let a = track_of(0.5, 44_100, 90);
    let mut rig = Rig::fast();
    rig.send(Command::SetQueue {
        paths: vec![flac(&a, "ef_noauto.flac")],
        start_index: 0,
        autoplay: false,
    });
    rig.wait_for("paused", state(PlaybackState::Paused));
    rig.idle(Duration::from_millis(200));
    assert!(
        rig.control.lock().opened.is_empty(),
        "no device before play"
    );
    rig.send(Command::Play);
    rig.wait_for("end of queue", is_queue_end);
    assert_eq!(rig.tracks(), [0]);
}
