//! Android-style outputs (ADR-0001, D9): a disconnected stream is a route
//! change (headphones, Bluetooth), not a failure. The engine follows the
//! new route silently, keeps its play/pause state, and only reports an
//! error when the device keeps dropping out.

mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::engine_rig::*;
use rust_lib_listen_to_me_now::engine::{Command, EngineEvent, PlaybackState};
use rust_lib_listen_to_me_now::output::null_device::NullConfig;
use rust_lib_listen_to_me_now::output::protocol::DeviceError;

fn android_rig() -> Rig {
    Rig::start(NullConfig {
        speed: SPEED,
        routine_disconnects: true,
        ..NullConfig::default()
    })
}

fn is_error(e: &EngineEvent) -> bool {
    matches!(e, EngineEvent::Error { .. })
}

/// Waits until the device has opened `n` streams.
fn wait_streams(rig: &Rig, n: usize) {
    let deadline = Instant::now() + WAIT;
    while rig.control.lock().opened.len() < n {
        assert!(Instant::now() < deadline, "stream {n} never opened");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_route_change_while_playing_continues_on_a_new_stream_without_error() {
    let a = track_of(4.0, 44_100, 70);
    let mut rig = android_rig();
    rig.queue(vec![flac(&a, "er_play.flac")], 0);
    rig.wait_for("into the track", position_at_least(0, 1_000));
    rig.control.fail_latest(DeviceError::Disconnected);
    wait_streams(&rig, 2);
    rig.wait_for("resumed further on", position_at_least(0, 1_500));
    rig.wait_for("end of queue", is_queue_end);
    assert!(!rig.log.iter().any(is_error), "no error for a route change");
}

#[test]
fn a_route_change_while_paused_stays_paused() {
    let a = track_of(4.0, 44_100, 71);
    let mut rig = android_rig();
    rig.queue(vec![flac(&a, "er_pause.flac")], 0);
    rig.wait_for("into the track", position_at_least(0, 1_000));
    rig.send(Command::Pause);
    rig.wait_for("paused", state(PlaybackState::Paused));
    let paused_at = rig.log.len();
    rig.control.fail_latest(DeviceError::Disconnected);
    let quiet = rig.idle(Duration::from_millis(400));
    assert!(!quiet.iter().any(is_error), "no error: {quiet:?}");
    assert!(
        !rig.log[paused_at..]
            .iter()
            .any(state(PlaybackState::Playing)),
        "never plays on its own after a route change"
    );
    rig.send(Command::Play);
    rig.wait_for("resumed further on", position_at_least(0, 1_500));
    assert!(rig.control.lock().opened.len() >= 2, "a new stream");
}

#[test]
fn a_device_that_keeps_dropping_out_is_reported() {
    let a = track_of(6.0, 44_100, 72);
    let mut rig = android_rig();
    rig.queue(vec![flac(&a, "er_flap.flac")], 0);
    rig.wait_for("playing", position_at_least(0, 100));
    for n in 1..=5 {
        wait_streams(&rig, n);
        rig.control.fail_latest(DeviceError::Disconnected);
    }
    rig.wait_for("reported once it keeps happening", is_error);
}
