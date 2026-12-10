//! Real-time render loop (ADR-0001, D3, D6, invariants I3-I6).
//!
//! `Renderer::render` runs on the audio device thread: it never allocates,
//! frees, locks, logs or performs I/O. Missing data renders as silence.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::protocol::{
    pack_playhead, EndReason, Marker, SharedState, StreamReader, Transport, MAX_CHANNELS,
};
use super::quantize::{needs_dither, DitherInputs, OutputSample, Tpdf};

/// Fade length for transport actions (pause, resume, seek): 5 ms.
const RAMP_SECONDS: f64 = 0.005;

/// Per-callback snapshot of the control/decoder requests.
#[derive(Debug, Clone, Copy)]
struct Requests {
    transport: Transport,
    flush_to: u64,
}

pub struct Renderer<T: OutputSample> {
    input: StreamReader,
    channels: usize,
    /// Fade length in frames, and position within it. The level is
    /// `ramp_pos / ramp_len`: integer steps keep 0.0 and 1.0 exact, and the
    /// level can never exceed 1.0.
    ramp_len: u32,
    ramp_pos: u32,
    gain: f64,
    read_pos: u64,
    /// Highest `flush_to` already handled.
    flushed_to: u64,
    token: u16,
    segment_start: u64,
    source_bits: Option<u8>,
    resampling: bool,
    ended: bool,
    /// No data was available: further misses are the same underrun.
    starved: bool,
    /// Between a flush and its new Segment: the playhead is frozen.
    awaiting_segment: bool,
    dither: [Tpdf; MAX_CHANNELS],
    frame: [f64; MAX_CHANNELS],
    _format: std::marker::PhantomData<T>,
}

impl<T: OutputSample> Renderer<T> {
    pub fn new(input: StreamReader, sample_rate: u32) -> Self {
        let channels = input.channels;
        let gain = sanitize_gain(input.shared.gain(), 1.0);
        let ramp_len = ((RAMP_SECONDS * f64::from(sample_rate)).round() as u32).max(1);
        Self {
            input,
            channels,
            ramp_len,
            ramp_pos: ramp_len,
            gain,
            read_pos: 0,
            flushed_to: 0,
            token: 0,
            segment_start: 0,
            source_bits: None,
            resampling: false,
            ended: false,
            starved: true, // nothing to play yet is not an underrun
            awaiting_segment: false,
            dither: std::array::from_fn(|ch| Tpdf::new(ch as u64 + 1)),
            frame: [0.0; MAX_CHANNELS],
            _format: std::marker::PhantomData,
        }
    }

    /// Shared state of the stream being rendered.
    pub fn shared(&self) -> &Arc<SharedState> {
        &self.input.shared
    }

    /// Whole frames waiting in the sample ring (diagnostics and tests).
    pub fn buffered_frames(&self) -> usize {
        self.input.samples.slots() / self.channels
    }

    /// Fills `out` (interleaved device buffer) and publishes the playhead.
    pub fn render(&mut self, out: &mut [T]) {
        let shared = &self.input.shared;
        let requests = Requests {
            transport: Transport::from_u8(shared.transport.load(Ordering::Acquire)),
            flush_to: shared.flush_to.load(Ordering::Acquire),
        };
        let frames = out.len() / self.channels;
        let target_gain = sanitize_gain(shared.gain(), self.gain);
        let gain_step = (target_gain - self.gain) / frames.max(1) as f64;
        let mut clipped = 0u32;
        let mut chunks = out.chunks_exact_mut(self.channels);
        for (i, frame_out) in chunks.by_ref().enumerate() {
            self.gain = if i + 1 == frames {
                target_gain
            } else {
                self.gain + gain_step
            };
            clipped += self.render_frame(frame_out, requests, gain_step != 0.0);
        }
        chunks.into_remainder().fill(T::silence());
        self.publish(requests.transport, clipped);
    }

    fn render_frame(&mut self, out: &mut [T], req: Requests, gain_moving: bool) -> u32 {
        let flushing = req.flush_to > self.flushed_to;
        let paused = req.transport == Transport::Paused;
        if flushing || paused {
            let limit = if flushing { req.flush_to } else { u64::MAX };
            if self.fade_out(limit) {
                return self.write_frame(out, gain_moving);
            }
        }
        if flushing {
            self.discard_until(req.flush_to);
        }
        if paused || !self.next_frame() {
            out.fill(T::silence());
            return 0;
        }
        self.ramp_pos = (self.ramp_pos + 1).min(self.ramp_len);
        self.write_frame(out, gain_moving)
    }

    /// Renders one more frame of fade-out, never reading at or past
    /// `limit`. Returns false once silent; nothing is consumed then.
    fn fade_out(&mut self, limit: u64) -> bool {
        if self.ramp_pos == 0 || self.read_pos >= limit || !self.next_frame() {
            self.ramp_pos = 0;
            return false;
        }
        self.ramp_pos -= 1;
        true
    }

    /// Loads the next frame into `self.frame` and advances `read_pos`.
    /// False at the end of the stream or on underrun (renders silence).
    fn next_frame(&mut self) -> bool {
        self.apply_markers(); // an End may be due without any data
        if self.ended || !self.pull_frame() {
            return false;
        }
        // Markers pushed just before this frame are visible now that its
        // samples were acquired (I3): apply them before rendering it.
        self.apply_markers();
        if self.ended {
            return false;
        }
        self.read_pos += 1;
        true
    }

    /// Reads one frame from the ring into `self.frame`; false on underrun.
    fn pull_frame(&mut self) -> bool {
        let ch = self.channels;
        let Ok(chunk) = self.input.samples.read_chunk(ch) else {
            if !self.starved {
                // A real underrun: the audio that comes back fades in.
                // Waiting for the first data (stream start, after a flush)
                // is not one; a flush sets its own fade-in.
                self.starved = true;
                self.input.shared.xruns.fetch_add(1, Ordering::Relaxed);
                self.ramp_pos = 0;
            }
            return false;
        };
        let (a, b) = chunk.as_slices();
        self.frame[..a.len()].copy_from_slice(a);
        self.frame[a.len()..ch].copy_from_slice(b);
        chunk.commit_all();
        self.starved = false;
        true
    }

    /// Drops audio below `flush_to` and every marker pushed before the
    /// flush (I4). The decoder pushes a Segment at `flush_to` right after
    /// flushing, so stale markers are those before that Segment.
    fn discard_until(&mut self, flush_to: u64) {
        let available = (self.input.samples.slots() / self.channels) as u64;
        let frames = flush_to.saturating_sub(self.read_pos).min(available) as usize;
        if let Ok(chunk) = self.input.samples.read_chunk(frames * self.channels) {
            chunk.commit_all();
        }
        self.read_pos += frames as u64;
        while let Ok(&marker) = self.input.markers.peek() {
            if matches!(marker, Marker::Segment { at, .. } if at >= flush_to) {
                break;
            }
            let _ = self.input.markers.pop();
        }
        self.flushed_to = flush_to;
        self.input.shared.stream_end.store(0, Ordering::Release);
        self.ended = false;
        self.starved = true; // the decoder is refilling: not an underrun
        self.ramp_pos = 0;
        self.awaiting_segment = true;
    }

    /// Applies every marker due at `read_pos` (I3).
    fn apply_markers(&mut self) {
        while let Ok(&marker) = self.input.markers.peek() {
            if marker.at() > self.read_pos {
                break;
            }
            let _ = self.input.markers.pop();
            match marker {
                Marker::Segment {
                    at,
                    token,
                    source_bits,
                    resampling,
                } => {
                    self.token = token;
                    self.segment_start = at;
                    self.source_bits = source_bits;
                    self.resampling = resampling;
                    self.ended = false;
                    self.awaiting_segment = false;
                    self.input.shared.stream_end.store(0, Ordering::Release);
                }
                Marker::End { reason, .. } => self.end(reason),
            }
        }
    }

    fn end(&mut self, reason: EndReason) {
        self.ended = true;
        self.input
            .shared
            .stream_end
            .store(reason as u8, Ordering::Release);
    }

    /// Scales, dithers and quantizes `self.frame`. Returns clipped samples.
    fn write_frame(&mut self, out: &mut [T], gain_moving: bool) -> u32 {
        let level = f64::from(self.ramp_pos) / f64::from(self.ramp_len);
        let factor = self.gain * level;
        let dither = needs_dither(DitherInputs {
            output_is_float: T::IS_FLOAT,
            output_bits: T::BITS,
            source_bits: self.source_bits.map(u32::from),
            gain: self.gain,
            resampling: self.resampling,
            ramping: self.ramp_pos < self.ramp_len || gain_moving,
        });
        let mut clipped = 0;
        for (ch, sample) in out.iter_mut().enumerate() {
            let d = if dither {
                self.dither[ch].next_lsb()
            } else {
                0.0
            };
            let (value, clip) = T::quantize(self.frame[ch] * factor, d);
            *sample = value;
            clipped += u32::from(clip);
        }
        clipped
    }

    fn publish(&self, transport: Transport, clipped: u32) {
        let shared = &self.input.shared;
        if !self.awaiting_segment {
            let frames = self.read_pos.saturating_sub(self.segment_start);
            shared
                .playhead
                .store(pack_playhead(self.token, frames), Ordering::Release);
        }
        shared.read_pos.store(self.read_pos, Ordering::Release);
        shared.flush_done.store(self.flushed_to, Ordering::Release);
        if clipped > 0 {
            shared.clipped.fetch_add(clipped, Ordering::Relaxed);
        }
        // Paused is acknowledged only once the fade-out has finished.
        let ack = if transport == Transport::Paused && self.ramp_pos == 0 {
            Transport::Paused
        } else {
            Transport::Playing
        };
        shared.transport_ack.store(ack as u8, Ordering::Release);
    }
}

/// Gains outside [0, 1] or non-finite values are ignored (keep `previous`).
fn sanitize_gain(gain: f64, previous: f64) -> f64 {
    if gain.is_finite() && (0.0..=1.0).contains(&gain) {
        gain
    } else {
        previous
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
