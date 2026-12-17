use std::collections::HashSet;
use std::time::Duration;

use crate::collectors::provider::NetworkDataSource;
use crate::domain::{
    CounterRateTracker, MetricAvailability, NetworkInterfaceSnapshot, NetworkSnapshot,
    UnavailableReason,
};
use crate::error::CollectorError;

/// Stateful network collector computing per-interface and aggregate RX/TX rates.
#[derive(Debug, Default)]
pub struct NetworkCollector {
    rx_tracker: CounterRateTracker<String>,
    tx_tracker: CounterRateTracker<String>,
}

impl NetworkCollector {
    pub fn new() -> Self {
        Self {
            rx_tracker: CounterRateTracker::new(),
            tx_tracker: CounterRateTracker::new(),
        }
    }

    pub fn collect<S: NetworkDataSource>(
        &mut self,
        source: &mut S,
        elapsed: Option<Duration>,
    ) -> Result<NetworkSnapshot, CollectorError> {
        let raw_networks = source.refresh_and_read_networks()?;
        let mut active_ifaces = HashSet::with_capacity(raw_networks.len());
        let mut interfaces = Vec::with_capacity(raw_networks.len());

        for net in raw_networks {
            active_ifaces.insert(net.name.clone());
            let download_rate_bytes_per_sec =
                self.rx_tracker
                    .observe(net.name.clone(), net.total_received, elapsed);
            let upload_rate_bytes_per_sec =
                self.tx_tracker
                    .observe(net.name.clone(), net.total_transmitted, elapsed);

            interfaces.push(NetworkInterfaceSnapshot {
                name: net.name,
                received_bytes_total: net.total_received,
                transmitted_bytes_total: net.total_transmitted,
                download_rate_bytes_per_sec,
                upload_rate_bytes_per_sec,
            });
        }

        self.rx_tracker
            .retain_keys(|iface| active_ifaces.contains(iface));
        self.tx_tracker
            .retain_keys(|iface| active_ifaces.contains(iface));

        interfaces.sort_by(|a, b| a.name.cmp(&b.name));

        let total_rx_rate_bytes_per_sec = if interfaces.is_empty() {
            MetricAvailability::Available(0.0)
        } else {
            aggregate_rates(interfaces.iter().map(|i| i.download_rate_bytes_per_sec))
        };

        let total_tx_rate_bytes_per_sec = if interfaces.is_empty() {
            MetricAvailability::Available(0.0)
        } else {
            aggregate_rates(interfaces.iter().map(|i| i.upload_rate_bytes_per_sec))
        };

        Ok(NetworkSnapshot {
            interfaces,
            total_rx_rate_bytes_per_sec,
            total_tx_rate_bytes_per_sec,
        })
    }
}

fn aggregate_rates<I>(rates: I) -> MetricAvailability<f64>
where
    I: IntoIterator<Item = MetricAvailability<f64>>,
{
    let mut any_available = false;
    let mut any_counter_reset = false;
    let mut sum = 0.0_f64;

    for rate in rates {
        match rate {
            MetricAvailability::Available(value) => {
                any_available = true;
                sum += value;
            }
            MetricAvailability::Unavailable(UnavailableReason::CounterReset) => {
                any_counter_reset = true;
            }
            MetricAvailability::Unavailable(_) => {}
        }
    }

    if any_available {
        MetricAvailability::Available(sum)
    } else if any_counter_reset {
        MetricAvailability::Unavailable(UnavailableReason::CounterReset)
    } else {
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    }
}
