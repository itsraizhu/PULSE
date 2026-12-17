pub mod logging;
pub mod paths;

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_filter_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    pub fn elevate(self, verbosity: u8) -> Self {
        let mut level = self;
        for _ in 0..verbosity {
            level = match level {
                Self::Error => Self::Warn,
                Self::Warn => Self::Info,
                Self::Info => Self::Debug,
                Self::Debug | Self::Trace => Self::Trace,
            };
        }
        level
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_filter_str())
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PulseConfig {
    pub collection: CollectionConfig,
    pub collectors: CollectorsConfig,
    pub storage: StorageConfig,
    pub tui: TuiConfig,
    pub logging: LoggingConfig,
    pub analytics: AnalyticsConfig,
    pub alerts: AlertsConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CollectionConfig {
    pub sampling_interval_ms: u64,
    pub persist_top_processes: usize,
}

impl Default for CollectionConfig {
    fn default() -> Self {
        Self {
            sampling_interval_ms: 2000,
            persist_top_processes: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CollectorsConfig {
    pub cpu: bool,
    pub memory: bool,
    pub disk: bool,
    pub network: bool,
    pub process: bool,
}

impl Default for CollectorsConfig {
    fn default() -> Self {
        Self {
            cpu: true,
            memory: true,
            disk: true,
            network: true,
            process: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StorageConfig {
    pub database_path: Option<PathBuf>,
    pub retention_days: u32,
    pub alert_retention_days: u32,
    pub max_db_size_mb: u64,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            database_path: None,
            retention_days: 7,
            alert_retention_days: 30,
            max_db_size_mb: 256,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TuiConfig {
    pub refresh_interval_ms: u64,
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            refresh_interval_ms: 250,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingConfig {
    pub level: LogLevel,
    pub log_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnalyticsConfig {
    pub baseline_window_samples: usize,
    pub min_baseline_samples: usize,
    pub anomaly_z_threshold: f64,
}

impl Default for AnalyticsConfig {
    fn default() -> Self {
        Self {
            baseline_window_samples: 30,
            min_baseline_samples: 15,
            anomaly_z_threshold: 3.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AlertsConfig {
    pub cooldown_secs: u64,
    pub cpu: PercentThresholdConfig,
    pub memory: PercentThresholdConfig,
    pub disk: PercentThresholdConfig,
    pub network: RateThresholdConfig,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        Self {
            cooldown_secs: 300,
            cpu: PercentThresholdConfig {
                warning_pct: 80.0,
                critical_pct: 92.0,
                hysteresis_pct: 5.0,
            },
            memory: PercentThresholdConfig {
                warning_pct: 80.0,
                critical_pct: 92.0,
                hysteresis_pct: 4.0,
            },
            disk: PercentThresholdConfig {
                warning_pct: 85.0,
                critical_pct: 95.0,
                hysteresis_pct: 2.0,
            },
            network: RateThresholdConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PercentThresholdConfig {
    pub warning_pct: f64,
    pub critical_pct: f64,
    pub hysteresis_pct: f64,
}

impl Default for PercentThresholdConfig {
    fn default() -> Self {
        Self {
            warning_pct: 80.0,
            critical_pct: 92.0,
            hysteresis_pct: 5.0,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RateThresholdConfig {
    pub warning_bytes_per_sec: u64,
    pub critical_bytes_per_sec: u64,
    pub hysteresis_bytes_per_sec: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedConfig {
    pub config: PulseConfig,
    pub config_path: PathBuf,
    pub config_exists_on_disk: bool,
    pub database_path: PathBuf,
    pub log_file_path: Option<PathBuf>,
    pub effective_log_level: LogLevel,
}

fn validation_error(
    source_path: Option<&Path>,
    field: &'static str,
    reason: impl Into<String>,
) -> ConfigError {
    ConfigError::Validation {
        path: source_path.map(Path::to_path_buf),
        field,
        reason: reason.into(),
    }
}

fn validate_percent_threshold(
    cfg: &PercentThresholdConfig,
    source_path: Option<&Path>,
    warning_field: &'static str,
    critical_field: &'static str,
    hysteresis_field: &'static str,
) -> std::result::Result<(), ConfigError> {
    if !cfg.warning_pct.is_finite() || cfg.warning_pct <= 0.0 || cfg.warning_pct >= 100.0 {
        return Err(validation_error(
            source_path,
            warning_field,
            "must be finite and strictly between 0.0 and 100.0",
        ));
    }
    if !cfg.critical_pct.is_finite() || cfg.critical_pct <= 0.0 || cfg.critical_pct > 100.0 {
        return Err(validation_error(
            source_path,
            critical_field,
            "must be finite and within (0.0, 100.0]",
        ));
    }
    if cfg.warning_pct >= cfg.critical_pct {
        return Err(validation_error(
            source_path,
            critical_field,
            format!(
                "must be strictly greater than {warning_field} ({:.1})",
                cfg.warning_pct
            ),
        ));
    }
    if !cfg.hysteresis_pct.is_finite()
        || cfg.hysteresis_pct < 0.0
        || cfg.hysteresis_pct >= cfg.warning_pct
    {
        return Err(validation_error(
            source_path,
            hysteresis_field,
            format!(
                "must be finite, >= 0.0, and less than {warning_field} ({:.1})",
                cfg.warning_pct
            ),
        ));
    }
    Ok(())
}

impl PulseConfig {
    pub fn example_toml() -> &'static str {
        include_str!("../../config/pulse.example.toml")
    }

    pub fn from_toml_str(
        contents: &str,
        source_path: Option<&Path>,
    ) -> std::result::Result<Self, ConfigError> {
        let config: Self = toml::from_str(contents).map_err(|err| ConfigError::Parse {
            path: source_path
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("<inline>")),
            message: err.to_string(),
        })?;
        config.validate(source_path)?;
        Ok(config)
    }

    pub fn load_from_path(path: &Path) -> std::result::Result<Self, ConfigError> {
        let contents = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&contents, Some(path))
    }

    pub fn validate(&self, source_path: Option<&Path>) -> std::result::Result<(), ConfigError> {
        if !(250..=300_000).contains(&self.collection.sampling_interval_ms) {
            return Err(validation_error(
                source_path,
                "collection.sampling_interval_ms",
                "must be between 250 and 300000 milliseconds",
            ));
        }

        if self.collection.persist_top_processes > 100 {
            return Err(validation_error(
                source_path,
                "collection.persist_top_processes",
                "must be between 0 and 100",
            ));
        }

        if !(self.collectors.cpu
            || self.collectors.memory
            || self.collectors.disk
            || self.collectors.network
            || self.collectors.process)
        {
            return Err(validation_error(
                source_path,
                "collectors",
                "at least one collector must be enabled",
            ));
        }

        if let Some(db_path) = &self.storage.database_path
            && db_path.as_os_str().is_empty()
        {
            return Err(validation_error(
                source_path,
                "storage.database_path",
                "must not be empty when specified",
            ));
        }

        if !(1..=3650).contains(&self.storage.retention_days) {
            return Err(validation_error(
                source_path,
                "storage.retention_days",
                "must be between 1 and 3650 days",
            ));
        }

        if !(1..=3650).contains(&self.storage.alert_retention_days) {
            return Err(validation_error(
                source_path,
                "storage.alert_retention_days",
                "must be between 1 and 3650 days",
            ));
        }

        if !(16..=1_048_576).contains(&self.storage.max_db_size_mb) {
            return Err(validation_error(
                source_path,
                "storage.max_db_size_mb",
                "must be between 16 and 1048576 MB",
            ));
        }

        if !(50..=5000).contains(&self.tui.refresh_interval_ms) {
            return Err(validation_error(
                source_path,
                "tui.refresh_interval_ms",
                "must be between 50 and 5000 milliseconds",
            ));
        }

        if let Some(log_path) = &self.logging.log_file
            && log_path.as_os_str().is_empty()
        {
            return Err(validation_error(
                source_path,
                "logging.log_file",
                "must not be empty when specified",
            ));
        }

        if !(5..=10_000).contains(&self.analytics.baseline_window_samples) {
            return Err(validation_error(
                source_path,
                "analytics.baseline_window_samples",
                "must be between 5 and 10000 samples",
            ));
        }

        if self.analytics.min_baseline_samples < 3
            || self.analytics.min_baseline_samples > self.analytics.baseline_window_samples
        {
            return Err(validation_error(
                source_path,
                "analytics.min_baseline_samples",
                format!(
                    "must be between 3 and analytics.baseline_window_samples ({})",
                    self.analytics.baseline_window_samples
                ),
            ));
        }

        if !self.analytics.anomaly_z_threshold.is_finite()
            || !(0.5..=20.0).contains(&self.analytics.anomaly_z_threshold)
        {
            return Err(validation_error(
                source_path,
                "analytics.anomaly_z_threshold",
                "must be finite and between 0.5 and 20.0",
            ));
        }

        if self.alerts.cooldown_secs > 86_400 {
            return Err(validation_error(
                source_path,
                "alerts.cooldown_secs",
                "must be between 0 and 86400 seconds",
            ));
        }

        validate_percent_threshold(
            &self.alerts.cpu,
            source_path,
            "alerts.cpu.warning_pct",
            "alerts.cpu.critical_pct",
            "alerts.cpu.hysteresis_pct",
        )?;
        validate_percent_threshold(
            &self.alerts.memory,
            source_path,
            "alerts.memory.warning_pct",
            "alerts.memory.critical_pct",
            "alerts.memory.hysteresis_pct",
        )?;
        validate_percent_threshold(
            &self.alerts.disk,
            source_path,
            "alerts.disk.warning_pct",
            "alerts.disk.critical_pct",
            "alerts.disk.hysteresis_pct",
        )?;

        let net = &self.alerts.network;
        if net.warning_bytes_per_sec == 0 && net.critical_bytes_per_sec == 0 {
            if net.hysteresis_bytes_per_sec > 0 {
                return Err(validation_error(
                    source_path,
                    "alerts.network.hysteresis_bytes_per_sec",
                    "must be 0 when network alerts are disabled",
                ));
            }
        } else {
            if net.warning_bytes_per_sec == 0 {
                return Err(validation_error(
                    source_path,
                    "alerts.network.warning_bytes_per_sec",
                    "must be > 0 when alerts.network.critical_bytes_per_sec is set",
                ));
            }
            if net.critical_bytes_per_sec <= net.warning_bytes_per_sec {
                return Err(validation_error(
                    source_path,
                    "alerts.network.critical_bytes_per_sec",
                    "must be strictly greater than alerts.network.warning_bytes_per_sec",
                ));
            }
            if net.hysteresis_bytes_per_sec >= net.warning_bytes_per_sec {
                return Err(validation_error(
                    source_path,
                    "alerts.network.hysteresis_bytes_per_sec",
                    "must be less than alerts.network.warning_bytes_per_sec",
                ));
            }
        }

        Ok(())
    }

    pub fn load_resolved(
        explicit_config: Option<&Path>,
        explicit_db: Option<&Path>,
        verbosity: u8,
    ) -> std::result::Result<ResolvedConfig, ConfigError> {
        let defaults = paths::resolve_default_paths();

        let (config, config_path, config_exists_on_disk) = match explicit_config {
            Some(path) => (Self::load_from_path(path)?, path.to_path_buf(), true),
            None => {
                let default_path = defaults.config_file;
                if default_path.exists() {
                    let loaded = Self::load_from_path(&default_path)?;
                    (loaded, default_path, true)
                } else {
                    let cfg = Self::default();
                    cfg.validate(None)?;
                    (cfg, default_path, false)
                }
            }
        };

        let database_path = explicit_db
            .map(Path::to_path_buf)
            .or_else(|| config.storage.database_path.clone())
            .unwrap_or(defaults.database_file);

        let log_file_path = config.logging.log_file.clone();
        let effective_log_level = config.logging.level.elevate(verbosity);

        Ok(ResolvedConfig {
            config,
            config_path,
            config_exists_on_disk,
            database_path,
            log_file_path,
            effective_log_level,
        })
    }

    pub fn write_default_config(
        target_path: &Path,
        force: bool,
    ) -> std::result::Result<(), ConfigError> {
        if target_path.exists() && !force {
            return Err(ConfigError::AlreadyExists {
                path: target_path.to_path_buf(),
            });
        }

        if let Some(parent) = target_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| ConfigError::WriteIo {
                path: target_path.to_path_buf(),
                source,
            })?;
        }

        std::fs::write(target_path, Self::example_toml()).map_err(|source| ConfigError::WriteIo {
            path: target_path.to_path_buf(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_toml_matches_default_config() {
        let parsed = PulseConfig::from_toml_str(PulseConfig::example_toml(), None)
            .expect("example TOML should parse and validate");
        assert_eq!(parsed, PulseConfig::default());
    }

    #[test]
    fn rejects_unknown_fields() {
        let err = PulseConfig::from_toml_str(
            "[collection]\nsampling_interval_ms = 2000\nunknown_key = true\n",
            None,
        )
        .expect_err("unknown field should be rejected");
        assert!(matches!(err, ConfigError::Parse { .. }));
    }

    #[test]
    fn validates_sampling_interval_bounds() {
        let mut cfg = PulseConfig::default();
        cfg.collection.sampling_interval_ms = 100;
        let err = cfg.validate(None).expect_err("interval < 250 should fail");
        assert!(matches!(
            err,
            ConfigError::Validation {
                field: "collection.sampling_interval_ms",
                ..
            }
        ));
    }

    #[test]
    fn validates_threshold_ordering() {
        let mut cfg = PulseConfig::default();
        cfg.alerts.cpu.warning_pct = 95.0;
        cfg.alerts.cpu.critical_pct = 90.0;
        let err = cfg
            .validate(None)
            .expect_err("warning >= critical should fail");
        assert!(matches!(
            err,
            ConfigError::Validation {
                field: "alerts.cpu.critical_pct",
                ..
            }
        ));
    }

    #[test]
    fn validates_min_baseline_not_exceeding_window() {
        let mut cfg = PulseConfig::default();
        cfg.analytics.baseline_window_samples = 10;
        cfg.analytics.min_baseline_samples = 12;
        let err = cfg
            .validate(None)
            .expect_err("min_baseline_samples > baseline_window_samples should fail");
        assert!(matches!(
            err,
            ConfigError::Validation {
                field: "analytics.min_baseline_samples",
                ..
            }
        ));
    }

    #[test]
    fn validates_at_least_one_collector_enabled() {
        let cfg = PulseConfig {
            collectors: CollectorsConfig {
                cpu: false,
                memory: false,
                disk: false,
                network: false,
                process: false,
            },
            ..PulseConfig::default()
        };
        let err = cfg
            .validate(None)
            .expect_err("all collectors disabled should fail");
        assert!(matches!(
            err,
            ConfigError::Validation {
                field: "collectors",
                ..
            }
        ));
    }

    #[test]
    fn elevates_log_level_with_verbosity() {
        assert_eq!(LogLevel::Info.elevate(0), LogLevel::Info);
        assert_eq!(LogLevel::Info.elevate(1), LogLevel::Debug);
        assert_eq!(LogLevel::Info.elevate(2), LogLevel::Trace);
        assert_eq!(LogLevel::Info.elevate(5), LogLevel::Trace);
        assert_eq!(LogLevel::Error.elevate(2), LogLevel::Info);
    }
}
