pub mod format;
pub mod status;

use std::io;

pub use status::{write_status_snapshot, write_watch_snapshot};

use crate::alerts::ThresholdBand;
use crate::analytics::BaselinePolicy;
use crate::collectors::CollectorKind;
use crate::config::ResolvedConfig;
use crate::storage::StorageDiagnostic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    Json,
}

impl ExportFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }
}

pub fn json_escape(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\u{0008}' => escaped.push_str("\\b"),
            '\u{000C}' => escaped.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(escaped, "\\u{:04x}", c as u32);
            }
            c => escaped.push(c),
        }
    }
    escaped
}

pub fn write_doctor_report(
    out: &mut dyn io::Write,
    resolved: &ResolvedConfig,
    storage: &StorageDiagnostic,
    enabled: &[CollectorKind],
    baseline: &BaselinePolicy,
    bands: &[ThresholdBand],
    json: bool,
) -> io::Result<()> {
    if json {
        write_doctor_json(out, resolved, storage, enabled, baseline, bands)
    } else {
        write_doctor_text(out, resolved, storage, enabled, baseline, bands)
    }
}

fn write_doctor_json(
    out: &mut dyn io::Write,
    resolved: &ResolvedConfig,
    storage: &StorageDiagnostic,
    enabled: &[CollectorKind],
    baseline: &BaselinePolicy,
    bands: &[ThresholdBand],
) -> io::Result<()> {
    let config_path = json_escape(&resolved.config_path.display().to_string());
    let database_path = json_escape(&storage.database_path.display().to_string());
    let log_file_json = match &resolved.log_file_path {
        Some(path) => format!("\"{}\"", json_escape(&path.display().to_string())),
        None => "null".to_owned(),
    };
    let collectors_json: Vec<String> = enabled
        .iter()
        .map(|kind| format!("\"{}\"", json_escape(kind.as_str())))
        .collect();
    let bands_json: Vec<String> = bands
        .iter()
        .map(|band| {
            format!(
                "{{\"metric\":\"{}\",\"warning\":{},\"critical\":{},\"hysteresis\":{},\"unit\":\"{}\"}}",
                json_escape(band.metric),
                band.warning,
                band.critical,
                band.hysteresis,
                json_escape(band.unit.as_str())
            )
        })
        .collect();

    writeln!(
        out,
        "{{\"config_path\":\"{config_path}\",\"config_exists_on_disk\":{},\"effective_log_level\":\"{}\",\"log_file_path\":{log_file_json},\"storage\":{{\"database_path\":\"{database_path}\",\"parent_dir_exists\":{},\"parent_dir_writable\":{},\"retention_days\":{},\"max_db_size_mb\":{}}},\"enabled_collectors\":[{}],\"baseline\":{{\"window_samples\":{},\"min_samples\":{},\"anomaly_z_threshold\":{}}},\"alert_bands\":[{}]}}",
        resolved.config_exists_on_disk,
        json_escape(resolved.effective_log_level.as_filter_str()),
        storage.parent_dir_exists,
        storage.parent_dir_writable,
        storage.retention_days,
        storage.max_db_size_mb,
        collectors_json.join(","),
        baseline.window_samples,
        baseline.min_samples,
        baseline.anomaly_z_threshold,
        bands_json.join(",")
    )
}

fn write_doctor_text(
    out: &mut dyn io::Write,
    resolved: &ResolvedConfig,
    storage: &StorageDiagnostic,
    enabled: &[CollectorKind],
    baseline: &BaselinePolicy,
    bands: &[ThresholdBand],
) -> io::Result<()> {
    writeln!(out, "PULSE Doctor Report")?;
    writeln!(out, "-------------------")?;
    writeln!(
        out,
        "Config path:       {} ({})",
        resolved.config_path.display(),
        if resolved.config_exists_on_disk {
            "present"
        } else {
            "using defaults"
        }
    )?;
    writeln!(out, "Log level:         {}", resolved.effective_log_level)?;
    match &resolved.log_file_path {
        Some(path) => writeln!(out, "Log file:          {}", path.display())?,
        None => writeln!(out, "Log file:          <none>")?,
    }
    writeln!(
        out,
        "Database path:     {}",
        storage.database_path.display()
    )?;
    writeln!(
        out,
        "Storage parent:    exists={}, writable={}",
        storage.parent_dir_exists, storage.parent_dir_writable
    )?;
    writeln!(
        out,
        "Storage retention: {} days (max {} MB)",
        storage.retention_days, storage.max_db_size_mb
    )?;

    let collector_names: Vec<&str> = enabled.iter().map(|kind| kind.as_str()).collect();
    writeln!(out, "Collectors:        {}", collector_names.join(", "))?;
    writeln!(
        out,
        "Baseline policy:   window={} samples, min={} samples, z={:.2}",
        baseline.window_samples, baseline.min_samples, baseline.anomaly_z_threshold
    )?;
    writeln!(out, "Alert thresholds:")?;
    for band in bands {
        writeln!(
            out,
            "  - {}: warn={}, crit={}, hysteresis={} ({})",
            band.metric, band.warning, band.critical, band.hysteresis, band.unit
        )?;
    }

    Ok(())
}
