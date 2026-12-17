use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::domain::{MetricAvailability, MetricUnit, ScopeType};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMetadata {
    pub hostname: MetricAvailability<String>,
    pub os_name: MetricAvailability<String>,
    pub os_version: MetricAvailability<String>,
    pub kernel_version: MetricAvailability<String>,
    pub architecture: String,
    pub uptime_seconds: MetricAvailability<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoreCpuReading {
    pub core_index: usize,
    pub name: String,
    pub utilization_pct: MetricAvailability<f64>,
    pub frequency_mhz: MetricAvailability<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuSnapshot {
    pub brand: Option<String>,
    pub vendor_id: Option<String>,
    pub physical_cores: MetricAvailability<usize>,
    pub logical_cores: usize,
    pub frequency_mhz: MetricAvailability<u64>,
    pub total_utilization_pct: MetricAvailability<f64>,
    pub per_core_utilization_pct: Vec<CoreCpuReading>,
}

/// Physical RAM and swap/pagefile telemetry, strictly separated from virtual/committed memory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemorySnapshot {
    pub ram_total_bytes: u64,
    pub ram_used_bytes: u64,
    pub ram_available_bytes: MetricAvailability<u64>,
    pub ram_utilization_pct: MetricAvailability<f64>,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub swap_free_bytes: u64,
    pub swap_utilization_pct: MetricAvailability<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskVolumeSnapshot {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub kind: String,
    pub is_removable: bool,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub utilization_pct: MetricAvailability<f64>,
    pub read_bytes_total: MetricAvailability<u64>,
    pub written_bytes_total: MetricAvailability<u64>,
    pub read_rate_bytes_per_sec: MetricAvailability<f64>,
    pub write_rate_bytes_per_sec: MetricAvailability<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskSnapshot {
    pub volumes: Vec<DiskVolumeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInterfaceSnapshot {
    pub name: String,
    pub received_bytes_total: u64,
    pub transmitted_bytes_total: u64,
    pub download_rate_bytes_per_sec: MetricAvailability<f64>,
    pub upload_rate_bytes_per_sec: MetricAvailability<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkSnapshot {
    pub interfaces: Vec<NetworkInterfaceSnapshot>,
    pub total_rx_rate_bytes_per_sec: MetricAvailability<f64>,
    pub total_tx_rate_bytes_per_sec: MetricAvailability<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcessSortBy {
    #[default]
    Cpu,
    Memory,
    Pid,
    Name,
}

impl ProcessSortBy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Pid => "pid",
            Self::Name => "name",
        }
    }
}

impl fmt::Display for ProcessSortBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Normalized process telemetry (intentionally omits command-line arguments and environment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub status: String,
    /// Normalized 0..=100% share of total logical CPU capacity.
    pub cpu_utilization_pct: MetricAvailability<f64>,
    /// Raw core-summed percentage (0..=N*100%).
    pub cpu_raw_core_pct: MetricAvailability<f64>,
    /// Physical memory (RSS on Unix, Working Set on Windows).
    pub memory_rss_bytes: u64,
    /// Virtual address reservation, kept explicitly distinct from physical memory.
    pub virtual_memory_bytes: u64,
    pub disk_read_rate_bytes_per_sec: MetricAvailability<f64>,
    pub disk_write_rate_bytes_per_sec: MetricAvailability<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessSnapshot {
    pub total_process_count: usize,
    pub sorted_by: ProcessSortBy,
    pub processes: Vec<ProcessEntry>,
}

impl ProcessSnapshot {
    /// Sort process entries deterministically according to `sort_by`.
    pub fn sort_processes(entries: &mut [ProcessEntry], sort_by: ProcessSortBy) {
        entries.sort_by(|a, b| match sort_by {
            ProcessSortBy::Cpu => {
                cmp_avail_f64_desc(&a.cpu_utilization_pct, &b.cpu_utilization_pct)
                    .then_with(|| b.memory_rss_bytes.cmp(&a.memory_rss_bytes))
                    .then_with(|| a.pid.cmp(&b.pid))
            }
            ProcessSortBy::Memory => b
                .memory_rss_bytes
                .cmp(&a.memory_rss_bytes)
                .then_with(|| cmp_avail_f64_desc(&a.cpu_utilization_pct, &b.cpu_utilization_pct))
                .then_with(|| a.pid.cmp(&b.pid)),
            ProcessSortBy::Pid => a.pid.cmp(&b.pid),
            ProcessSortBy::Name => a
                .name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.pid.cmp(&b.pid)),
        });
    }
}

fn cmp_avail_f64_desc(a: &MetricAvailability<f64>, b: &MetricAvailability<f64>) -> Ordering {
    match (a.as_option(), b.as_option()) {
        (Some(av), Some(bv)) => bv.total_cmp(av),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectorIssue {
    pub collector: String,
    pub message: String,
}

/// Flat canonical metric sample ready for SQLite storage, analytics, and export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricSample {
    pub timestamp_utc_ms: i64,
    pub metric_name: String,
    pub scope_type: ScopeType,
    pub scope_id: String,
    pub value: f64,
    pub unit: MetricUnit,
    pub metadata_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub timestamp_utc_ms: i64,
    pub timestamp_rfc3339: String,
    pub tick_number: u64,
    pub elapsed_ms: Option<u64>,
    pub host: HostMetadata,
    pub cpu: MetricAvailability<CpuSnapshot>,
    pub memory: MetricAvailability<MemorySnapshot>,
    pub disks: MetricAvailability<DiskSnapshot>,
    pub networks: MetricAvailability<NetworkSnapshot>,
    pub processes: MetricAvailability<ProcessSnapshot>,
    pub issues: Vec<CollectorIssue>,
}

impl SystemSnapshot {
    /// Flatten available metrics into canonical `MetricSample` records.
    ///
    /// Unavailable metrics are intentionally omitted so historical aggregates are never
    /// polluted by synthetic zeros.
    pub fn to_metric_samples(&self, persist_top_processes: usize) -> Vec<MetricSample> {
        let mut samples = Vec::new();
        let ts = self.timestamp_utc_ms;

        if let Some(uptime) = self.host.uptime_seconds.as_option() {
            samples.push(MetricSample {
                timestamp_utc_ms: ts,
                metric_name: "system.uptime".to_owned(),
                scope_type: ScopeType::Global,
                scope_id: "system".to_owned(),
                value: *uptime as f64,
                unit: MetricUnit::Seconds,
                metadata_json: None,
            });
        }

        if let Some(cpu) = self.cpu.as_option() {
            if let Some(total) = cpu.total_utilization_pct.as_option() {
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "cpu.total.utilization".to_owned(),
                    scope_type: ScopeType::Global,
                    scope_id: "system".to_owned(),
                    value: *total,
                    unit: MetricUnit::Percent,
                    metadata_json: None,
                });
            }
            for core in &cpu.per_core_utilization_pct {
                if let Some(pct) = core.utilization_pct.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "cpu.core.utilization".to_owned(),
                        scope_type: ScopeType::CpuCore,
                        scope_id: format!("core:{}", core.core_index),
                        value: *pct,
                        unit: MetricUnit::Percent,
                        metadata_json: None,
                    });
                }
            }
        }

        if let Some(mem) = self.memory.as_option() {
            samples.push(MetricSample {
                timestamp_utc_ms: ts,
                metric_name: "memory.ram.total".to_owned(),
                scope_type: ScopeType::Global,
                scope_id: "system".to_owned(),
                value: mem.ram_total_bytes as f64,
                unit: MetricUnit::Bytes,
                metadata_json: None,
            });
            samples.push(MetricSample {
                timestamp_utc_ms: ts,
                metric_name: "memory.ram.used".to_owned(),
                scope_type: ScopeType::Global,
                scope_id: "system".to_owned(),
                value: mem.ram_used_bytes as f64,
                unit: MetricUnit::Bytes,
                metadata_json: None,
            });
            if let Some(avail) = mem.ram_available_bytes.as_option() {
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "memory.ram.available".to_owned(),
                    scope_type: ScopeType::Global,
                    scope_id: "system".to_owned(),
                    value: *avail as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
            }
            if let Some(pct) = mem.ram_utilization_pct.as_option() {
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "memory.ram.utilization".to_owned(),
                    scope_type: ScopeType::Global,
                    scope_id: "system".to_owned(),
                    value: *pct,
                    unit: MetricUnit::Percent,
                    metadata_json: None,
                });
            }
            samples.push(MetricSample {
                timestamp_utc_ms: ts,
                metric_name: "memory.swap.total".to_owned(),
                scope_type: ScopeType::Global,
                scope_id: "system".to_owned(),
                value: mem.swap_total_bytes as f64,
                unit: MetricUnit::Bytes,
                metadata_json: None,
            });
            samples.push(MetricSample {
                timestamp_utc_ms: ts,
                metric_name: "memory.swap.used".to_owned(),
                scope_type: ScopeType::Global,
                scope_id: "system".to_owned(),
                value: mem.swap_used_bytes as f64,
                unit: MetricUnit::Bytes,
                metadata_json: None,
            });
            if let Some(pct) = mem.swap_utilization_pct.as_option() {
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "memory.swap.utilization".to_owned(),
                    scope_type: ScopeType::Global,
                    scope_id: "system".to_owned(),
                    value: *pct,
                    unit: MetricUnit::Percent,
                    metadata_json: None,
                });
            }
        }

        if let Some(disks) = self.disks.as_option() {
            for vol in &disks.volumes {
                let scope_id = vol.mount_point.clone();
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "disk.space.total".to_owned(),
                    scope_type: ScopeType::Disk,
                    scope_id: scope_id.clone(),
                    value: vol.total_bytes as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "disk.space.used".to_owned(),
                    scope_type: ScopeType::Disk,
                    scope_id: scope_id.clone(),
                    value: vol.used_bytes as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "disk.space.available".to_owned(),
                    scope_type: ScopeType::Disk,
                    scope_id: scope_id.clone(),
                    value: vol.available_bytes as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
                if let Some(pct) = vol.utilization_pct.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "disk.space.utilization".to_owned(),
                        scope_type: ScopeType::Disk,
                        scope_id: scope_id.clone(),
                        value: *pct,
                        unit: MetricUnit::Percent,
                        metadata_json: None,
                    });
                }
                if let Some(rate) = vol.read_rate_bytes_per_sec.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "disk.io.read_rate".to_owned(),
                        scope_type: ScopeType::Disk,
                        scope_id: scope_id.clone(),
                        value: *rate,
                        unit: MetricUnit::BytesPerSecond,
                        metadata_json: None,
                    });
                }
                if let Some(rate) = vol.write_rate_bytes_per_sec.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "disk.io.write_rate".to_owned(),
                        scope_type: ScopeType::Disk,
                        scope_id,
                        value: *rate,
                        unit: MetricUnit::BytesPerSecond,
                        metadata_json: None,
                    });
                }
            }
        }

        if let Some(networks) = self.networks.as_option() {
            for iface in &networks.interfaces {
                let scope_id = iface.name.clone();
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "network.rx.total".to_owned(),
                    scope_type: ScopeType::Network,
                    scope_id: scope_id.clone(),
                    value: iface.received_bytes_total as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "network.tx.total".to_owned(),
                    scope_type: ScopeType::Network,
                    scope_id: scope_id.clone(),
                    value: iface.transmitted_bytes_total as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: None,
                });
                if let Some(rate) = iface.download_rate_bytes_per_sec.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "network.rx.rate".to_owned(),
                        scope_type: ScopeType::Network,
                        scope_id: scope_id.clone(),
                        value: *rate,
                        unit: MetricUnit::BytesPerSecond,
                        metadata_json: None,
                    });
                }
                if let Some(rate) = iface.upload_rate_bytes_per_sec.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "network.tx.rate".to_owned(),
                        scope_type: ScopeType::Network,
                        scope_id,
                        value: *rate,
                        unit: MetricUnit::BytesPerSecond,
                        metadata_json: None,
                    });
                }
            }
        }

        if persist_top_processes > 0
            && let Some(proc_snap) = self.processes.as_option()
        {
            let mut by_cpu: Vec<&ProcessEntry> = proc_snap.processes.iter().collect();
            by_cpu.sort_by(|a, b| {
                cmp_avail_f64_desc(&a.cpu_utilization_pct, &b.cpu_utilization_pct)
                    .then_with(|| b.memory_rss_bytes.cmp(&a.memory_rss_bytes))
                    .then_with(|| a.pid.cmp(&b.pid))
            });

            let mut by_mem: Vec<&ProcessEntry> = proc_snap.processes.iter().collect();
            by_mem.sort_by(|a, b| {
                b.memory_rss_bytes
                    .cmp(&a.memory_rss_bytes)
                    .then_with(|| {
                        cmp_avail_f64_desc(&a.cpu_utilization_pct, &b.cpu_utilization_pct)
                    })
                    .then_with(|| a.pid.cmp(&b.pid))
            });

            let mut selected_pids = HashSet::new();
            let mut selected = Vec::new();
            for entry in by_cpu
                .into_iter()
                .take(persist_top_processes)
                .chain(by_mem.into_iter().take(persist_top_processes))
            {
                if selected_pids.insert(entry.pid) {
                    selected.push(entry);
                }
            }

            for entry in selected {
                let scope_id = entry.pid.to_string();
                let metadata = serde_json::json!({
                    "name": entry.name,
                    "status": entry.status,
                })
                .to_string();

                if let Some(cpu_pct) = entry.cpu_utilization_pct.as_option() {
                    samples.push(MetricSample {
                        timestamp_utc_ms: ts,
                        metric_name: "process.cpu.utilization".to_owned(),
                        scope_type: ScopeType::Process,
                        scope_id: scope_id.clone(),
                        value: *cpu_pct,
                        unit: MetricUnit::Percent,
                        metadata_json: Some(metadata.clone()),
                    });
                }

                samples.push(MetricSample {
                    timestamp_utc_ms: ts,
                    metric_name: "process.memory.rss".to_owned(),
                    scope_type: ScopeType::Process,
                    scope_id,
                    value: entry.memory_rss_bytes as f64,
                    unit: MetricUnit::Bytes,
                    metadata_json: Some(metadata),
                });
            }
        }

        samples
    }
}
