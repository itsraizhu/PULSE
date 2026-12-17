pub mod cpu;
pub mod disk;
pub mod memory;
pub mod network;
pub mod process;
pub mod provider;

use std::fmt;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use crate::config::CollectorsConfig;
use crate::domain::{
    CollectorIssue, MetricAvailability, ProcessSortBy, SystemSnapshot, UnavailableReason,
    now_utc_ms_and_rfc3339,
};
use crate::error::CollectorError;

use self::cpu::CpuCollector;
use self::disk::DiskCollector;
use self::memory::MemoryCollector;
use self::network::NetworkCollector;
use self::process::ProcessCollector;
use self::provider::SysinfoBackend;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollectorKind {
    Cpu,
    Memory,
    Disk,
    Network,
    Process,
}

impl CollectorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Process => "process",
        }
    }
}

impl fmt::Display for CollectorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub fn enabled_collectors(cfg: &CollectorsConfig) -> Vec<CollectorKind> {
    let mut enabled = Vec::with_capacity(5);
    if cfg.cpu {
        enabled.push(CollectorKind::Cpu);
    }
    if cfg.memory {
        enabled.push(CollectorKind::Memory);
    }
    if cfg.disk {
        enabled.push(CollectorKind::Disk);
    }
    if cfg.network {
        enabled.push(CollectorKind::Network);
    }
    if cfg.process {
        enabled.push(CollectorKind::Process);
    }
    enabled
}

/// Orchestrates all enabled system collectors with per-collector error isolation.
pub struct SamplingEngine {
    config: CollectorsConfig,
    process_sort: ProcessSortBy,
    backend: SysinfoBackend,
    cpu: CpuCollector,
    memory: MemoryCollector,
    disk: DiskCollector,
    network: NetworkCollector,
    process: ProcessCollector,
    last_tick_instant: Option<Instant>,
    tick_count: u64,
    cached_logical_cores: usize,
}

impl SamplingEngine {
    /// Initialize the underlying system backend and all domain collectors.
    pub fn new(
        config: CollectorsConfig,
        process_sort: ProcessSortBy,
    ) -> Result<Self, CollectorError> {
        let backend = SysinfoBackend::new(&config)?;
        let min_interval = SysinfoBackend::minimum_cpu_update_interval();
        let cached_logical_cores = std::thread::available_parallelism()
            .map(NonZeroUsize::get)
            .unwrap_or(1);

        Ok(Self {
            config,
            process_sort,
            backend,
            cpu: CpuCollector::new(min_interval),
            memory: MemoryCollector::new(),
            disk: DiskCollector::new(),
            network: NetworkCollector::new(),
            process: ProcessCollector::new(min_interval),
            last_tick_instant: None,
            tick_count: 0,
            cached_logical_cores,
        })
    }

    /// Update the deterministic sort order applied to process snapshots on subsequent ticks.
    pub fn set_process_sort(&mut self, sort_by: ProcessSortBy) {
        self.process_sort = sort_by;
    }

    /// Collect a single `SystemSnapshot` across all enabled collectors.
    ///
    /// Collector failures are logged and recorded in `snapshot.issues` without aborting
    /// the remaining collectors.
    pub fn sample_tick(&mut self) -> SystemSnapshot {
        let now = Instant::now();
        let elapsed = self
            .last_tick_instant
            .map(|prev| now.saturating_duration_since(prev));
        self.last_tick_instant = Some(now);
        self.tick_count = self.tick_count.saturating_add(1);

        let (timestamp_utc_ms, timestamp_rfc3339) = now_utc_ms_and_rfc3339();
        let elapsed_ms = elapsed.map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let host = SysinfoBackend::collect_host_metadata();
        let mut issues = Vec::new();

        let cpu = if self.config.cpu {
            match self.cpu.collect(&mut self.backend, elapsed) {
                Ok(snap) => {
                    if snap.logical_cores > 0 {
                        self.cached_logical_cores = snap.logical_cores;
                    }
                    MetricAvailability::Available(snap)
                }
                Err(err) => {
                    tracing::warn!(
                        collector = CollectorKind::Cpu.as_str(),
                        error = %err,
                        "collector failed"
                    );
                    issues.push(CollectorIssue {
                        collector: CollectorKind::Cpu.as_str().to_owned(),
                        message: err.to_string(),
                    });
                    MetricAvailability::Unavailable(UnavailableReason::CollectorError)
                }
            }
        } else {
            MetricAvailability::Unavailable(UnavailableReason::DisabledByConfig)
        };

        let memory = if self.config.memory {
            match self.memory.collect(&mut self.backend) {
                Ok(snap) => MetricAvailability::Available(snap),
                Err(err) => {
                    tracing::warn!(
                        collector = CollectorKind::Memory.as_str(),
                        error = %err,
                        "collector failed"
                    );
                    issues.push(CollectorIssue {
                        collector: CollectorKind::Memory.as_str().to_owned(),
                        message: err.to_string(),
                    });
                    MetricAvailability::Unavailable(UnavailableReason::CollectorError)
                }
            }
        } else {
            MetricAvailability::Unavailable(UnavailableReason::DisabledByConfig)
        };

        let disks = if self.config.disk {
            match self.disk.collect(&mut self.backend, elapsed) {
                Ok(snap) => MetricAvailability::Available(snap),
                Err(err) => {
                    tracing::warn!(
                        collector = CollectorKind::Disk.as_str(),
                        error = %err,
                        "collector failed"
                    );
                    issues.push(CollectorIssue {
                        collector: CollectorKind::Disk.as_str().to_owned(),
                        message: err.to_string(),
                    });
                    MetricAvailability::Unavailable(UnavailableReason::CollectorError)
                }
            }
        } else {
            MetricAvailability::Unavailable(UnavailableReason::DisabledByConfig)
        };

        let networks = if self.config.network {
            match self.network.collect(&mut self.backend, elapsed) {
                Ok(snap) => MetricAvailability::Available(snap),
                Err(err) => {
                    tracing::warn!(
                        collector = CollectorKind::Network.as_str(),
                        error = %err,
                        "collector failed"
                    );
                    issues.push(CollectorIssue {
                        collector: CollectorKind::Network.as_str().to_owned(),
                        message: err.to_string(),
                    });
                    MetricAvailability::Unavailable(UnavailableReason::CollectorError)
                }
            }
        } else {
            MetricAvailability::Unavailable(UnavailableReason::DisabledByConfig)
        };

        let processes = if self.config.process {
            match self.process.collect(
                &mut self.backend,
                elapsed,
                self.cached_logical_cores,
                self.process_sort,
            ) {
                Ok(snap) => MetricAvailability::Available(snap),
                Err(err) => {
                    tracing::warn!(
                        collector = CollectorKind::Process.as_str(),
                        error = %err,
                        "collector failed"
                    );
                    issues.push(CollectorIssue {
                        collector: CollectorKind::Process.as_str().to_owned(),
                        message: err.to_string(),
                    });
                    MetricAvailability::Unavailable(UnavailableReason::CollectorError)
                }
            }
        } else {
            MetricAvailability::Unavailable(UnavailableReason::DisabledByConfig)
        };

        SystemSnapshot {
            timestamp_utc_ms,
            timestamp_rfc3339,
            tick_number: self.tick_count,
            elapsed_ms,
            host,
            cpu,
            memory,
            disks,
            networks,
            processes,
            issues,
        }
    }

    /// Perform a baseline sample, sleep at least `minimum_cpu_update_interval`, and return
    /// a warmed-up snapshot with valid delta-derived rates and CPU percentages.
    pub fn sample_one_shot(&mut self, warmup_delay: Duration) -> SystemSnapshot {
        let _baseline = self.sample_tick();
        let delay = warmup_delay.max(SysinfoBackend::minimum_cpu_update_interval());
        std::thread::sleep(delay);
        self.sample_tick()
    }
}
