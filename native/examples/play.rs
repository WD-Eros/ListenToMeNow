//! Dev CLI: plays files through the engine on a real device (ADR-0001,
//! steps 5 and 7).
//!
//!   cargo run --release --example play -- --list
//!   cargo run --release --example play -- [--device hw:CARD=PCH,DEV=0] a.flac b.flac
//!
//! While playing, type a command and Enter:
//!   p  pause / play     n  next     b  previous     s 42  seek to 42 s
//!   v 0.5  volume       x  stop     q  quit

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use rust_lib_listen_to_me_now::engine::{Command, Engine, EngineEvent, PlaybackState};
use rust_lib_listen_to_me_now::output::cpal_backend::{list_output_devices, CpalProvider};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Args {
    device: Option<String>,
    list: bool,
    files: Vec<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        device: None,
        list: false,
        files: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--list" => args.list = true,
            "--device" => args.device = Some(it.next().ok_or("--device needs a value")?),
            _ => args.files.push(std::fs::canonicalize(&arg)?),
        }
    }
    if !args.list && args.files.is_empty() {
        return Err("usage: play [--list] [--device ID] FILE...".into());
    }
    Ok(args)
}

fn main() -> Result<()> {
    let args = parse_args()?;
    if args.list {
        for d in list_output_devices()? {
            let default = if d.is_default { " (default)" } else { "" };
            println!("{:?}\t{}\t{}{default}", d.class, d.id, d.name);
        }
        return Ok(());
    }
    let engine = Engine::start(Box::new(CpalProvider {}))?;
    let (tx, events) = mpsc::channel();
    engine.send(Command::Subscribe(Box::new(tx)))?;
    if args.device.is_some() {
        engine.send(Command::SetOutputDevice(args.device))?;
    }
    engine.send(Command::SetQueue {
        paths: args.files,
        start_index: 0,
        autoplay: true,
    })?;
    let commands = spawn_stdin_reader();
    let mut paused = false;
    loop {
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(EngineEvent::QueueEnded) => {
                println!("queue ended");
                break;
            }
            Ok(event) => {
                if let EngineEvent::StateChanged { state } = event {
                    paused = state == PlaybackState::Paused;
                }
                print_event(&event);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("engine stopped".into()),
        }
        while let Ok(line) = commands.try_recv() {
            match parse_command(&line, paused) {
                Some(None) => return Ok(()),
                Some(Some(command)) => engine.send(command)?,
                None => eprintln!("? p n b s <sec> v <0-1> x q"),
            }
        }
    }
    Ok(())
}

/// `Some(None)` quits.
fn parse_command(line: &str, paused: bool) -> Option<Option<Command>> {
    let mut words = line.split_whitespace();
    let command = match (words.next()?, words.next()) {
        ("q", _) => return Some(None),
        ("p", _) if paused => Command::Play,
        ("p", _) => Command::Pause,
        ("n", _) => Command::SkipNext,
        ("b", _) => Command::SkipPrevious,
        ("x", _) => Command::Stop,
        ("s", Some(sec)) => Command::Seek {
            position_ms: (sec.parse::<f64>().ok()?.max(0.0) * 1000.0) as u32,
        },
        ("v", Some(gain)) => Command::SetVolume(gain.parse::<f64>().ok()?.clamp(0.0, 1.0)),
        _ => return None,
    };
    Some(Some(command))
}

fn spawn_stdin_reader() -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(|l| l.ok()) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

fn print_event(event: &EngineEvent) {
    match event {
        EngineEvent::Position { .. } => {}
        EngineEvent::TrackChanged { queue_index, track } => {
            let bits = track
                .bits_per_sample
                .map_or("lossy or float".into(), |b| format!("{b} bits"));
            println!(
                "track {queue_index}: {} ({} {} Hz, {} ch, {bits})",
                track.path, track.codec, track.sample_rate, track.channels
            );
        }
        EngineEvent::OutputChanged { output } => println!(
            "output: {} - {} Hz {:?} {:?}{}{}{}",
            output.device_name,
            output.sample_rate,
            output.sample_format,
            output.class,
            if output.resampling {
                ", resampling"
            } else {
                ""
            },
            if output.dithering { ", dithering" } else { "" },
            if output.bit_perfect {
                ", bit-perfect"
            } else {
                ""
            },
        ),
        other => println!("{other:?}"),
    }
}
