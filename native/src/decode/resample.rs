//! Streaming sample-rate conversion (ADR-0001, D4, D5) around rubato's
//! synchronous FFT resampler.
//!
//! - **Aligned.** The resampler's delay is trimmed, so output frame `k` is
//!   the signal at input time `k * rate_in / rate_out`.
//! - **Exact length.** `finish` flushes the tail so that exactly
//!   `round(n_in * rate_out / rate_in)` frames come out since the last reset.
//! - **Chunk-independent.** Input is gathered into fixed 4096-frame blocks
//!   whatever the caller's packet sizes, so feeding two tracks one after the
//!   other is bit-identical to feeding their concatenation (gapless).
//!
//! Runs on the decoder thread: it may allocate (never on the RT thread).

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler, WindowFunction};

use crate::error::{EngineError, EngineErrorKind, EngineResult};

/// Input frames per FFT block. One large block puts the cutoff closest to
/// Nyquist; the latency is irrelevant behind a 2 s ring.
const CHUNK_FRAMES: usize = 4096;

pub struct StreamResampler {
    inner: Fft<f64>,
    channels: usize,
    rate_in: u32,
    rate_out: u32,
    /// Interleaved input not yet processed (less than one block after
    /// `process` returns).
    pending: Vec<f64>,
    /// Interleaved scratch for one output block.
    block_out: Vec<f64>,
    /// Leading output frames still to drop (the resampler's delay).
    to_trim: usize,
    /// Input frames fed and output frames emitted since the last reset.
    fed: u64,
    produced: u64,
}

impl std::fmt::Debug for StreamResampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamResampler")
            .field("rate_in", &self.rate_in)
            .field("rate_out", &self.rate_out)
            .field("channels", &self.channels)
            .field("fed", &self.fed)
            .field("produced", &self.produced)
            .finish_non_exhaustive()
    }
}

impl StreamResampler {
    pub fn new(rate_in: u32, rate_out: u32, channels: usize) -> EngineResult<Self> {
        let unsupported = |why: &str| {
            EngineError::new(
                EngineErrorKind::UnsupportedFormat,
                format!("cannot resample {rate_in} Hz to {rate_out} Hz: {why}"),
            )
        };
        // rubato's output FFT is ceil(CHUNK / (rate_in/g)) * rate_out/g frames
        // (g = gcd): coprime odd rates make it huge. Refuse before allocating.
        let g = gcd(rate_in, rate_out).max(1);
        let (num, den) = (u64::from(rate_in / g), u64::from(rate_out / g));
        let fft_out = (CHUNK_FRAMES as u64).div_ceil(num.max(1)) * den;
        if rate_in == 0 || rate_out == 0 || fft_out > MAX_FFT_FRAMES {
            return Err(unsupported("rates too unusual"));
        }
        let inner = Fft::<f64>::new_custom(
            rate_in as usize,
            rate_out as usize,
            CHUNK_FRAMES,
            1,
            channels,
            WindowFunction::BlackmanHarris2,
            FixedSync::Input,
        )
        .map_err(|err| unsupported(&err.to_string()))?;
        let block_out = vec![0.0; inner.output_frames_max() * channels];
        let to_trim = inner.output_delay();
        Ok(Self {
            inner,
            channels,
            rate_in,
            rate_out,
            pending: Vec::with_capacity(CHUNK_FRAMES * channels),
            block_out,
            to_trim,
            fed: 0,
            produced: 0,
        })
    }

    pub fn rate_in(&self) -> u32 {
        self.rate_in
    }

    /// Output frames that the input fed so far stands for:
    /// `round(fed * rate_out / rate_in)`. Where the next input frame lands.
    pub fn output_position(&self) -> u64 {
        scale(self.fed, self.rate_in, self.rate_out)
    }

    /// Output frames appended to `out` since the last reset.
    pub fn produced(&self) -> u64 {
        self.produced
    }

    /// Resamples interleaved `input`, appending whatever output is ready.
    pub fn process(&mut self, input: &[f64], out: &mut Vec<f64>) -> EngineResult<()> {
        let ch = self.channels;
        debug_assert_eq!(input.len() % ch, 0, "whole frames only");
        self.fed += (input.len() / ch) as u64;
        let mut rest = input;
        while !rest.is_empty() {
            let room = CHUNK_FRAMES * ch - self.pending.len();
            let take = room.min(rest.len());
            self.pending.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.pending.len() == CHUNK_FRAMES * ch {
                self.run_block(None, out)?;
                self.pending.clear();
            }
        }
        Ok(())
    }

    /// Ends the stream: flushes the partial block and the delay line so that
    /// exactly `output_position()` frames have been produced in total.
    pub fn finish(&mut self, out: &mut Vec<f64>) -> EngineResult<()> {
        let expected = self.output_position();
        let partial = self.pending.len() / self.channels;
        // rubato reads a full block even for a partial one: pad with zeros.
        self.pending.resize(CHUNK_FRAMES * self.channels, 0.0);
        if partial > 0 {
            self.run_block(Some(partial), out)?;
        }
        while self.produced < expected {
            self.run_block(Some(0), out)?;
        }
        self.pending.clear();
        let extra = (self.produced - expected) as usize;
        out.truncate(out.len() - extra * self.channels);
        self.produced = expected;
        Ok(())
    }

    /// Forgets all state (seek, or reuse after `finish`).
    pub fn reset(&mut self) {
        self.inner.reset();
        self.pending.clear();
        self.to_trim = self.inner.output_delay();
        self.fed = 0;
        self.produced = 0;
    }

    fn run_block(&mut self, partial_len: Option<usize>, out: &mut Vec<f64>) -> EngineResult<()> {
        let ch = self.channels;
        let input = InterleavedSlice::new(&self.pending, ch, CHUNK_FRAMES).map_err(internal)?;
        let frames_out = self.block_out.len() / ch;
        let mut output =
            InterleavedSlice::new_mut(&mut self.block_out, ch, frames_out).map_err(internal)?;
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len,
            active_channels_mask: None,
        };
        let (_, written) = self
            .inner
            .process_into_buffer(&input, &mut output, Some(&indexing))
            .map_err(internal)?;
        let skip = self.to_trim.min(written);
        self.to_trim -= skip;
        out.extend_from_slice(&self.block_out[skip * ch..written * ch]);
        self.produced += (written - skip) as u64;
        Ok(())
    }
}

/// Largest output FFT accepted (frames per channel): 2^20, about 16 MB of
/// f64 buffers for 8 channels. Every common rate pair is far below it.
const MAX_FFT_FRAMES: u64 = 1 << 20;

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// `round(frames * to / from)` in exact integer arithmetic.
pub fn scale(frames: u64, from: u32, to: u32) -> u64 {
    let num = u128::from(frames) * u128::from(to);
    let den = u128::from(from);
    ((2 * num + den) / (2 * den)) as u64
}

fn internal(err: impl std::fmt::Display) -> EngineError {
    EngineError::new(EngineErrorKind::Internal, format!("resampler: {err}"))
}

#[cfg(test)]
#[path = "resample_tests.rs"]
mod tests;
