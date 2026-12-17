use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::alerts;
use crate::analytics;
use crate::cli::{Cli, Command, ConfigCommand};
use crate::collectors::provider::SysinfoBackend;
use crate::collectors::{self, SamplingEngine};
use crate::config::PulseConfig;
use crate::config::logging::{RuntimeMode, init_logging};
use crate::config::paths::resolve_default_paths;
use crate::error::ConfigError;
use crate::output::{self, ExportFormat};
use crate::storage;
use crate::tui::{self, TuiRuntimeOptions};

/// Execute a parsed CLI invocation, writing user-facing output to `stdout`.
pub fn execute(cli: Cli, stdout: &mut dyn Write) -> anyhow::Result<()> {
    // Handle `pulse config init` before loading/validating any existing config so it can
    // always be used to create or repair a broken configuration file.
    if let Some(Command::Config {
        action: ConfigCommand::Init { output, force },
    }) = cli.command
    {
        let target = output
            .or(cli.config)
            .unwrap_or_else(|| resolve_default_paths().config_file);

        PulseConfig::write_default_config(&target, force)
            .with_context(|| format!("failed to initialize config at '{}'", target.display()))?;

        writeln!(
            stdout,
            "Wrote default configuration to {}",
            target.display()
        )?;
        return Ok(());
    }

    let resolved =
        PulseConfig::load_resolved(cli.config.as_deref(), cli.db.as_deref(), cli.verbose)?;

    let mode = if cli.command.is_none() {
        RuntimeMode::Tui
    } else {
        RuntimeMode::Cli
    };

    init_logging(&resolved, mode)?;

    tracing::debug!(
        config_path = %resolved.config_path.display(),
        config_exists = resolved.config_exists_on_disk,
        database_path = %resolved.database_path.display(),
        log_level = %resolved.effective_log_level,
        "configuration loaded"
    );

    match cli.command {
        None => {
            let opts = TuiRuntimeOptions {
                refresh_interval_ms: resolved.config.tui.refresh_interval_ms,
                sampling_interval_ms: resolved.config.collection.sampling_interval_ms,
            };
            tracing::info!(
                refresh_interval_ms = opts.refresh_interval_ms,
                sampling_interval_ms = opts.sampling_interval_ms,
                "launching TUI foundation placeholder"
            );
            writeln!(stdout, "{}", tui::foundation_banner(opts))?;
        }
        Some(Command::Config { action }) => match action {
            ConfigCommand::Init { .. } => unreachable!("handled prior to config load"),
            ConfigCommand::Check => {
                let enabled = collectors::enabled_collectors(&resolved.config.collectors);
                let baseline = analytics::policy_from_config(&resolved.config.analytics);
                let bands = alerts::configured_bands(&resolved.config.alerts);
                let source = if resolved.config_exists_on_disk {
                    resolved.config_path.display().to_string()
                } else {
                    format!(
                        "built-in defaults ({} not found)",
                        resolved.config_path.display()
                    )
                };
                writeln!(stdout, "Configuration valid: {source}")?;
                writeln!(
                    stdout,
                    "Sampling: {} ms | TUI refresh: {} ms | Retention: {}d (max {} MiB)",
                    resolved.config.collection.sampling_interval_ms,
                    resolved.config.tui.refresh_interval_ms,
                    resolved.config.storage.retention_days,
                    resolved.config.storage.max_db_size_mb
                )?;
                writeln!(
                    stdout,
                    "Enabled collectors: {} | Baseline window: {}/{} samples | Alert bands: {}",
                    enabled.len(),
                    baseline.min_samples,
                    baseline.window_samples,
                    bands.len()
                )?;
            }
            ConfigCommand::Path => {
                let defaults = resolve_default_paths();
                writeln!(stdout, "config:   {}", resolved.config_path.display())?;
                writeln!(stdout, "database: {}", resolved.database_path.display())?;
                let log_display = resolved
                    .log_file_path
                    .as_ref()
                    .unwrap_or(&defaults.log_file);
                writeln!(stdout, "log:      {}", log_display.display())?;
            }
        },
        Some(Command::Doctor { json }) => {
            let storage_diag = storage::inspect_storage_target(&resolved);
            let enabled = collectors::enabled_collectors(&resolved.config.collectors);
            let baseline = analytics::policy_from_config(&resolved.config.analytics);
            let bands = alerts::configured_bands(&resolved.config.alerts);
            tracing::info!(
                json,
                enabled_collectors = enabled.len(),
                "running doctor diagnostics"
            );
            output::write_doctor_report(
                stdout,
                &resolved,
                &storage_diag,
                &enabled,
                &baseline,
                &bands,
                json,
            )?;
        }
        Some(Command::Status { json, top, sort }) => {
            tracing::info!(json, top, ?sort, "running one-shot status collection");
            let mut engine = SamplingEngine::new(resolved.config.collectors.clone(), sort.into())?;
            let snapshot = engine.sample_one_shot(Duration::from_millis(250));
            output::write_status_snapshot(stdout, &snapshot, top, json)?;
        }
        Some(Command::Watch {
            interval_ms,
            count,
            top,
            sort,
            json,
        }) => {
            if let Some(ms) = interval_ms
                && !(200..=60_000).contains(&ms)
            {
                return Err(ConfigError::Validation {
                    path: None,
                    field: "--interval-ms",
                    reason: format!("must be between 200 and 60000 ms, got {ms}"),
                }
                .into());
            }

            if matches!(count, Some(0)) {
                return Err(ConfigError::Validation {
                    path: None,
                    field: "--count",
                    reason: "must be at least 1".to_owned(),
                }
                .into());
            }

            let effective_ms =
                interval_ms.unwrap_or(resolved.config.collection.sampling_interval_ms);
            let interval = Duration::from_millis(effective_ms);

            tracing::info!(
                interval_ms = effective_ms,
                count = ?count,
                top,
                ?sort,
                json,
                "starting pulse watch loop"
            );

            let shutdown = Arc::new(AtomicBool::new(false));
            let shutdown_flag = Arc::clone(&shutdown);
            match ctrlc::set_handler(move || {
                shutdown_flag.store(true, Ordering::SeqCst);
            }) {
                Ok(()) | Err(ctrlc::Error::MultipleHandlers) => {}
                Err(err) => {
                    tracing::warn!(error = %err, "failed to install Ctrl+C handler");
                }
            }

            let mut engine = SamplingEngine::new(resolved.config.collectors.clone(), sort.into())?;

            // Baseline tick to prime CPU and counter-rate deltas.
            let _baseline = engine.sample_tick();

            let warmup = interval
                .min(Duration::from_millis(250))
                .max(SysinfoBackend::minimum_cpu_update_interval());
            if !sleep_interruptible(warmup, &shutdown) {
                emit_watch_interrupt();
                return Ok(());
            }

            let mut emitted: u64 = 0;
            let mut next_deadline = Instant::now() + interval;

            loop {
                if shutdown.load(Ordering::SeqCst) {
                    emit_watch_interrupt();
                    break;
                }

                let snapshot = engine.sample_tick();
                output::write_watch_snapshot(stdout, &snapshot, top, json)?;
                emitted += 1;

                if let Some(limit) = count
                    && emitted >= limit
                {
                    break;
                }

                let now = Instant::now();
                if next_deadline <= now {
                    let behind = now.saturating_duration_since(next_deadline);
                    let skips = (behind.as_nanos() / interval.as_nanos().max(1)) + 1;
                    let skips_u32 = u32::try_from(skips).unwrap_or(u32::MAX);
                    next_deadline += interval.saturating_mul(skips_u32);
                }

                if !sleep_until_interruptible(next_deadline, &shutdown) {
                    emit_watch_interrupt();
                    break;
                }
                next_deadline += interval;
            }
        }
        Some(Command::History {
            last,
            from,
            to,
            metric,
            scope,
            json,
        }) => {
            tracing::info!(
                %last,
                from = from.as_deref().unwrap_or(""),
                to = to.as_deref().unwrap_or(""),
                metric = metric.as_deref().unwrap_or(""),
                scope = scope.as_deref().unwrap_or(""),
                json,
                "history command invoked (Phase 4 SQLite queries pending)"
            );
            writeln!(
                stdout,
                "PULSE history (last={last}, json={json}) is wired in Phase 1; SQLite historical summaries will be enabled in Phase 4."
            )?;
        }
        Some(Command::Export {
            format,
            output: output_path,
            last,
            from,
            to,
        }) => {
            let fmt: ExportFormat = format.into();
            tracing::info!(
                format = fmt.as_str(),
                output = %output_path.display(),
                %last,
                from = from.as_deref().unwrap_or(""),
                to = to.as_deref().unwrap_or(""),
                "export command invoked (Phase 4 exporter pending)"
            );
            writeln!(
                stdout,
                "PULSE export (format={}, output={}, last={last}) is wired in Phase 1; CSV/JSON export will be enabled in Phase 4.",
                fmt.as_str(),
                output_path.display()
            )?;
        }
    }

    Ok(())
}

fn emit_watch_interrupt() {
    tracing::info!("Stopping pulse watch (interrupt received).");
    let _ = writeln!(
        std::io::stderr(),
        "Stopping pulse watch (interrupt received)."
    );
}

fn sleep_interruptible(duration: Duration, shutdown: &AtomicBool) -> bool {
    sleep_until_interruptible(Instant::now() + duration, shutdown)
}

fn sleep_until_interruptible(deadline: Instant, shutdown: &AtomicBool) -> bool {
    const SLICE: Duration = Duration::from_millis(50);
    loop {
        if shutdown.load(Ordering::SeqCst) {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(remaining.min(SLICE));
    }
}
