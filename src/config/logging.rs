use std::fs::OpenOptions;
use std::sync::Mutex;

use tracing_subscriber::EnvFilter;

use crate::error::{PulseError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    Cli,
    Tui,
}

fn build_env_filter(resolved: &super::ResolvedConfig) -> Result<EnvFilter> {
    let directive = std::env::var("PULSE_LOG")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("RUST_LOG")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| resolved.effective_log_level.as_filter_str().to_owned());

    EnvFilter::try_new(directive).map_err(|err| PulseError::Logging(err.to_string()))
}

pub fn init_logging(resolved: &super::ResolvedConfig, mode: RuntimeMode) -> Result<()> {
    let filter = build_env_filter(resolved)?;

    match mode {
        RuntimeMode::Cli => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(std::io::stderr)
                .with_target(false)
                .try_init();
        }
        RuntimeMode::Tui => {
            if let Some(path) = &resolved.log_file_path {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|err| {
                        PulseError::Logging(format!(
                            "failed to create log directory '{}': {err}",
                            parent.display()
                        ))
                    })?;
                }
                let file = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                    .map_err(|err| {
                        PulseError::Logging(format!(
                            "failed to open log file '{}': {err}",
                            path.display()
                        ))
                    })?;
                let _ = tracing_subscriber::fmt()
                    .with_env_filter(filter)
                    .with_ansi(false)
                    .with_writer(Mutex::new(file))
                    .try_init();
            } else {
                let _ = tracing_subscriber::fmt()
                    .with_env_filter(filter)
                    .with_ansi(false)
                    .with_writer(std::io::sink)
                    .try_init();
            }
        }
    }

    Ok(())
}
