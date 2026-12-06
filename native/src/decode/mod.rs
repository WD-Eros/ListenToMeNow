//! Decoding: file probing, packet decoding to f64, accurate seek.
//! The decoder thread loop (gapless handoff) lands in step 4 (ADR-0001, D7).

pub mod source;
