//! Dev CLI: plays files back to back on a real device (ADR-0001, step 5).
//!
//!   cargo run --release --example play -- --list
//!   cargo run --release --example play -- [--device hw:CARD=PCH,DEV=0] a.flac b.flac
//!
//! It answers the decoder thread the way the engine's controller will
//! (step 7): one device stream per output plan, gapless within a stream,
//! the old stream drained before a new one is opened.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use rust_lib_listen_to_me_now::decode::{
    DecoderCmd, DecoderEvent, DecoderHandle, SourceFormat, SourceRates,
};
use rust_lib_listen_to_me_now::output::cpal_backend::{
    list_output_devices, CpalStream, OutputDevice,
};
use rust_lib_listen_to_me_now::output::protocol::{stream_channel, EndReason, StreamWriter};
use rust_lib_listen_to_me_now::output::{negotiate, DeviceCaps, OutputPlan, RatePolicy};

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
    let device = OutputDevice::open(args.device.as_deref())?;
    let caps = device.caps()?;
    println!(
        "device: {} [{}] {:?}",
        device.info().name,
        device.info().id,
        caps.class
    );
    if std::env::var_os("PLAY_SHOW_CAPS").is_some() {
        for c in &caps.configs {
            let (ch, lo, hi, f) = (c.channels, c.min_rate, c.max_rate, c.format);
            println!("  caps: {ch} ch, {lo}-{hi} Hz, {f:?}");
        }
    }
    Player::new(device, caps, args.files)?.run()
}

struct Player {
    // Dropped first: the device stream closes before the decoder (and the
    // ring's producer side) goes away.
    stream: Option<CpalStream>,
    device: OutputDevice,
    caps: DeviceCaps,
    files: Vec<PathBuf>,
    decoder: DecoderHandle,
    events: mpsc::Receiver<DecoderEvent>,
    /// The stream requested by `NeedStream`, opened once the old one drained.
    pending: Option<(u16, SourceFormat)>,
}

impl Player {
    fn new(device: OutputDevice, caps: DeviceCaps, files: Vec<PathBuf>) -> Result<Self> {
        let (tx, events) = mpsc::channel();
        let decoder = DecoderHandle::spawn(tx)?;
        decoder.send(DecoderCmd::Play {
            token: 0,
            path: files[0].clone(),
            start_frame: 0,
        })?;
        Ok(Self {
            device,
            caps,
            files,
            decoder,
            events,
            stream: None,
            pending: None,
        })
    }

    fn run(mut self) -> Result<()> {
        loop {
            match self.events.recv_timeout(Duration::from_millis(200)) {
                Ok(event) => {
                    if self.on_event(event)? {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("decoder stopped".into()),
            }
            self.check_device()?;
        }
        if let Some(stream) = self.stream.take() {
            wait_drained(&stream)?;
            report(&stream);
        }
        Ok(())
    }

    /// Returns true once the queue has ended.
    fn on_event(&mut self, event: DecoderEvent) -> Result<bool> {
        match event {
            DecoderEvent::NeedNext { after } => {
                let next = usize::from(after) + 1;
                let cmd = match self.files.get(next) {
                    Some(path) => DecoderCmd::SetNext {
                        after,
                        token: u16::try_from(next)?,
                        path: path.clone(),
                    },
                    None => DecoderCmd::NoNext { after },
                };
                self.decoder.send(cmd)?;
            }
            DecoderEvent::NeedStream { token, format } => {
                self.pending = Some((token, format));
                if self.stream.is_none() {
                    self.open_pending()?;
                }
            }
            DecoderEvent::Ended {
                reason: EndReason::Reconfigure,
                ..
            } => {
                if let Some(old) = self.stream.take() {
                    wait_drained(&old)?;
                    report(&old);
                }
                self.open_pending()?;
            }
            DecoderEvent::Ended {
                reason: EndReason::EndOfQueue,
                ..
            } => return Ok(true),
            DecoderEvent::SegmentQueued { token, format, .. } => {
                let name = self.files[usize::from(token)].display();
                // Per track: tracks of different depths share a stream.
                let bit_perfect = self
                    .stream
                    .as_ref()
                    .is_some_and(|s| is_bit_perfect(s.plan(), &format));
                println!(
                    "track {token}: {name} ({} {} Hz, {} ch, {}){}",
                    format.codec,
                    format.sample_rate,
                    format.channels,
                    format
                        .bits_per_sample
                        .map_or("lossy or float".into(), |b| format!("{b} bits")),
                    if bit_perfect { ", bit-perfect" } else { "" },
                );
            }
            DecoderEvent::TrackFailed { token, error } => {
                eprintln!("track {token} skipped: {error}");
            }
            DecoderEvent::SeekIgnored { .. } => {}
        }
        Ok(false)
    }

    fn open_pending(&mut self) -> Result<()> {
        let Some((token, format)) = self.pending.take() else {
            return Ok(());
        };
        let plan = negotiate(&self.caps, &format)?;
        // Desktop: one stream per source rate (resampled only if the device
        // lacks it). Mixer-rate devices take every rate (D4).
        let accepts = match self.caps.policy {
            RatePolicy::SourceRate => SourceRates::Only(format.sample_rate),
            RatePolicy::MixerRate(_) => SourceRates::Any,
        };
        let (writer, reader) = stream_channel(plan.sample_rate, plan.channels.into());
        let stream = self.device.open_stream(&plan, reader)?;
        println!(
            "stream: {} Hz, {} ch, {:?}, {:?}",
            plan.sample_rate, plan.channels, plan.format, plan.class
        );
        // Store the stream before attaching: the track line printed on
        // `SegmentQueued` reads its plan.
        stream.play()?;
        self.stream = Some(stream);
        self.attach(token, writer, accepts)?;
        Ok(())
    }

    fn attach(&self, token: u16, writer: StreamWriter, accepts: SourceRates) -> Result<()> {
        self.decoder.send(DecoderCmd::Attach {
            token,
            writer,
            accepts,
        })?;
        Ok(())
    }

    fn check_device(&self) -> Result<()> {
        if let Some(stream) = &self.stream {
            let code = stream.shared().device_error.load(Ordering::Acquire);
            if code != 0 {
                return Err(format!("device error (code {code})").into());
            }
        }
        Ok(())
    }
}

/// Waits until the callback has rendered the stream's End marker, then for
/// the device buffer to play out, so the end of the track is heard.
fn wait_drained(stream: &CpalStream) -> Result<()> {
    let shared = stream.shared();
    let deadline = Instant::now() + Duration::from_secs(10);
    while shared.stream_end.load(Ordering::Acquire) == 0 {
        let code = shared.device_error.load(Ordering::Acquire);
        if code != 0 {
            return Err(format!("device error (code {code}) while draining").into());
        }
        if Instant::now() > deadline {
            return Err("stream never drained".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let rate = u64::from(stream.plan().sample_rate);
    let buffered = u64::from(stream.device_buffer_frames().unwrap_or(0));
    // Two device buffers (ALSA keeps up to buffer_size queued) plus margin.
    std::thread::sleep(Duration::from_millis(2 * buffered * 1000 / rate + 100));
    Ok(())
}

/// The path is transparent and the track's samples fit the format exactly
/// (no dither at unity gain).
fn is_bit_perfect(plan: &OutputPlan, format: &SourceFormat) -> bool {
    let depth_fits = match (plan.format.int_bits(), format.bits_per_sample) {
        (Some(q), Some(n)) => n <= q,
        (None, Some(n)) => n <= 24, // f32 holds 24-bit integers exactly
        (_, None) => false,         // lossy or float: dithered or converted
    };
    plan.transparent_path() && depth_fits && format.sample_rate == plan.sample_rate
}

fn report(stream: &CpalStream) {
    let shared = stream.shared();
    println!(
        "stream closed: {} frames played, {} underruns, {} clipped samples",
        shared.read_pos.load(Ordering::Acquire),
        shared.xruns.load(Ordering::Acquire),
        shared.clipped.load(Ordering::Acquire),
    );
}
