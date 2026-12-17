use std::fmt;
use std::time::Duration;

use sysinfo::{
    CpuRefreshKind, DiskKind, DiskUsage, Disks, MemoryRefreshKind, Networks, ProcessRefreshKind,
    ProcessesToUpdate, System,
};

use crate::config::CollectorsConfig;
use crate::domain::{HostMetadata, MetricAvailability, UnavailableReason};
use crate::error::CollectorError;

/// Raw per-core reading from a CPU data source before warm-up and normalization.
#[derive(Debug, Clone)]
pub struct RawCoreReading {
    pub name: String,
    pub usage_pct: f32,
    pub frequency_mhz: u64,
    pub brand: String,
    pub vendor_id: String,
}

/// Abstraction over CPU telemetry retrieval for testability and backend isolation.
pub trait CpuDataSource {
    fn refresh_and_read_cpus(
        &mut self,
    ) -> Result<(f32, Vec<RawCoreReading>, Option<usize>), CollectorError>;
}

/// Raw physical RAM and swap counters from a memory data source.
#[derive(Debug, Clone, Copy)]
pub struct RawMemoryReading {
    pub total_ram: u64,
    pub used_ram: u64,
    pub available_ram: Option<u64>,
    pub total_swap: u64,
    pub used_swap: u64,
}

/// Abstraction over memory telemetry retrieval.
pub trait MemoryDataSource {
    fn refresh_and_read_memory(&mut self) -> Result<RawMemoryReading, CollectorError>;
}

/// Raw mounted volume capacity and optional cumulative I/O counters.
#[derive(Debug, Clone)]
pub struct RawDiskReading {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub kind: String,
    pub is_removable: bool,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub io_counters: Option<(u64, u64)>,
}

/// Abstraction over mounted disk telemetry retrieval.
pub trait DiskDataSource {
    fn refresh_and_read_disks(&mut self) -> Result<Vec<RawDiskReading>, CollectorError>;
}

/// Raw network interface cumulative byte counters.
#[derive(Debug, Clone)]
pub struct RawNetworkReading {
    pub name: String,
    pub total_received: u64,
    pub total_transmitted: u64,
}

/// Abstraction over network interface telemetry retrieval.
pub trait NetworkDataSource {
    fn refresh_and_read_networks(&mut self) -> Result<Vec<RawNetworkReading>, CollectorError>;
}

/// Raw process telemetry reading.
///
/// Privacy invariant: command-line arguments and environment variables are never collected.
#[derive(Debug, Clone)]
pub struct RawProcessReading {
    pub pid: u32,
    pub name: String,
    pub status: String,
    pub raw_cpu_pct: f32,
    pub memory_rss_bytes: u64,
    pub virtual_memory_bytes: u64,
    /// Cumulative `(read_bytes, written_bytes)` when supported on the host OS.
    ///
    /// Note: On Windows, `GetProcessIoCounters` includes all handle I/O (file, pipe, and
    /// network), not solely block-device I/O. On macOS, unprivileged APIs report zeroed
    /// counters, so `None` is returned to preserve metric honesty.
    pub io_counters: Option<(u64, u64)>,
}

/// Abstraction over process table telemetry retrieval.
pub trait ProcessDataSource {
    fn refresh_and_read_processes(&mut self) -> Result<Vec<RawProcessReading>, CollectorError>;
}

/// Concrete `sysinfo`-backed telemetry provider implementing all collector data sources.
pub struct SysinfoBackend {
    system: System,
    disks: Option<Disks>,
    networks: Option<Networks>,
}

impl fmt::Debug for SysinfoBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SysinfoBackend")
            .field("disks_enabled", &self.disks.is_some())
            .field("networks_enabled", &self.networks.is_some())
            .finish_non_exhaustive()
    }
}

impl SysinfoBackend {
    /// Initialize only the `sysinfo` subsystems required by `cfg`.
    pub fn new(cfg: &CollectorsConfig) -> Result<Self, CollectorError> {
        let mut system = System::new().map_err(|err| CollectorError::BackendInit {
            collector: "system",
            message: err.to_string(),
        })?;

        if cfg.cpu || cfg.process {
            system.refresh_cpu_list(CpuRefreshKind::everything());
        }

        let disks = if cfg.disk {
            Some(Disks::new().map_err(|err| CollectorError::BackendInit {
                collector: "disk",
                message: err.to_string(),
            })?)
        } else {
            None
        };

        let networks = if cfg.network {
            Some(Networks::new().map_err(|err| CollectorError::BackendInit {
                collector: "network",
                message: err.to_string(),
            })?)
        } else {
            None
        };

        Ok(Self {
            system,
            disks,
            networks,
        })
    }

    /// Collect static and uptime host metadata, mapping unsupported OS queries explicitly.
    pub fn collect_host_metadata() -> HostMetadata {
        HostMetadata {
            hostname: map_host_result(System::host_name()),
            os_name: map_host_result(System::name()),
            os_version: map_host_result(System::os_version()),
            kernel_version: map_host_result(System::kernel_version()),
            architecture: std::env::consts::ARCH.to_owned(),
            uptime_seconds: map_host_result(System::uptime()),
        }
    }

    /// Minimum recommended elapsed interval between CPU refreshes before reading percentages.
    pub fn minimum_cpu_update_interval() -> Duration {
        sysinfo::MINIMUM_CPU_UPDATE_INTERVAL
    }

    /// Number of logical CPU cores currently discovered by `sysinfo`.
    pub fn logical_core_count(&self) -> usize {
        self.system.cpus().len()
    }
}

impl CpuDataSource for SysinfoBackend {
    fn refresh_and_read_cpus(
        &mut self,
    ) -> Result<(f32, Vec<RawCoreReading>, Option<usize>), CollectorError> {
        if self.system.cpus().is_empty() {
            self.system.refresh_cpu_list(CpuRefreshKind::everything());
        } else {
            self.system
                .refresh_cpu_specifics(CpuRefreshKind::everything());
        }

        let global_usage = self.system.global_cpu_usage();
        let cores = self
            .system
            .cpus()
            .iter()
            .map(|cpu| RawCoreReading {
                name: cpu.name().to_owned(),
                usage_pct: cpu.usage(),
                frequency_mhz: cpu.frequency(),
                brand: cpu.brand().to_owned(),
                vendor_id: cpu.vendor_id().to_owned(),
            })
            .collect();
        let physical_cores = System::physical_core_count().ok();

        Ok((global_usage, cores, physical_cores))
    }
}

impl MemoryDataSource for SysinfoBackend {
    fn refresh_and_read_memory(&mut self) -> Result<RawMemoryReading, CollectorError> {
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::everything());

        let total_ram = self.system.total_memory();
        let used_ram = self.system.used_memory();
        let available_ram = if total_ram == 0 {
            None
        } else {
            Some(self.system.available_memory())
        };
        let total_swap = self.system.total_swap();
        let used_swap = self.system.used_swap();

        Ok(RawMemoryReading {
            total_ram,
            used_ram,
            available_ram,
            total_swap,
            used_swap,
        })
    }
}

impl DiskDataSource for SysinfoBackend {
    fn refresh_and_read_disks(&mut self) -> Result<Vec<RawDiskReading>, CollectorError> {
        let disks = self
            .disks
            .as_mut()
            .ok_or_else(|| CollectorError::RefreshFailed {
                collector: "disk",
                message: "disk backend was not initialized".to_owned(),
            })?;

        disks.refresh(true);

        let mut readings = Vec::new();
        for disk in &*disks {
            let name = disk.name().to_string_lossy().into_owned();
            let mount_point = disk.mount_point().to_string_lossy().into_owned();
            let file_system = disk.file_system().to_string_lossy().into_owned();
            let kind = format_disk_kind(disk.kind());
            let is_removable = disk.is_removable();
            let total_bytes = disk.total_space();
            let available_bytes = disk.available_space();
            let io_counters = extract_disk_io_counters(&file_system, &mount_point, disk.usage());

            readings.push(RawDiskReading {
                name,
                mount_point,
                file_system,
                kind,
                is_removable,
                total_bytes,
                available_bytes,
                io_counters,
            });
        }

        Ok(readings)
    }
}

impl NetworkDataSource for SysinfoBackend {
    fn refresh_and_read_networks(&mut self) -> Result<Vec<RawNetworkReading>, CollectorError> {
        let networks = self
            .networks
            .as_mut()
            .ok_or_else(|| CollectorError::RefreshFailed {
                collector: "network",
                message: "network backend was not initialized".to_owned(),
            })?;

        networks.refresh(true);

        let mut readings = Vec::new();
        for (iface_name, data) in &*networks {
            readings.push(RawNetworkReading {
                name: iface_name.to_string_lossy().into_owned(),
                total_received: data.total_received(),
                total_transmitted: data.total_transmitted(),
            });
        }

        Ok(readings)
    }
}

impl ProcessDataSource for SysinfoBackend {
    fn refresh_and_read_processes(&mut self) -> Result<Vec<RawProcessReading>, CollectorError> {
        // Privacy invariant: only refresh CPU, memory, and disk usage; never cmd, environ, or tasks.
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_disk_usage(),
        );

        let readings = self
            .system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let io_counters = extract_process_io_counters(process.disk_usage());

                RawProcessReading {
                    pid: pid.as_u32(),
                    name: process.name().to_string_lossy().into_owned(),
                    status: process.status().to_string(),
                    raw_cpu_pct: process.cpu_usage(),
                    memory_rss_bytes: process.memory(),
                    virtual_memory_bytes: process.virtual_memory(),
                    io_counters,
                }
            })
            .collect();

        Ok(readings)
    }
}

fn map_host_result<T, E>(result: Result<T, E>) -> MetricAvailability<T> {
    match result {
        Ok(value) => MetricAvailability::Available(value),
        Err(_) => MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
    }
}

fn format_disk_kind(kind: DiskKind) -> String {
    match kind {
        DiskKind::HDD => "HDD".to_owned(),
        DiskKind::SSD => "SSD".to_owned(),
        DiskKind::Unknown(_) => "Unknown".to_owned(),
    }
}

fn is_pseudo_or_network_fs(file_system: &str) -> bool {
    matches!(
        file_system.to_ascii_lowercase().as_str(),
        "cifs"
            | "nfs"
            | "nfs4"
            | "smbfs"
            | "fuse.sshfs"
            | "9p"
            | "overlay"
            | "tmpfs"
            | "devtmpfs"
            | "squashfs"
            | "proc"
            | "sysfs"
    )
}

fn extract_disk_io_counters(
    file_system: &str,
    mount_point: &str,
    usage: DiskUsage,
) -> Option<(u64, u64)> {
    if cfg!(target_os = "macos") {
        return None;
    }
    if is_pseudo_or_network_fs(file_system) || mount_point.starts_with("\\\\") {
        return None;
    }
    if usage.total_read_bytes == 0 && usage.total_written_bytes == 0 {
        return None;
    }
    Some((usage.total_read_bytes, usage.total_written_bytes))
}

/// Extract per-process cumulative I/O counters where honestly supported by the host OS.
///
/// On Windows, `GetProcessIoCounters` reports all handle I/O (including file, pipe, and
/// network handles), not strictly block-device I/O. On macOS, unprivileged APIs report zeroed
/// counters, so `None` is returned to surface `UnsupportedPlatform` rather than synthetic zeros.
fn extract_process_io_counters(usage: DiskUsage) -> Option<(u64, u64)> {
    if cfg!(target_os = "macos") {
        return None;
    }
    Some((usage.total_read_bytes, usage.total_written_bytes))
}
