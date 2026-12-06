//! Channel mapping from the source layout to the stream layout (ADR-0001, D3.2).
//!
//! Phase 1 supports identity and mono duplicated to stereo. Any other
//! combination is refused by `ChannelMap::between`, never guessed.

/// How source channels become stream channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelMap {
    /// Same layout: samples pass through untouched (bit-perfect).
    Identity,
    /// One source channel copied to left and right. Still exact.
    MonoToStereo,
}

impl ChannelMap {
    /// The map from `source` channels to `stream` channels, if supported.
    pub fn between(source: u16, stream: u16) -> Option<Self> {
        match (source, stream) {
            (s, d) if s == d && s > 0 => Some(Self::Identity),
            (1, 2) => Some(Self::MonoToStereo),
            _ => None,
        }
    }

    pub fn is_identity(self) -> bool {
        self == Self::Identity
    }

    /// Replaces `out` with `input` mapped to the stream layout. For the
    /// identity map the buffers are swapped instead of copied.
    pub fn apply(self, input: &mut Vec<f64>, out: &mut Vec<f64>) {
        out.clear();
        match self {
            Self::Identity => std::mem::swap(input, out),
            Self::MonoToStereo => out.extend(input.iter().flat_map(|&s| [s, s])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_maps() {
        assert_eq!(ChannelMap::between(2, 2), Some(ChannelMap::Identity));
        assert_eq!(ChannelMap::between(6, 6), Some(ChannelMap::Identity));
        assert_eq!(ChannelMap::between(1, 2), Some(ChannelMap::MonoToStereo));
        assert_eq!(ChannelMap::between(2, 1), None);
        assert_eq!(ChannelMap::between(6, 2), None);
        assert_eq!(ChannelMap::between(0, 0), None);
    }

    #[test]
    fn identity_passes_samples_through() {
        let mut input = vec![0.25, -0.5, 1.0 / 3.0, -1.0];
        let expected = input.clone();
        let mut out = vec![9.0];
        ChannelMap::Identity.apply(&mut input, &mut out);
        assert_eq!(out, expected);
    }

    #[test]
    fn mono_is_duplicated_exactly() {
        let mut input = vec![0.25, -1.0, f64::from(i32::MAX) / 2f64.powi(31)];
        let mut out = vec![9.0];
        ChannelMap::MonoToStereo.apply(&mut input, &mut out);
        let expected: Vec<f64> = input.iter().flat_map(|&s| [s, s]).collect();
        assert_eq!(out, expected);
    }
}
