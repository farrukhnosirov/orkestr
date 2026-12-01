//! In-process sliding-window rate limits and exponential lockout
//! (remote-access.md §10; single instance — ADR-0030).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

/// Keys are pruned once a map holds more than this many entries.
const PRUNE_ABOVE: usize = 1024;
/// Longest window any caller uses (`login-acct`, `claim-acct`: one hour).
const MAX_WINDOW: Duration = Duration::from_secs(3600);
/// Failure counters older than this are forgotten.
const FAILURE_MEMORY: Duration = Duration::from_secs(24 * 3600);

/// Sliding-window counter keyed by string.
#[derive(Debug, Default)]
pub struct Windows {
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Windows {
    /// Records a hit for `key` unless `max` hits already happened within
    /// `window`; `Err(retry_after)` when over the limit.
    ///
    /// # Errors
    /// Over the limit.
    pub fn hit(&self, key: &str, max: usize, window: Duration) -> Result<(), Duration> {
        let now = Instant::now();
        let mut map = self.hits.lock();
        if map.len() > PRUNE_ABOVE {
            // Keys (one per client IP / account) would otherwise pile up forever.
            map.retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < MAX_WINDOW));
        }
        let q = map.entry(key.to_owned()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) >= window) {
            q.pop_front();
        }
        if q.len() >= max {
            let oldest = q.front().copied().unwrap_or(now);
            return Err(window.saturating_sub(now.duration_since(oldest)));
        }
        q.push_back(now);
        Ok(())
    }

    /// Number of tracked keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.hits.lock().len()
    }

    /// Whether no key is tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Exponential lockout after repeated failures (5 free failures, then
/// 2^(n-5) seconds, capped at 15 minutes).
#[derive(Debug, Default)]
pub struct Lockout {
    /// key → (failures, locked until, last failure).
    state: Mutex<HashMap<String, LockState>>,
}

/// Failures, locked-until, last failure.
type LockState = (u32, Option<Instant>, Instant);

impl Lockout {
    /// `Err(remaining)` while locked.
    ///
    /// # Errors
    /// Locked.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        match self.state.lock().get(key) {
            Some((_, Some(until), _)) if *until > Instant::now() => Err(*until - Instant::now()),
            _ => Ok(()),
        }
    }

    /// Records a failure.
    pub fn fail(&self, key: &str) {
        let now = Instant::now();
        let mut map = self.state.lock();
        if map.len() > PRUNE_ABOVE {
            map.retain(|_, (_, until, last)| {
                until.is_some_and(|u| u > now) || now.duration_since(*last) < FAILURE_MEMORY
            });
        }
        let e = map.entry(key.to_owned()).or_insert((0, None, now));
        e.0 += 1;
        e.2 = now;
        if e.0 >= 5 {
            let secs = 2u64.saturating_pow(e.0 - 5).min(900);
            e.1 = Some(now + Duration::from_secs(secs));
        }
    }

    /// Clears after a success.
    pub fn success(&self, key: &str) {
        self.state.lock().remove(key);
    }

    /// Number of tracked keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.state.lock().len()
    }

    /// Whether no key is tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Client address from `X-Forwarded-For` written by the trusted TLS proxy in
/// front of the gateway: the **last** entry is the one that proxy appended
/// (the peer it saw); earlier entries come from the client and can be forged
/// to dodge per-IP limits and lockouts.
#[must_use]
pub fn forwarded_client(header: &str) -> Option<&str> {
    header.rsplit(',').map(str::trim).find(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_limits() {
        let w = Windows::default();
        for _ in 0..3 {
            w.hit("a", 3, Duration::from_secs(60)).unwrap();
        }
        assert!(w.hit("a", 3, Duration::from_secs(60)).is_err());
        w.hit("b", 3, Duration::from_secs(60)).unwrap();
    }

    #[test]
    fn forwarded_for_uses_the_proxy_appended_entry() {
        assert_eq!(forwarded_client("6.6.6.6, 203.0.113.7"), Some("203.0.113.7"));
        assert_eq!(forwarded_client("203.0.113.7"), Some("203.0.113.7"));
        assert_eq!(forwarded_client(" , "), None);
    }

    #[test]
    fn maps_are_pruned() {
        let w = Windows::default();
        for i in 0..(PRUNE_ABOVE + 10) {
            w.hit(&format!("k{i}"), 3, Duration::from_secs(60)).unwrap();
        }
        assert!(w.len() > PRUNE_ABOVE, "recent keys are kept");
        // Stale entries (older than the longest window) go on the next hit.
        {
            let old = Instant::now().checked_sub(MAX_WINDOW + Duration::from_secs(1));
            if let Some(old) = old {
                for q in w.hits.lock().values_mut() {
                    q.clear();
                    q.push_back(old);
                }
                w.hit("fresh", 3, Duration::from_secs(60)).unwrap();
                assert_eq!(w.len(), 1);
            }
        }
        let l = Lockout::default();
        for i in 0..(PRUNE_ABOVE + 10) {
            l.fail(&format!("ip{i}"));
        }
        if let Some(old) = Instant::now().checked_sub(FAILURE_MEMORY + Duration::from_secs(1)) {
            for e in l.state.lock().values_mut() {
                e.2 = old;
            }
            l.fail("fresh");
            assert_eq!(l.len(), 1);
        }
    }

    #[test]
    fn lockout_after_failures() {
        let l = Lockout::default();
        for _ in 0..4 {
            l.fail("ip");
        }
        assert!(l.check("ip").is_ok());
        l.fail("ip");
        assert!(l.check("ip").is_err());
        l.success("ip");
        assert!(l.check("ip").is_ok());
    }
}
