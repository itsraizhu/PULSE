use std::path::{Path, PathBuf};

fn format_validation_error(path: Option<&Path>, field: &str, reason: &str) -> String {
    match path {
        Some(p) => format!(
            "invalid configuration in '{}' for field `{field}`: {reason}\n  hint: run `pulse config init` to inspect valid defaults",
            p.display()
        ),
        None => format!(
            "invalid configuration for field `{field}`: {reason}\n  hint: run `pulse config init` to inspect valid defaults"
        ),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("failed to read configuration file '{}': {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to write configuration file '{}': {source}", path.display())]
    WriteIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "configuration file '{}' already exists (pass --force to overwrite)",
        path.display()
    )]
    AlreadyExists { path: PathBuf },

    #[error(
        "invalid TOML in '{}': {message}\n  hint: run `pulse config init` to generate a valid configuration file",
        path.display()
    )]
    Parse { path: PathBuf, message: String },

    #[error("{}", format_validation_error(path.as_deref(), field, reason))]
    Validation {
        path: Option<PathBuf>,
        field: &'static str,
        reason: String,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum CollectorError {
    #[error("failed to initialize {collector} collector backend: {message}")]
    BackendInit {
        collector: &'static str,
        message: String,
    },

    #[error("failed to refresh {collector} collector: {message}")]
    RefreshFailed {
        collector: &'static str,
        message: String,
    },

    #[error("{collector} collector unsupported: {detail}")]
    Unsupported {
        collector: &'static str,
        detail: String,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum PulseError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error("logging initialization failed: {0}")]
    Logging(String),

    #[error(transparent)]
    Collector(#[from] CollectorError),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, PulseError>;
