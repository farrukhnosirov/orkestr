//! Per-device, per-class token buckets of remote calls (remote-access.md §7):
//! the core's authorization asks the `remote` module before every remote call.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use orkestr_domain::DeviceId;
use orkestr_protocol::policy::RateClass;
use parking_lot::Mutex;

/// Token-bucket parameters `(capacity, refill per second)`; `None` = unlimited.
#[must_use]
pub fn bucket_params(class: RateClass) -> Option<(f64, f64)> {
    match class {
        RateClass::Read => Some((50.0, 50.0)),
        RateClass::Write => Some((10.0, 10.0)),
        RateClass::Expensive => Some((5.0, 1.0)),
        RateClass::Auth => Some((5.0, 0.2)),
        RateClass::Emergency => None,
        // node protocol: heartbeats + 512 KiB blob chunks from a coordinator (Phase 6)
        RateClass::Node => Some((400.0, 200.0)),
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

/// Per-device, per-class token buckets.
#[derive(Debug, Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<(DeviceId, RateClass), Bucket>>,
}

impl RateLimiter {
    /// Takes one token; `Err(retry_after)` when empty.
    ///
    /// # Errors
    /// The bucket is empty.
    pub fn check(&self, device: DeviceId, class: RateClass) -> Result<(), Duration> {
        self.check_at(device, class, Instant::now())
    }

    /// [`Self::check`] at an explicit instant (tests).
    ///
    /// # Errors
    /// The bucket is empty.
    pub fn check_at(&self, device: DeviceId, class: RateClass, now: Instant) -> Result<(), Duration> {
        let Some((cap, rate)) = bucket_params(class) else { return Ok(()) };
        let mut map = self.buckets.lock();
        let b = map.entry((device, class)).or_insert(Bucket { tokens: cap, at: now });
        let elapsed = now.saturating_duration_since(b.at).as_secs_f64();
        b.tokens = (b.tokens + elapsed * rate).min(cap);
        b.at = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(())
        } else {
            Err(Duration::from_secs_f64((1.0 - b.tokens) / rate))
        }
    }

    /// Drops a device's buckets (revocation).
    pub fn forget(&self, device: DeviceId) {
        self.buckets.lock().retain(|(d, _), _| *d != device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limits_per_class() {
        let l = RateLimiter::default();
        let d = DeviceId::new();
        let t0 = Instant::now();
        for _ in 0..5 {
            l.check_at(d, RateClass::Expensive, t0).unwrap();
        }
        let retry = l.check_at(d, RateClass::Expensive, t0).unwrap_err();
        assert!(retry > Duration::from_millis(900) && retry <= Duration::from_secs(1));
        l.check_at(d, RateClass::Expensive, t0 + Duration::from_secs(1)).unwrap();
        for _ in 0..10 {
            l.check_at(d, RateClass::Write, t0).unwrap();
        }
        assert!(l.check_at(d, RateClass::Write, t0).is_err());
        // other device unaffected; emergency never throttled
        l.check_at(DeviceId::new(), RateClass::Write, t0).unwrap();
        for _ in 0..1000 {
            l.check_at(d, RateClass::Emergency, t0).unwrap();
        }
        for _ in 0..50 {
            l.check_at(d, RateClass::Read, t0).unwrap();
        }
        assert!(l.check_at(d, RateClass::Read, t0).is_err());
    }
}
