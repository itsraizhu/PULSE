use crate::config::AnalyticsConfig;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BaselinePolicy {
    pub window_samples: usize,
    pub min_samples: usize,
    pub anomaly_z_threshold: f64,
}

pub fn policy_from_config(cfg: &AnalyticsConfig) -> BaselinePolicy {
    BaselinePolicy {
        window_samples: cfg.baseline_window_samples,
        min_samples: cfg.min_baseline_samples,
        anomaly_z_threshold: cfg.anomaly_z_threshold,
    }
}
