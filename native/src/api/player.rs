//! Player commands for Dart (ADR-0001, D8). Each call validates its
//! arguments, then queues a command for the engine and returns: `Ok` means
//! accepted, not done. Outcomes arrive on `engine_events`.
//!
//! The engine starts on the first call (D1: nothing at app startup).

use std::path::PathBuf;
use std::sync::OnceLock;

use super::types::{EngineError, EngineErrorKind, EngineEvent, OutputDeviceInfo};
use crate::engine::{Command, Engine};
use crate::frb_generated::StreamSink;
use crate::frb_sink::DartSink;
use crate::output::system::{self, SystemDevices};

const MAX_QUEUE: usize = 10_000;
const MAX_PATH_BYTES: usize = 4_096;

/// Subscribes to engine events. The latest subscriber wins; it receives
/// the current state, output, track and position at once.
pub fn engine_events(sink: StreamSink<EngineEvent>) -> Result<(), EngineError> {
    send(Command::Subscribe(Box::new(DartSink(sink))))
}

/// Replaces the queue with `paths` (absolute file paths) and starts at
/// `start_index`.
pub fn set_queue(paths: Vec<String>, start_index: u32, autoplay: bool) -> Result<(), EngineError> {
    let (paths, start_index) = validate_queue(paths, start_index)?;
    send(Command::SetQueue {
        paths,
        start_index,
        autoplay,
    })
}

pub fn play() -> Result<(), EngineError> {
    send(Command::Play)
}

pub fn pause() -> Result<(), EngineError> {
    send(Command::Pause)
}

pub fn stop() -> Result<(), EngineError> {
    send(Command::Stop)
}

/// Seeks in the current track; past its end skips to the next one.
pub fn seek(position_ms: u32) -> Result<(), EngineError> {
    send(Command::Seek { position_ms })
}

pub fn skip_next() -> Result<(), EngineError> {
    send(Command::SkipNext)
}

/// Restarts the track, or goes to the previous one near its start.
pub fn skip_previous() -> Result<(), EngineError> {
    send(Command::SkipPrevious)
}

/// Volume in [0, 1] (no boost). Below 1 the output is dithered.
pub fn set_volume(gain: f64) -> Result<(), EngineError> {
    if !gain.is_finite() || !(0.0..=1.0).contains(&gain) {
        return Err(EngineError::invalid("volume must be within [0, 1]"));
    }
    send(Command::SetVolume(gain))
}

/// Output devices. Slow (it probes the system): never call it at startup.
pub fn list_output_devices() -> Result<Vec<OutputDeviceInfo>, EngineError> {
    let devices = system::list_devices()?;
    Ok(devices.into_iter().map(Into::into).collect())
}

/// Chooses the output device: an id from `list_output_devices`, an ALSA
/// PCM name such as `hw:0,0`, or `None` for the system default.
pub fn set_output_device(device_id: Option<String>) -> Result<(), EngineError> {
    if let Some(id) = &device_id {
        check_text(id, "device id")?;
    }
    send(Command::SetOutputDevice(device_id))
}

static ENGINE: OnceLock<Option<Engine>> = OnceLock::new();

/// Pauses playback if the engine runs; never starts it (Android's
/// "becoming noisy" broadcast can arrive before any playback).
#[flutter_rust_bridge::frb(ignore)]
pub(crate) fn pause_if_running() {
    if let Some(Some(engine)) = ENGINE.get() {
        let _ = engine.send(Command::Pause);
    }
}

fn send(command: Command) -> Result<(), EngineError> {
    let engine = ENGINE.get_or_init(|| match Engine::start(Box::new(SystemDevices::new())) {
        Ok(engine) => Some(engine),
        Err(err) => {
            log::error!("engine failed to start: {err}");
            None
        }
    });
    match engine {
        Some(engine) => Ok(engine.send(command)?),
        None => Err(EngineError {
            kind: EngineErrorKind::EngineUnavailable,
            message: "engine failed to start".into(),
        }),
    }
}

/// Checks the queue arguments (ADR-0001, Contracts). Files are opened by
/// the decoder thread, never here.
fn validate_queue(paths: Vec<String>, start: u32) -> Result<(Vec<PathBuf>, usize), EngineError> {
    if paths.is_empty() || paths.len() > MAX_QUEUE {
        return Err(EngineError::invalid(format!(
            "the queue must hold 1 to {MAX_QUEUE} paths"
        )));
    }
    let start = usize::try_from(start).unwrap_or(usize::MAX);
    if start >= paths.len() {
        return Err(EngineError::invalid(
            "start_index is past the end of the queue",
        ));
    }
    let mut checked = Vec::with_capacity(paths.len());
    for path in paths {
        check_text(&path, "path")?;
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err(EngineError::invalid("paths must be absolute"));
        }
        checked.push(path);
    }
    Ok((checked, start))
}

fn check_text(text: &str, what: &str) -> Result<(), EngineError> {
    if text.is_empty() || text.len() > MAX_PATH_BYTES || text.contains('\0') {
        return Err(EngineError::invalid(format!(
            "{what} must be 1 to {MAX_PATH_BYTES} bytes without NUL"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invalid(result: Result<(Vec<PathBuf>, usize), EngineError>) -> bool {
        matches!(
            result,
            Err(EngineError {
                kind: EngineErrorKind::InvalidArgument,
                ..
            })
        )
    }

    #[test]
    fn queue_arguments_are_checked_before_reaching_the_engine() {
        let ok = vec!["/music/a.flac".to_owned(), "/music/b.flac".to_owned()];
        assert_eq!(
            validate_queue(ok.clone(), 1).unwrap(),
            (
                vec![
                    PathBuf::from("/music/a.flac"),
                    PathBuf::from("/music/b.flac")
                ],
                1
            )
        );
        assert!(invalid(validate_queue(vec![], 0)), "empty");
        assert!(invalid(validate_queue(ok.clone(), 2)), "start past the end");
        assert!(
            invalid(validate_queue(vec!["music/a.flac".into()], 0)),
            "relative"
        );
        assert!(
            invalid(validate_queue(vec![String::new()], 0)),
            "empty path"
        );
        assert!(invalid(validate_queue(vec!["/a\0b".into()], 0)), "NUL");
        let long = format!("/{}", "x".repeat(MAX_PATH_BYTES));
        assert!(invalid(validate_queue(vec![long], 0)), "too long");
        let many = vec!["/a.flac".to_owned(); MAX_QUEUE + 1];
        assert!(invalid(validate_queue(many, 0)), "too many");
    }

    #[test]
    fn volume_outside_unity_range_is_refused() {
        for gain in [-0.1, 1.01, f64::NAN, f64::INFINITY] {
            let err = set_volume(gain).unwrap_err();
            assert_eq!(err.kind, EngineErrorKind::InvalidArgument, "{gain}");
        }
    }
}
