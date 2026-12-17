use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pulse::config::{LogLevel, PulseConfig};
use pulse::error::ConfigError;

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir_name = format!("pulse-config-test-{}-{}-{id}", std::process::id(), label);
        let path = std::env::temp_dir().join(dir_name);
        if path.exists() {
            let _ = fs::remove_dir_all(&path);
        }
        fs::create_dir_all(&path).expect("failed to create temporary test directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write_file(&self, name: &str, contents: &str) -> PathBuf {
        let file_path = self.path.join(name);
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent).expect("failed to create parent directory");
        }
        fs::write(&file_path, contents).expect("failed to write test file");
        file_path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn load_valid_custom_toml_from_disk_and_resolved() {
    let dir = TestDir::new("valid-custom");
    let custom_db = dir.path().join("data").join("custom.sqlite");
    let custom_log = dir.path().join("logs").join("pulse.log");
    let toml_body = format!(
        r#"
[collection]
sampling_interval_ms = 1000
persist_top_processes = 15

[collectors]
cpu = true
memory = true
disk = false
network = false
process = true

[storage]
database_path = '{}'
retention_days = 14
alert_retention_days = 60
max_db_size_mb = 512

[tui]
refresh_interval_ms = 500

[logging]
level = "warn"
log_file = '{}'

[analytics]
baseline_window_samples = 40
min_baseline_samples = 10
anomaly_z_threshold = 2.5

[alerts]
cooldown_secs = 120

[alerts.cpu]
warning_pct = 75.0
critical_pct = 90.0
hysteresis_pct = 5.0
"#,
        custom_db.display(),
        custom_log.display()
    );

    let config_path = dir.write_file("pulse.toml", &toml_body);

    let loaded = PulseConfig::load_from_path(&config_path).expect("valid TOML should load");
    assert_eq!(loaded.collection.sampling_interval_ms, 1000);
    assert_eq!(loaded.collection.persist_top_processes, 15);
    assert!(!loaded.collectors.disk);
    assert!(!loaded.collectors.network);
    assert_eq!(
        loaded.storage.database_path.as_deref(),
        Some(custom_db.as_path())
    );
    assert_eq!(loaded.storage.retention_days, 14);
    assert_eq!(loaded.storage.alert_retention_days, 60);
    assert_eq!(loaded.storage.max_db_size_mb, 512);
    assert_eq!(loaded.tui.refresh_interval_ms, 500);
    assert_eq!(loaded.logging.level, LogLevel::Warn);
    assert_eq!(
        loaded.logging.log_file.as_deref(),
        Some(custom_log.as_path())
    );
    assert_eq!(loaded.analytics.baseline_window_samples, 40);
    assert_eq!(loaded.analytics.min_baseline_samples, 10);
    assert_eq!(loaded.analytics.anomaly_z_threshold, 2.5);
    assert_eq!(loaded.alerts.cooldown_secs, 120);
    assert_eq!(loaded.alerts.cpu.warning_pct, 75.0);
    assert_eq!(loaded.alerts.cpu.critical_pct, 90.0);

    let resolved = PulseConfig::load_resolved(Some(&config_path), None, 2)
        .expect("resolved config should load");
    assert_eq!(resolved.config, loaded);
    assert_eq!(resolved.config_path, config_path);
    assert!(resolved.config_exists_on_disk);
    assert_eq!(resolved.database_path, custom_db);
    assert_eq!(
        resolved.log_file_path.as_deref(),
        Some(custom_log.as_path())
    );
    assert_eq!(resolved.effective_log_level, LogLevel::Debug);

    let override_db = dir.path().join("override.sqlite");
    let resolved_override = PulseConfig::load_resolved(Some(&config_path), Some(&override_db), 0)
        .expect("resolved config with db override should load");
    assert_eq!(resolved_override.database_path, override_db);
    assert_eq!(resolved_override.effective_log_level, LogLevel::Warn);
}

#[test]
fn malformed_toml_returns_parse_error_with_path_and_hint() {
    let dir = TestDir::new("malformed-toml");
    let config_path = dir.write_file("broken.toml", "[collection\nsampling_interval_ms = 2000\n");

    let err = PulseConfig::load_from_path(&config_path)
        .expect_err("malformed TOML syntax must return an error");
    assert!(
        matches!(err, ConfigError::Parse { ref path, .. } if path == &config_path),
        "expected ConfigError::Parse for {}, got: {err:?}",
        config_path.display()
    );

    let rendered = err.to_string();
    let expected_path = config_path.display().to_string();
    assert!(
        rendered.contains(&expected_path),
        "expected error message to include file path '{expected_path}', got: {rendered}"
    );
    assert!(
        rendered.contains("pulse config init"),
        "expected error message to include `pulse config init` hint, got: {rendered}"
    );
}

#[test]
fn unknown_toml_field_is_rejected_with_clear_error() {
    let dir = TestDir::new("unknown-field");
    let config_path = dir.write_file(
        "unknown.toml",
        "[collection]\nsampling_interval_ms = 2000\nnonexistent_option = 42\n",
    );

    let err =
        PulseConfig::load_from_path(&config_path).expect_err("unknown TOML field must be rejected");
    assert!(
        matches!(err, ConfigError::Parse { ref path, .. } if path == &config_path),
        "expected ConfigError::Parse for unknown field, got: {err:?}"
    );

    let rendered = err.to_string();
    assert!(
        rendered.contains("nonexistent_option"),
        "expected error message to name the unknown field, got: {rendered}"
    );
    assert!(
        rendered.contains("unknown field"),
        "expected error message to explain unknown field rejection, got: {rendered}"
    );
    assert!(
        rendered.contains(&config_path.display().to_string()),
        "expected error message to include file path, got: {rendered}"
    );
}

#[test]
fn out_of_range_and_cross_field_configs_return_validation_errors() {
    let dir = TestDir::new("validation-errors");

    let cases = [
        (
            "low_interval.toml",
            "[collection]\nsampling_interval_ms = 50\n",
            "collection.sampling_interval_ms",
        ),
        (
            "bad_thresholds.toml",
            "[alerts.cpu]\nwarning_pct = 92.0\ncritical_pct = 92.0\nhysteresis_pct = 5.0\n",
            "alerts.cpu.critical_pct",
        ),
        (
            "bad_baseline.toml",
            "[analytics]\nbaseline_window_samples = 10\nmin_baseline_samples = 15\n",
            "analytics.min_baseline_samples",
        ),
    ];

    for (filename, content, expected_field) in cases {
        let config_path = dir.write_file(filename, content);
        let err = PulseConfig::load_from_path(&config_path)
            .expect_err(&format!("{filename} must fail validation"));

        match &err {
            ConfigError::Validation { path, field, .. } => {
                assert_eq!(
                    path.as_deref(),
                    Some(config_path.as_path()),
                    "unexpected validation error path for {filename}"
                );
                assert_eq!(
                    *field, expected_field,
                    "unexpected validation error field for {filename}"
                );
            }
            other => panic!("expected ConfigError::Validation for {filename}, got: {other:?}"),
        }

        let rendered = err.to_string();
        assert!(
            rendered.contains(expected_field),
            "expected Display message to include field '{expected_field}', got: {rendered}"
        );
        assert!(
            rendered.contains(&config_path.display().to_string()),
            "expected Display message to include path '{}', got: {rendered}",
            config_path.display()
        );
    }
}

#[test]
fn write_default_config_creates_dirs_guards_overwrite_and_roundtrips() {
    let dir = TestDir::new("write-default");
    let target = dir.path().join("nested").join("config").join("pulse.toml");

    PulseConfig::write_default_config(&target, false)
        .expect("writing default config to new nested path should succeed");
    assert!(target.exists(), "default config file should exist on disk");

    let parsed = PulseConfig::load_from_path(&target)
        .expect("written default config must parse and validate cleanly");
    assert_eq!(parsed, PulseConfig::default());

    let already_exists = PulseConfig::write_default_config(&target, false)
        .expect_err("writing without force to existing file must return AlreadyExists");
    assert!(
        matches!(already_exists, ConfigError::AlreadyExists { ref path } if path == &target),
        "expected ConfigError::AlreadyExists for {}, got: {already_exists:?}",
        target.display()
    );

    fs::write(&target, "corrupted = [unclosed").expect("failed to overwrite with sentinel");
    PulseConfig::write_default_config(&target, true)
        .expect("writing with force=true should overwrite existing file");

    let reparsed = PulseConfig::load_from_path(&target)
        .expect("overwritten default config must parse and validate cleanly");
    assert_eq!(reparsed, PulseConfig::default());
}
