//! Deterministic reference fixtures, synthesized at test time.
#![allow(dead_code)] // Each test binary uses a different subset.

pub mod engine_rig;
pub mod harness;

use std::path::PathBuf;

/// An integer PCM signal with known samples (interleaved).
#[derive(Debug, Clone)]
pub struct Signal {
    pub samples: Vec<i32>,
    pub channels: u16,
    pub bits: u32,
    pub sample_rate: u32,
}

impl Signal {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    /// Exact f64 value the decoder must produce for each sample.
    pub fn expected_f64(&self) -> Vec<f64> {
        let scale = (1u64 << (self.bits - 1)) as f64;
        self.samples.iter().map(|&s| f64::from(s) / scale).collect()
    }
}

/// Full-scale seeded white noise: hits every bit, including the extremes.
pub fn noise(frames: usize, channels: u16, bits: u32, sample_rate: u32, seed: u64) -> Signal {
    let half = 1i64 << (bits - 1);
    let mut state = seed | 1;
    let mut samples: Vec<i32> = (0..frames * usize::from(channels))
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state % (2 * half as u64)) as i64 - half) as i32
        })
        .collect();
    // Put both rails on every channel, regularly (not only on frame 0).
    for (i, frame) in samples.chunks_exact_mut(usize::from(channels)).enumerate() {
        if i % 997 == 0 {
            let rail = if (i / 997) % 2 == 0 { half - 1 } else { -half };
            frame.fill(rail as i32);
        }
    }
    Signal {
        samples,
        channels,
        bits,
        sample_rate,
    }
}

/// Correlated stereo chirp near full scale (right = 0.5 x left, phase
/// shifted): FLAC encodes it with LPC and stereo decorrelation, unlike noise.
pub fn stereo_chirp(frames: usize, bits: u32, sample_rate: u32) -> Signal {
    let full = ((1i64 << (bits - 1)) - 1) as f64;
    let samples = (0..frames)
        .flat_map(|i| {
            let t = i as f64 / f64::from(sample_rate);
            let phase = 2.0 * std::f64::consts::PI * (200.0 * t + 2000.0 * t * t);
            let left = (0.98 * full * phase.sin()).round() as i32;
            let right = (0.49 * full * (phase + 0.3).sin()).round() as i32;
            [left, right]
        })
        .collect();
    Signal {
        samples,
        channels: 2,
        bits,
        sample_rate,
    }
}

/// Channel assignment of the first FLAC frame (0-7 independent,
/// 8 left/side, 9 side/right, 10 mid/side).
pub fn first_frame_channel_assignment(flac: &[u8]) -> u8 {
    let mut i = 4;
    loop {
        let last = flac[i] & 0x80 != 0;
        let len = usize::from(flac[i + 1]) << 16
            | usize::from(flac[i + 2]) << 8
            | usize::from(flac[i + 3]);
        i += 4 + len;
        if last {
            break;
        }
    }
    assert_eq!(&flac[i..i + 2], &[0xFF, 0xF8], "frame sync");
    flac[i + 3] >> 4
}

/// A sine at `freq` Hz and -1 dBFS, identical on every channel.
pub fn sine(frames: usize, channels: u16, bits: u32, sample_rate: u32, freq: f64) -> Signal {
    let amp = 0.89 * ((1i64 << (bits - 1)) - 1) as f64;
    let samples = (0..frames)
        .flat_map(|i| {
            let t = i as f64 / f64::from(sample_rate);
            let v = (amp * (2.0 * std::f64::consts::PI * freq * t).sin()).round() as i32;
            std::iter::repeat_n(v, usize::from(channels))
        })
        .collect();
    Signal {
        samples,
        channels,
        bits,
        sample_rate,
    }
}

/// A path in Cargo's per-target scratch dir (inside target/, never /tmp).
pub fn temp_path(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fixtures");
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir.join(name)
}

pub fn write_flac(signal: &Signal, name: &str) -> PathBuf {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let config = flacenc::config::Encoder::default()
        .into_verified()
        .expect("flac config");
    let source = flacenc::source::MemSource::from_samples(
        &signal.samples,
        usize::from(signal.channels),
        signal.bits as usize,
        signal.sample_rate as usize,
    );
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .expect("flac encode");
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).expect("flac write");
    let mut bytes = sink.as_slice().to_vec();
    fix_streaminfo_min_block_size(&mut bytes);
    let path = temp_path(name);
    std::fs::write(&path, &bytes).expect("write flac file");
    path
}

/// flacenc 0.5.1 stores the size of the short final block as the minimum
/// block size. The FLAC spec excludes the last block from that field, and
/// symphonia then mistakes the stream for a variable-block-size one. libFLAC
/// (which produces real-world files) writes min == max for fixed block sizes.
fn fix_streaminfo_min_block_size(bytes: &mut [u8]) {
    // "fLaC" (4) + metadata block header (4), then STREAMINFO:
    // min block size (2 bytes), max block size (2 bytes).
    assert_eq!(&bytes[..4], b"fLaC", "not a FLAC stream");
    assert_eq!(
        bytes[4] & 0x7F,
        0,
        "first metadata block must be STREAMINFO"
    );
    let max_block = [bytes[10], bytes[11]];
    bytes[8..10].copy_from_slice(&max_block);
}

pub fn write_wav(signal: &Signal, name: &str) -> PathBuf {
    let spec = hound::WavSpec {
        channels: signal.channels,
        sample_rate: signal.sample_rate,
        bits_per_sample: signal.bits as u16,
        sample_format: hound::SampleFormat::Int,
    };
    let path = temp_path(name);
    let mut writer = hound::WavWriter::create(&path, spec).expect("create wav");
    for &s in &signal.samples {
        writer.write_sample(s).expect("write sample");
    }
    writer.finalize().expect("finalize wav");
    path
}
