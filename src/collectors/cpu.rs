use std::time::Duration;

use crate::collectors::provider::CpuDataSource;
use crate::domain::{CoreCpuReading, CpuSnapshot, MetricAvailability, UnavailableReason};
use crate::error::CollectorError;

/// Stateful CPU collector that enforces warm-up before emitting utilization percentages.
#[derive(Debug, Clone)]
pub struct CpuCollector {
    warmed_up: bool,
    accumulated_elapsed: Duration,
    min_interval: Duration,
}

impl Default for CpuCollector {
    fn default() -> Self {
        Self::new(Duration::from_millis(200))
    }
}

impl CpuCollector {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            warmed_up: false,
            accumulated_elapsed: Duration::ZERO,
            min_interval,
        }
    }

    pub fn collect<S: CpuDataSource>(
        &mut self,
        source: &mut S,
        elapsed: Option<Duration>,
    ) -> Result<CpuSnapshot, CollectorError> {
        if let Some(dt) = elapsed {
            self.accumulated_elapsed = self.accumulated_elapsed.saturating_add(dt);
            if self.accumulated_elapsed >= self.min_interval {
                self.warmed_up = true;
            }
        }

        let (global_usage, raw_cores, physical_core_count) = source.refresh_and_read_cpus()?;

        let brand = raw_cores
            .first()
            .map(|c| c.brand.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let vendor_id = raw_cores
            .first()
            .map(|c| c.vendor_id.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let physical_cores = match physical_core_count {
            Some(count) => MetricAvailability::Available(count),
            None => MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
        };
        let logical_cores = raw_cores.len();

        let mut freq_sum: u128 = 0;
        let mut freq_count: u128 = 0;
        let mut per_core_utilization_pct = Vec::with_capacity(logical_cores);

        for (core_index, core) in raw_cores.into_iter().enumerate() {
            let frequency_mhz = if core.frequency_mhz == 0 {
                MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
            } else {
                freq_sum += u128::from(core.frequency_mhz);
                freq_count += 1;
                MetricAvailability::Available(core.frequency_mhz)
            };

            let utilization_pct = if self.warmed_up {
                clamp_percentage(f64::from(core.usage_pct))
            } else {
                MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
            };

            per_core_utilization_pct.push(CoreCpuReading {
                core_index,
                name: core.name,
                utilization_pct,
                frequency_mhz,
            });
        }

        let frequency_mhz = match freq_sum.checked_div(freq_count) {
            Some(avg) => MetricAvailability::Available(avg as u64),
            None => MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
        };

        let total_utilization_pct = if self.warmed_up {
            clamp_percentage(f64::from(global_usage))
        } else {
            MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
        };

        Ok(CpuSnapshot {
            brand,
            vendor_id,
            physical_cores,
            logical_cores,
            frequency_mhz,
            total_utilization_pct,
            per_core_utilization_pct,
        })
    }
}

fn clamp_percentage(value: f64) -> MetricAvailability<f64> {
    if value.is_finite() {
        MetricAvailability::Available(value.clamp(0.0, 100.0))
    } else {
        MetricAvailability::Unavailable(UnavailableReason::CollectorError)
    }
}
