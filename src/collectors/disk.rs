use std::collections::HashSet;
use std::time::Duration;

use crate::collectors::provider::DiskDataSource;
use crate::domain::{
    CounterRateTracker, DiskSnapshot, DiskVolumeSnapshot, MetricAvailability, UnavailableReason,
};
use crate::error::CollectorError;

/// Stateful disk collector tracking per-mount cumulative I/O counter deltas.
#[derive(Debug, Default)]
pub struct DiskCollector {
    read_tracker: CounterRateTracker<String>,
    write_tracker: CounterRateTracker<String>,
}

impl DiskCollector {
    pub fn new() -> Self {
        Self {
            read_tracker: CounterRateTracker::new(),
            write_tracker: CounterRateTracker::new(),
        }
    }

    pub fn collect<S: DiskDataSource>(
        &mut self,
        source: &mut S,
        elapsed: Option<Duration>,
    ) -> Result<DiskSnapshot, CollectorError> {
        let raw_disks = source.refresh_and_read_disks()?;
        let mut active_io_mounts = HashSet::with_capacity(raw_disks.len());
        let mut volumes = Vec::with_capacity(raw_disks.len());

        for disk in raw_disks {
            let used_bytes = disk.total_bytes.saturating_sub(disk.available_bytes);
            let utilization_pct = if disk.total_bytes == 0 {
                MetricAvailability::Unavailable(UnavailableReason::NotApplicable)
            } else {
                MetricAvailability::Available(
                    ((used_bytes as f64 / disk.total_bytes as f64) * 100.0).clamp(0.0, 100.0),
                )
            };

            let (
                read_bytes_total,
                written_bytes_total,
                read_rate_bytes_per_sec,
                write_rate_bytes_per_sec,
            ) = match disk.io_counters {
                Some((read_total, write_total)) => {
                    active_io_mounts.insert(disk.mount_point.clone());
                    let read_rate =
                        self.read_tracker
                            .observe(disk.mount_point.clone(), read_total, elapsed);
                    let write_rate =
                        self.write_tracker
                            .observe(disk.mount_point.clone(), write_total, elapsed);
                    (
                        MetricAvailability::Available(read_total),
                        MetricAvailability::Available(write_total),
                        read_rate,
                        write_rate,
                    )
                }
                None => (
                    MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                    MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                    MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                    MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
                ),
            };

            volumes.push(DiskVolumeSnapshot {
                name: disk.name,
                mount_point: disk.mount_point,
                file_system: disk.file_system,
                kind: disk.kind,
                is_removable: disk.is_removable,
                total_bytes: disk.total_bytes,
                used_bytes,
                available_bytes: disk.available_bytes,
                utilization_pct,
                read_bytes_total,
                written_bytes_total,
                read_rate_bytes_per_sec,
                write_rate_bytes_per_sec,
            });
        }

        self.read_tracker
            .retain_keys(|mount| active_io_mounts.contains(mount));
        self.write_tracker
            .retain_keys(|mount| active_io_mounts.contains(mount));

        volumes.sort_by(|a, b| {
            a.mount_point
                .cmp(&b.mount_point)
                .then_with(|| a.name.cmp(&b.name))
        });

        Ok(DiskSnapshot { volumes })
    }
}
