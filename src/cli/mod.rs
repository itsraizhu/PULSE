use std::path::PathBuf;

use clap::{ArgAction, Parser, Subcommand, ValueEnum};

use crate::output::ExportFormat;

/// Command-line interface for PULSE — System Resource Intelligence.
#[derive(Debug, Parser)]
#[command(
    name = "pulse",
    version,
    about = "PULSE — System Resource Intelligence",
    long_about = None
)]
pub struct Cli {
    /// Path to a TOML configuration file (overrides default OS location and PULSE_CONFIG)
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,

    /// Path to the local SQLite database file (overrides config and PULSE_DB_PATH)
    #[arg(long, value_name = "PATH", global = true)]
    pub db: Option<PathBuf>,

    /// Increase logging verbosity (-v for debug, -vv for trace)
    #[arg(short, long, action = ArgAction::Count, global = true)]
    pub verbose: u8,

    /// Subcommand to execute (defaults to launching the live TUI)
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Display a one-shot summary of current system metrics
    Status {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,

        /// Number of top processes to display
        #[arg(long, default_value_t = 10)]
        top: usize,

        /// Sort order for the process list
        #[arg(long, value_enum, default_value_t = CliProcessSort::Cpu)]
        sort: CliProcessSort,
    },

    /// Collect and stream system metrics in headless mode
    Watch {
        /// Override sampling interval in milliseconds (200..=60000)
        #[arg(long, value_name = "MS")]
        interval_ms: Option<u64>,

        /// Stop after emitting N snapshots (omit to run until interrupted)
        #[arg(long, value_name = "N")]
        count: Option<u64>,

        /// Number of top processes to display per tick
        #[arg(long, default_value_t = 10)]
        top: usize,

        /// Sort order for the process list
        #[arg(long, value_enum, default_value_t = CliProcessSort::Cpu)]
        sort: CliProcessSort,

        /// Output compact NDJSON (one JSON object per line)
        #[arg(long)]
        json: bool,
    },

    /// Compute historical summaries over locally persisted samples
    History {
        /// Relative lookback window (e.g., 15m, 1h, 24h, 7d)
        #[arg(long, default_value = "1h")]
        last: String,

        /// Explicit RFC 3339 UTC start timestamp
        #[arg(long)]
        from: Option<String>,

        /// Explicit RFC 3339 UTC end timestamp
        #[arg(long)]
        to: Option<String>,

        /// Filter by canonical metric name (e.g., cpu.total.utilization)
        #[arg(long)]
        metric: Option<String>,

        /// Filter by scope identifier (e.g., system, core:0, C:\)
        #[arg(long)]
        scope: Option<String>,

        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },

    /// Export persisted historical samples to CSV or JSON
    Export {
        /// Output serialization format
        #[arg(long, value_enum, default_value_t = CliExportFormat::Csv)]
        format: CliExportFormat,

        /// Destination file path
        #[arg(short, long, value_name = "PATH")]
        output: PathBuf,

        /// Relative lookback window (e.g., 1h, 24h, 7d)
        #[arg(long, default_value = "1h")]
        last: String,

        /// Explicit RFC 3339 UTC start timestamp
        #[arg(long)]
        from: Option<String>,

        /// Explicit RFC 3339 UTC end timestamp
        #[arg(long)]
        to: Option<String>,
    },

    /// Manage PULSE TOML configuration
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },

    /// Inspect environment, configuration, collectors, and storage readiness
    Doctor {
        /// Output machine-readable JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Generate a documented default TOML configuration file
    Init {
        /// Target file path (defaults to OS-standard config location or --config)
        #[arg(short, long, value_name = "PATH")]
        output: Option<PathBuf>,

        /// Overwrite an existing configuration file
        #[arg(long)]
        force: bool,
    },

    /// Load and validate the active configuration
    Check,

    /// Display resolved configuration, database, and log file paths
    Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliExportFormat {
    Csv,
    Json,
}

impl From<CliExportFormat> for ExportFormat {
    fn from(value: CliExportFormat) -> Self {
        match value {
            CliExportFormat::Csv => Self::Csv,
            CliExportFormat::Json => Self::Json,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliProcessSort {
    Cpu,
    Memory,
    Pid,
    Name,
}

impl From<CliProcessSort> for crate::domain::ProcessSortBy {
    fn from(value: CliProcessSort) -> Self {
        match value {
            CliProcessSort::Cpu => Self::Cpu,
            CliProcessSort::Memory => Self::Memory,
            CliProcessSort::Pid => Self::Pid,
            CliProcessSort::Name => Self::Name,
        }
    }
}
