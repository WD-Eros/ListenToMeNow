//! Device-less output (ADR-0001, D7): the test harness pulls buffers by hand,
//! exactly as a device callback would. The paced-thread variant used by the
//! engine without a sound card arrives with the engine actor (step 7).

use std::sync::Arc;

use super::protocol::{SharedState, StreamReader};
use super::quantize::OutputSample;
use super::render::Renderer;

/// A stream rendered on demand instead of by an audio device.
pub struct ManualOutput<T: OutputSample> {
    renderer: Renderer<T>,
    channels: usize,
}

impl<T: OutputSample + Copy> ManualOutput<T> {
    pub fn new(reader: StreamReader, sample_rate: u32) -> Self {
        let channels = reader.channels;
        Self {
            renderer: Renderer::new(reader, sample_rate),
            channels,
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn shared(&self) -> &Arc<SharedState> {
        self.renderer.shared()
    }

    /// Whole frames waiting in the ring, not yet rendered.
    pub fn buffered_frames(&self) -> usize {
        self.renderer.buffered_frames()
    }

    /// Renders one device buffer of `frames` frames (interleaved).
    pub fn pull(&mut self, frames: usize) -> Vec<T> {
        let mut out = vec![T::silence(); frames * self.channels];
        self.renderer.render(&mut out);
        out
    }
}
