use std::collections::HashSet;
use std::time::Duration;

use crate::collectors::provider::ProcessDataSource;
use crate::domain::{
    CounterRateTracker, MetricAvailability, ProcessEntry, ProcessSnapshot, ProcessSortBy,
    UnavailableReason,
};
use crate::error::CollectorError;

/// Stateful process collector tracking CPU warm-up and per-process `(pid, name)` I/O deltas.
#[derive(Debug)]
pub struct ProcessCollector {
    warmed_up: bool,
    accumulated_elapsed: Duration,
    min_interval: Duration,
    read_tracker: CounterRateTracker<(u32, String)>,
    write_tracker: CounterRateTracker<(u32, String)>,
}

impl Default for ProcessCollector {
    fn default() -> Self {
        Self::new(Duration::from_millis(200))
    }
}

impl ProcessCollector {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            warmed_up: false,
            accumulated_elapsed: Duration::ZERO,
            min_interval,
            read_tracker: CounterRateTracker::new(),
            write_tracker: CounterRateTracker::new(),
        }
    }

    pub fn collect<S: ProcessDataSource>(
        &mut self,
        source: &mut S,
        elapsed: Option<Duration>,
        logical_cores: usize,
        sort_by: ProcessSortBy,
    ) -> Result<ProcessSnapshot, CollectorError> {
        if let Some(dt) = elapsed {
            self.accumulated_elapsed = self.accumulated_elapsed.saturating_add(dt);
            if self.accumulated_elapsed >= self.min_interval {
                self.warmed_up = true;
            }
        }

        let raw_processes = source.refresh_and_read_processes()?;
        let total_process_count = raw_processes.len();
        let divisor = logical_cores.max(1) as f64;
        let mut active_io_keys = HashSet::with_capacity(raw_processes.len());
        let mut processes = Vec::with_capacity(raw_processes.len());

        for proc_raw in raw_processes {
            let (cpu_utilization_pct, cpu_raw_core_pct) = if !self.warmed_up {
                (
                    MetricAvailability::Unavailable(UnavailableReason::WarmingUp),
                    MetricAvailability::Unavailable(UnavailableReason::WarmingUp),
                )
            } else {
                let raw_f64 = f64::from(proc_raw.raw_cpu_pct);
                if raw_f64.is_finite() {
                    let raw = raw_f64.max(0.0);
                    let norm = (raw / divisor).clamp(0.0, 100.0);
                    (
                        MetricAvailability::Available(norm),
                        MetricAvailability::Available(raw),
                    )
                } else {
                    (
                        MetricAvailability::Unavailable(UnavailableReason::CollectorError),
                        MetricAvailability::Unavailable(UnavailableReason::CollectorError),
                    )
                }
            };

            let (disk_read_rate_bytes_per_sec, disk_write_rate_bytes_per_sec) =
                match proc_raw.io_counters {
                    Some((read_total, write_total)) => {
                        let key = (proc_raw.pid, proc_raw.name.clone());
                        active_io_keys.insert(key.clone());
                        let read_rate = self.read_tracker.observe(key.clone(), read_total, elapsed);
                        let write_rate = self.write_tracker.observe(key, write_total, elapsed);
                        (read_rate, write_rate)
                    }
                    None => (
                        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                    ),
                };

            processes.push(ProcessEntry {
                pid: proc_raw.pid,
                name: proc_raw.name,
                status: proc_raw.status,
                cpu_utilization_pct,
                cpu_raw_core_pct,
                memory_rss_bytes: proc_raw.memory_rss_bytes,
                virtual_memory_bytes: proc_raw.virtual_memory_bytes,
                disk_read_rate_bytes_per_sec,
                disk_write_rate_bytes_per_sec,
            });
        }

        self.read_tracker
            .retain_keys(|key| active_io_keys.contains(key));
        self.write_tracker
            .retain_keys(|key| active_io_keys.contains(key));

        ProcessSnapshot::sort_processes(&mut processes, sort_by);

        Ok(ProcessSnapshot {
            total_process_count,
            sorted_by: sort_by,
            processes,
        })
    }
}
