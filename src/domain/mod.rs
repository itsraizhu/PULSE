pub mod rate;
pub mod snapshot;

use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub use rate::CounterRateTracker;
pub use snapshot::{
    CollectorIssue, CoreCpuReading, CpuSnapshot, DiskSnapshot, DiskVolumeSnapshot, HostMetadata,
    MemorySnapshot, MetricSample, NetworkInterfaceSnapshot, NetworkSnapshot, ProcessEntry,
    ProcessSnapshot, ProcessSortBy, SystemSnapshot,
};

/// Return current UTC timestamp as Unix epoch milliseconds and RFC 3339 UTC string.
pub fn now_utc_ms_and_rfc3339() -> (i64, String) {
    let now = Timestamp::now();
    (now.as_millisecond(), now.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MetricUnit {
    Percent,
    Bytes,
    BytesPerSecond,
    Seconds,
    Count,
}

impl MetricUnit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Percent => "percent",
            Self::Bytes => "bytes",
            Self::BytesPerSecond => "bytes_per_sec",
            Self::Seconds => "seconds",
            Self::Count => "count",
        }
    }
}

impl fmt::Display for MetricUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScopeType {
    Global,
    CpuCore,
    Disk,
    Network,
    Process,
}

impl ScopeType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::CpuCore => "cpu_core",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Process => "process",
        }
    }
}

impl fmt::Display for ScopeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnavailableReason {
    WarmingUp,
    UnsupportedPlatform,
    PermissionDenied,
    CounterReset,
    CollectorError,
    NotApplicable,
    DisabledByConfig,
}

impl UnavailableReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WarmingUp => "warming_up",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::PermissionDenied => "permission_denied",
            Self::CounterReset => "counter_reset",
            Self::CollectorError => "collector_error",
            Self::NotApplicable => "not_applicable",
            Self::DisabledByConfig => "disabled_by_config",
        }
    }
}

impl fmt::Display for UnavailableReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MetricAvailability<T> {
    Available(T),
    Unavailable(UnavailableReason),
}

impl<T> MetricAvailability<T> {
    pub fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    pub fn as_option(&self) -> Option<&T> {
        match self {
            Self::Available(value) => Some(value),
            Self::Unavailable(_) => None,
        }
    }

    pub fn unavailable_reason(&self) -> Option<UnavailableReason> {
        match self {
            Self::Available(_) => None,
            Self::Unavailable(reason) => Some(*reason),
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> MetricAvailability<U> {
        match self {
            Self::Available(value) => MetricAvailability::Available(f(value)),
            Self::Unavailable(reason) => MetricAvailability::Unavailable(reason),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl AlertSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

impl fmt::Display for AlertSeverity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
