//! Lock-free protocol between the decoder thread, the control thread and
//! the real-time callback (ADR-0001, D1 and "Contracts").
//!
//! Invariants:
//! - I1: one producer (decoder) and one consumer (callback) per ring.
//! - I2: positions are frames since the stream was created and never decrease.
//! - I3: a marker takes effect before frame `at` is rendered.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};

/// Upper bound on channels the renderer handles (stack scratch size).
pub const MAX_CHANNELS: usize = 8;
/// Seconds of audio buffered between decoder and callback.
pub const RING_SECONDS: usize = 2;
pub const MARKER_CAPACITY: usize = 64;

/// Why the stream stops producing audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EndReason {
    EndOfQueue = 1,
    /// The next track needs a different stream (rate or channel count).
    Reconfigure = 2,
}

/// Timeline events, pushed by the decoder at exact frame positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// A track starts (or restarts after a seek) at frame `at`.
    Segment {
        at: u64,
        token: u16,
        /// Integer bit depth of the source; `None` for lossy sources.
        source_bits: Option<u8>,
        resampling: bool,
    },
    End {
        at: u64,
        reason: EndReason,
    },
}

impl Marker {
    pub fn at(&self) -> u64 {
        match *self {
            Marker::Segment { at, .. } | Marker::End { at, .. } => at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Transport {
    Playing = 1,
    Paused = 2,
}

impl Transport {
    pub fn from_u8(v: u8) -> Self {
        if v == Transport::Paused as u8 {
            Transport::Paused
        } else {
            Transport::Playing
        }
    }
}

/// Why a device stream stopped working (`SharedState::device_error`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DeviceError {
    /// Unplugged or otherwise gone.
    Disconnected = 1,
    /// Any other backend failure; the stream must be reopened.
    Failed = 2,
}

/// Atomics shared by the three threads for one output stream.
#[derive(Debug)]
pub struct SharedState {
    // Decoder -> callback.
    pub flush_to: AtomicU64,
    // Control -> callback (last writer wins).
    pub transport: AtomicU8,
    pub gain_bits: AtomicU64,
    // Callback -> control.
    pub playhead: AtomicU64,
    pub read_pos: AtomicU64,
    /// Highest `flush_to` the callback has handled: a flush is pending
    /// while `flush_to > flush_done`.
    pub flush_done: AtomicU64,
    pub transport_ack: AtomicU8,
    /// 0 while playing, else the `EndReason` that was reached.
    pub stream_end: AtomicU8,
    pub xruns: AtomicU32,
    pub clipped: AtomicU32,
    // Device error callback -> control.
    /// 0 while the device works, else a `DeviceError` code.
    pub device_error: AtomicU8,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            flush_to: AtomicU64::new(0),
            transport: AtomicU8::new(Transport::Playing as u8),
            gain_bits: AtomicU64::new(1.0f64.to_bits()),
            playhead: AtomicU64::new(pack_playhead(0, 0)),
            read_pos: AtomicU64::new(0),
            flush_done: AtomicU64::new(0),
            transport_ack: AtomicU8::new(Transport::Playing as u8),
            stream_end: AtomicU8::new(0),
            xruns: AtomicU32::new(0),
            clipped: AtomicU32::new(0),
            device_error: AtomicU8::new(0),
        }
    }
}

impl SharedState {
    pub fn set_gain(&self, gain: f64) {
        self.gain_bits.store(gain.to_bits(), Ordering::Relaxed);
    }

    pub fn gain(&self) -> f64 {
        f64::from_bits(self.gain_bits.load(Ordering::Relaxed))
    }

    pub fn set_transport(&self, transport: Transport) {
        self.transport.store(transport as u8, Ordering::Release);
    }
}

const FRAMES_BITS: u32 = 48;
const FRAMES_MASK: u64 = (1 << FRAMES_BITS) - 1;

/// Packs (segment token, frames since segment start) into one atomic word.
pub fn pack_playhead(token: u16, frames: u64) -> u64 {
    (u64::from(token) << FRAMES_BITS) | (frames & FRAMES_MASK)
}

pub fn unpack_playhead(packed: u64) -> (u16, u64) {
    ((packed >> FRAMES_BITS) as u16, packed & FRAMES_MASK)
}

/// Decoder side of a stream.
pub struct StreamWriter {
    samples: Producer<f64>,
    markers: Producer<Marker>,
    shared: Arc<SharedState>,
    channels: usize,
    sample_rate: u32,
    write_pos: u64,
}

/// Callback side of a stream, consumed by the renderer.
pub struct StreamReader {
    pub(crate) samples: Consumer<f64>,
    pub(crate) markers: Consumer<Marker>,
    pub(crate) shared: Arc<SharedState>,
    pub(crate) channels: usize,
}

/// Creates the rings and shared state for a stream of `channels` at `sample_rate`.
pub fn stream_channel(sample_rate: u32, channels: usize) -> (StreamWriter, StreamReader) {
    assert!(
        (1..=MAX_CHANNELS).contains(&channels),
        "unsupported channel count {channels}"
    );
    let capacity = RING_SECONDS * sample_rate as usize * channels;
    let (sample_tx, sample_rx) = RingBuffer::new(capacity);
    let (marker_tx, marker_rx) = RingBuffer::new(MARKER_CAPACITY);
    let shared = Arc::new(SharedState::default());
    let writer = StreamWriter {
        samples: sample_tx,
        markers: marker_tx,
        shared: Arc::clone(&shared),
        channels,
        sample_rate,
        write_pos: 0,
    };
    let reader = StreamReader {
        samples: sample_rx,
        markers: marker_rx,
        shared,
        channels,
    };
    (writer, reader)
}

impl std::fmt::Debug for StreamWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamWriter")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .field("write_pos", &self.write_pos)
            .finish_non_exhaustive()
    }
}

impl StreamWriter {
    pub fn shared(&self) -> &Arc<SharedState> {
        &self.shared
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames written since the stream was created.
    pub fn write_pos(&self) -> u64 {
        self.write_pos
    }

    /// Room left, in whole frames.
    pub fn free_frames(&self) -> usize {
        self.samples.slots() / self.channels
    }

    /// Pushes as many whole frames of `interleaved` as fit; returns frames pushed.
    pub fn push_frames(&mut self, interleaved: &[f64]) -> usize {
        let frames = (interleaved.len() / self.channels).min(self.free_frames());
        let n = frames * self.channels;
        if n > 0 {
            self.samples
                .push_entire_slice(&interleaved[..n])
                .expect("free_frames guarantees room");
        }
        self.write_pos += frames as u64;
        frames
    }

    /// Pushes a marker; `false` if the marker ring is full (caller retries).
    pub fn push_marker(&mut self, marker: Marker) -> bool {
        debug_assert!(marker.at() >= self.write_pos, "marker in the past");
        self.markers.push(marker).is_ok()
    }

    /// Asks the callback to discard everything written so far (seek, skip).
    /// Contract: the next marker pushed must be a `Segment` at `write_pos`,
    /// which is how the callback tells stale markers from new ones.
    pub fn request_flush(&self) {
        self.shared
            .flush_to
            .store(self.write_pos, Ordering::Release);
    }
}
