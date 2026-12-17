use crate::config::AlertsConfig;
use crate::domain::MetricUnit;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThresholdBand {
    pub metric: &'static str,
    pub warning: f64,
    pub critical: f64,
    pub hysteresis: f64,
    pub unit: MetricUnit,
}

pub fn configured_bands(cfg: &AlertsConfig) -> Vec<ThresholdBand> {
    let mut bands = vec![
        ThresholdBand {
            metric: "cpu",
            warning: cfg.cpu.warning_pct,
            critical: cfg.cpu.critical_pct,
            hysteresis: cfg.cpu.hysteresis_pct,
            unit: MetricUnit::Percent,
        },
        ThresholdBand {
            metric: "memory",
            warning: cfg.memory.warning_pct,
            critical: cfg.memory.critical_pct,
            hysteresis: cfg.memory.hysteresis_pct,
            unit: MetricUnit::Percent,
        },
        ThresholdBand {
            metric: "disk",
            warning: cfg.disk.warning_pct,
            critical: cfg.disk.critical_pct,
            hysteresis: cfg.disk.hysteresis_pct,
            unit: MetricUnit::Percent,
        },
    ];

    if cfg.network.warning_bytes_per_sec > 0 || cfg.network.critical_bytes_per_sec > 0 {
        bands.push(ThresholdBand {
            metric: "network",
            warning: cfg.network.warning_bytes_per_sec as f64,
            critical: cfg.network.critical_bytes_per_sec as f64,
            hysteresis: cfg.network.hysteresis_bytes_per_sec as f64,
            unit: MetricUnit::BytesPerSecond,
        });
    }

    bands
}
