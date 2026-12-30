//! Limits what one computer can ask of this one.

use std::{
    collections::HashMap,
    hash::Hash,
    sync::Mutex,
    time::{Duration, Instant},
};

/// What one unit of work pays back over time: 20 units a second.
const UNIT: Duration = Duration::from_millis(50);
/// How much can be used at once after a quiet period: 100 units.
const BURST: Duration = Duration::from_secs(5);
/// Work that would have to wait longer than this is refused. It is well below
/// the time after which a requester gives up.
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// Sources remembered before those that are paid up are forgotten.
const MAX_IDLE: usize = 4096;

/// Slows down each source of work on its own, so that a busy one does not hold
/// up the rest.
pub struct Limiter<K> {
    /// When each source will have paid for all its work so far.
    paid_at: Mutex<HashMap<K, Instant>>,
}

impl<K> Default for Limiter<K> {
    fn default() -> Self {
        Self { paid_at: Mutex::default() }
    }
}

impl<K: Eq + Hash> Limiter<K> {
    /// How long `source` must wait before `units` of work, or `None` if it has
    /// asked for far too much already.
    pub fn charge(&self, source: K, units: u32, now: Instant) -> Option<Duration> {
        let mut sources = self.paid_at.lock().unwrap_or_else(|e| e.into_inner());
        if sources.len() >= MAX_IDLE {
            sources.retain(|_, paid_at| *paid_at > now);
        }
        let before = sources.get(&source).copied().unwrap_or(now).max(now);
        let wait = (before + UNIT * units).saturating_duration_since(now + BURST);
        if wait > LONGEST_WAIT {
            return None;
        }
        sources.insert(source, before + UNIT * units);
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_is_slowed_and_then_refused() {
        let (limiter, start) = (Limiter::default(), Instant::now());
        let waits: Vec<_> = (0..1000).map(|_| limiter.charge("flood", 1, start)).collect();
        assert!(waits[..100].iter().all(|w| *w == Some(Duration::ZERO)));
        assert_eq!(waits[199], Some(LONGEST_WAIT));
        assert!(waits[200..].iter().all(|w| w.is_none()));
        assert_eq!(limiter.charge("someone else", 1, start), Some(Duration::ZERO));
        assert_eq!(limiter.charge("flood", 1, start + BURST * 2), Some(Duration::ZERO), "forgiven once paid");
    }

    #[test]
    fn one_request_at_a_time_is_never_refused() {
        let (limiter, mut now) = (Limiter::default(), Instant::now());
        let start = now;
        for _ in 0..1000 {
            now += limiter.charge((), 4, now).expect("a patient requester");
        }
        assert_eq!((now - start).as_secs(), 195);
    }
}
