use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use crate::domain::{MetricAvailability, UnavailableReason};

/// Computes per-second rates from monotonic cumulative counters and actual elapsed time.
///
/// Handles initial warm-up ticks, zero/non-finite elapsed durations, counter resets
/// (`current < previous`), and cleanup of vanished keys (unmounted disks, removed NICs,
/// or exited processes).
#[derive(Debug, Clone)]
pub struct CounterRateTracker<K: Eq + Hash> {
    previous: HashMap<K, u64>,
}

impl<K: Eq + Hash> Default for CounterRateTracker<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash> CounterRateTracker<K> {
    pub fn new() -> Self {
        Self {
            previous: HashMap::new(),
        }
    }

    /// Observe a cumulative counter value and compute its per-second rate since the previous tick.
    pub fn observe(
        &mut self,
        key: K,
        current_counter: u64,
        elapsed: Option<Duration>,
    ) -> MetricAvailability<f64> {
        let prev = self.previous.insert(key, current_counter);

        let Some(prev_counter) = prev else {
            return MetricAvailability::Unavailable(UnavailableReason::WarmingUp);
        };

        let Some(dt) = elapsed else {
            return MetricAvailability::Unavailable(UnavailableReason::WarmingUp);
        };

        let dt_secs = dt.as_secs_f64();
        if dt_secs <= 0.0 || !dt_secs.is_finite() {
            return MetricAvailability::Unavailable(UnavailableReason::WarmingUp);
        }

        if current_counter < prev_counter {
            return MetricAvailability::Unavailable(UnavailableReason::CounterReset);
        }

        let delta = current_counter - prev_counter;
        MetricAvailability::Available((delta as f64) / dt_secs)
    }

    /// Retain only keys matching `keep`, pruning disappeared interfaces, disks, or processes.
    pub fn retain_keys<F>(&mut self, mut keep: F)
    where
        F: FnMut(&K) -> bool,
    {
        self.previous.retain(|k, _| keep(k));
    }

    /// Number of currently tracked counter baselines.
    pub fn tracked_len(&self) -> usize {
        self.previous.len()
    }
}
