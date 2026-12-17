use crate::collectors::provider::MemoryDataSource;
use crate::domain::{MemorySnapshot, MetricAvailability, UnavailableReason};
use crate::error::CollectorError;

/// Stateless collector for physical RAM and swap/pagefile telemetry.
#[derive(Debug, Default, Clone, Copy)]
pub struct MemoryCollector;

impl MemoryCollector {
    pub fn new() -> Self {
        Self
    }

    pub fn collect<S: MemoryDataSource>(
        &mut self,
        source: &mut S,
    ) -> Result<MemorySnapshot, CollectorError> {
        let raw = source.refresh_and_read_memory()?;

        let ram_available_bytes = match raw.available_ram {
            Some(available) => MetricAvailability::Available(available),
            None => MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
        };

        let ram_utilization_pct = if raw.total_ram == 0 {
            MetricAvailability::Unavailable(UnavailableReason::NotApplicable)
        } else {
            MetricAvailability::Available(
                ((raw.used_ram as f64 / raw.total_ram as f64) * 100.0).clamp(0.0, 100.0),
            )
        };

        let swap_free_bytes = raw.total_swap.saturating_sub(raw.used_swap);
        let swap_utilization_pct = if raw.total_swap == 0 {
            MetricAvailability::Unavailable(UnavailableReason::NotApplicable)
        } else {
            MetricAvailability::Available(
                ((raw.used_swap as f64 / raw.total_swap as f64) * 100.0).clamp(0.0, 100.0),
            )
        };

        Ok(MemorySnapshot {
            ram_total_bytes: raw.total_ram,
            ram_used_bytes: raw.used_ram,
            ram_available_bytes,
            ram_utilization_pct,
            swap_total_bytes: raw.total_swap,
            swap_used_bytes: raw.used_swap,
            swap_free_bytes,
            swap_utilization_pct,
        })
    }
}
