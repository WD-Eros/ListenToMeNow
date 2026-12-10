//! The engine-side play queue (ADR-0001, D7): paths, the current item, and
//! the decoder tokens that name queue items. Pure: no threads, no I/O.
//!
//! Every decoder request (play, next track) gets a fresh token. A jump
//! (new queue, skip, seek, restart) forgets the old tokens, so late
//! decoder events about them are recognised as stale and ignored.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::decode::NO_TRACK;

#[derive(Debug, Default)]
pub struct Queue {
    items: Vec<PathBuf>,
    /// The item being played (or about to be).
    current: usize,
    tokens: HashMap<u16, usize>,
    last_token: u16,
}

impl Queue {
    /// Replaces the items; `start` must be a valid index.
    pub fn replace(&mut self, items: Vec<PathBuf>, start: usize) {
        debug_assert!(start < items.len());
        self.items = items;
        self.current = start;
        self.tokens.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn current(&self) -> usize {
        self.current
    }

    pub fn set_current(&mut self, index: usize) {
        if index < self.items.len() {
            self.current = index;
        }
    }

    pub fn path(&self, index: usize) -> Option<&Path> {
        self.items.get(index).map(PathBuf::as_path)
    }

    pub fn next_index(&self, index: usize) -> Option<usize> {
        (index + 1 < self.items.len()).then_some(index + 1)
    }

    /// A token for a new decoder request about `index`. Tokens 0 (the
    /// playhead of a stream that has rendered nothing) and `NO_TRACK` are
    /// never issued.
    pub fn issue(&mut self, index: usize) -> u16 {
        loop {
            self.last_token = self.last_token.wrapping_add(1);
            let token = self.last_token;
            if token != 0 && token != NO_TRACK && !self.tokens.contains_key(&token) {
                self.tokens.insert(token, index);
                return token;
            }
        }
    }

    /// Forgets every issued token (a jump makes them stale).
    pub fn forget_tokens(&mut self) {
        self.tokens.clear();
    }

    /// The queue item `token` names, unless it is stale.
    pub fn index_of(&self, token: u16) -> Option<usize> {
        self.tokens.get(&token).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(n: usize) -> Queue {
        let mut q = Queue::default();
        q.replace(
            (0..n)
                .map(|i| PathBuf::from(format!("/m/{i}.flac")))
                .collect(),
            0,
        );
        q
    }

    #[test]
    fn tokens_map_to_items_until_forgotten() {
        let mut q = queue(3);
        let a = q.issue(0);
        let b = q.issue(1);
        assert_ne!(a, b);
        assert_eq!((q.index_of(a), q.index_of(b)), (Some(0), Some(1)));
        q.forget_tokens();
        assert_eq!(q.index_of(a), None);
        let c = q.issue(2);
        assert!(
            c != a && c != b,
            "a forgotten token is not reissued at once"
        );
    }

    #[test]
    fn tokens_skip_zero_and_no_track_when_wrapping() {
        let mut q = queue(1);
        q.last_token = NO_TRACK - 2;
        let issued: Vec<u16> = (0..3).map(|_| q.issue(0)).collect();
        assert_eq!(issued, [NO_TRACK - 1, 1, 2]);
        assert!(!issued.contains(&0) && !issued.contains(&NO_TRACK));
    }

    #[test]
    fn live_tokens_are_never_reissued() {
        let mut q = queue(1);
        let first = q.issue(0);
        q.last_token = first - 1; // wrap all the way round onto a live token
        let next = q.issue(0);
        assert_ne!(next, first);
    }

    #[test]
    fn navigation_stays_inside_the_queue() {
        let mut q = queue(2);
        assert_eq!(q.next_index(0), Some(1));
        assert_eq!(q.next_index(1), None);
        q.set_current(5);
        assert_eq!(q.current(), 0, "out of range is ignored");
        q.set_current(1);
        assert_eq!(q.current(), 1);
    }
}
