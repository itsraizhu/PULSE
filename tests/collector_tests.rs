use std::collections::VecDeque;
use std::time::Duration;

use pulse::collectors::SamplingEngine;
use pulse::collectors::cpu::CpuCollector;
use pulse::collectors::disk::DiskCollector;
use pulse::collectors::memory::MemoryCollector;
use pulse::collectors::network::NetworkCollector;
use pulse::collectors::process::ProcessCollector;
use pulse::collectors::provider::{
    CpuDataSource, DiskDataSource, MemoryDataSource, NetworkDataSource, ProcessDataSource,
    RawCoreReading, RawDiskReading, RawMemoryReading, RawNetworkReading, RawProcessReading,
};
use pulse::config::CollectorsConfig;
use pulse::domain::{
    CoreCpuReading, CpuSnapshot, DiskSnapshot, DiskVolumeSnapshot, HostMetadata, MemorySnapshot,
    MetricAvailability, NetworkInterfaceSnapshot, NetworkSnapshot, ProcessEntry, ProcessSnapshot,
    ProcessSortBy, ScopeType, SystemSnapshot, UnavailableReason,
};
use pulse::error::CollectorError;

// ---------------------------------------------------------------------------
// Deterministic Fake Data Sources
// ---------------------------------------------------------------------------

type CpuTickResult = Result<(f32, Vec<RawCoreReading>, Option<usize>), CollectorError>;

struct FakeCpuSource {
    ticks: VecDeque<CpuTickResult>,
}

impl FakeCpuSource {
    fn from_ticks(ticks: Vec<CpuTickResult>) -> Self {
        Self {
            ticks: ticks.into(),
        }
    }
}

impl CpuDataSource for FakeCpuSource {
    fn refresh_and_read_cpus(&mut self) -> CpuTickResult {
        self.ticks
            .pop_front()
            .expect("FakeCpuSource ran out of scripted ticks")
    }
}

struct FakeMemorySource {
    ticks: VecDeque<Result<RawMemoryReading, CollectorError>>,
}

impl FakeMemorySource {
    fn from_ticks(ticks: Vec<Result<RawMemoryReading, CollectorError>>) -> Self {
        Self {
            ticks: ticks.into(),
        }
    }
}

impl MemoryDataSource for FakeMemorySource {
    fn refresh_and_read_memory(&mut self) -> Result<RawMemoryReading, CollectorError> {
        self.ticks
            .pop_front()
            .expect("FakeMemorySource ran out of scripted ticks")
    }
}

struct FakeDiskSource {
    ticks: VecDeque<Result<Vec<RawDiskReading>, CollectorError>>,
}

impl FakeDiskSource {
    fn from_ticks(ticks: Vec<Result<Vec<RawDiskReading>, CollectorError>>) -> Self {
        Self {
            ticks: ticks.into(),
        }
    }
}

impl DiskDataSource for FakeDiskSource {
    fn refresh_and_read_disks(&mut self) -> Result<Vec<RawDiskReading>, CollectorError> {
        self.ticks
            .pop_front()
            .expect("FakeDiskSource ran out of scripted ticks")
    }
}

struct FakeNetworkSource {
    ticks: VecDeque<Result<Vec<RawNetworkReading>, CollectorError>>,
}

impl FakeNetworkSource {
    fn from_ticks(ticks: Vec<Result<Vec<RawNetworkReading>, CollectorError>>) -> Self {
        Self {
            ticks: ticks.into(),
        }
    }
}

impl NetworkDataSource for FakeNetworkSource {
    fn refresh_and_read_networks(&mut self) -> Result<Vec<RawNetworkReading>, CollectorError> {
        self.ticks
            .pop_front()
            .expect("FakeNetworkSource ran out of scripted ticks")
    }
}

struct FakeProcessSource {
    ticks: VecDeque<Result<Vec<RawProcessReading>, CollectorError>>,
}

impl FakeProcessSource {
    fn from_ticks(ticks: Vec<Result<Vec<RawProcessReading>, CollectorError>>) -> Self {
        Self {
            ticks: ticks.into(),
        }
    }
}

impl ProcessDataSource for FakeProcessSource {
    fn refresh_and_read_processes(&mut self) -> Result<Vec<RawProcessReading>, CollectorError> {
        self.ticks
            .pop_front()
            .expect("FakeProcessSource ran out of scripted ticks")
    }
}

fn core_reading(name: &str, usage_pct: f32, frequency_mhz: u64) -> RawCoreReading {
    RawCoreReading {
        name: name.to_owned(),
        usage_pct,
        frequency_mhz,
        brand: "Test CPU 3.5GHz".to_owned(),
        vendor_id: "TestVendor".to_owned(),
    }
}

fn assert_approx_eq(actual: f64, expected: f64, eps: f64) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} ± {eps}, got {actual}"
    );
}

// ---------------------------------------------------------------------------
// 1. CPU Collector Tests
// ---------------------------------------------------------------------------

#[test]
fn cpu_collector_enforces_warmup_clamps_percentages_and_handles_unsupported_metadata() {
    let mut collector = CpuCollector::new(Duration::from_millis(200));
    let mut source = FakeCpuSource::from_ticks(vec![
        // Tick 0: elapsed = None -> WarmingUp even though raw readings look populated
        Ok((
            42.5,
            vec![
                core_reading("cpu0", 50.0, 3200),
                core_reading("cpu1", 35.0, 3400),
            ],
            Some(2),
        )),
        // Tick 1: elapsed = 50ms (< 200ms) -> still WarmingUp
        Ok((
            60.0,
            vec![
                core_reading("cpu0", 60.0, 3200),
                core_reading("cpu1", 60.0, 3400),
            ],
            Some(2),
        )),
        // Tick 2: +150ms => accumulated 200ms >= 200ms -> Available, out-of-range values clamped
        Ok((
            125.0,
            vec![
                core_reading("cpu0", 140.0, 3200),
                core_reading("cpu1", -5.0, 3600),
            ],
            Some(2),
        )),
        // Tick 3: 0 MHz frequency and None physical cores -> Unavailable(UnsupportedPlatform)
        Ok((
            -10.0,
            vec![core_reading("cpu0", 25.0, 0), core_reading("cpu1", 75.0, 0)],
            None,
        )),
    ]);

    // Tick 0: baseline
    let snap0 = collector
        .collect(&mut source, None)
        .expect("tick 0 should succeed");
    assert_eq!(
        snap0.total_utilization_pct,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(snap0.logical_cores, 2);
    assert_eq!(snap0.physical_cores, MetricAvailability::Available(2));
    assert_eq!(snap0.frequency_mhz, MetricAvailability::Available(3300));
    for core in &snap0.per_core_utilization_pct {
        assert_eq!(
            core.utilization_pct,
            MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
        );
    }

    // Tick 1: sub-interval (50ms < 200ms) must remain WarmingUp (never fake 0.0%)
    let snap1 = collector
        .collect(&mut source, Some(Duration::from_millis(50)))
        .expect("tick 1 should succeed");
    assert_eq!(
        snap1.total_utilization_pct,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    for core in &snap1.per_core_utilization_pct {
        assert_eq!(
            core.utilization_pct,
            MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
        );
    }

    // Tick 2: accumulated 200ms >= 200ms -> Available and clamped
    let snap2 = collector
        .collect(&mut source, Some(Duration::from_millis(150)))
        .expect("tick 2 should succeed");
    assert_eq!(
        snap2.total_utilization_pct,
        MetricAvailability::Available(100.0)
    );
    assert_eq!(
        snap2.per_core_utilization_pct[0].utilization_pct,
        MetricAvailability::Available(100.0)
    );
    assert_eq!(
        snap2.per_core_utilization_pct[1].utilization_pct,
        MetricAvailability::Available(0.0)
    );

    // Tick 3: 0 MHz -> UnsupportedPlatform, None physical cores -> UnsupportedPlatform, negative total -> 0.0
    let snap3 = collector
        .collect(&mut source, Some(Duration::from_millis(250)))
        .expect("tick 3 should succeed");
    assert_eq!(
        snap3.total_utilization_pct,
        MetricAvailability::Available(0.0)
    );
    assert_eq!(
        snap3.physical_cores,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    assert_eq!(
        snap3.frequency_mhz,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    for core in &snap3.per_core_utilization_pct {
        assert_eq!(
            core.frequency_mhz,
            MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
        );
    }
}

// ---------------------------------------------------------------------------
// 2. Memory Collector Tests
// ---------------------------------------------------------------------------

#[test]
fn memory_collector_separates_ram_and_swap_and_avoids_nan_on_zero_swap() {
    let mut collector = MemoryCollector::new();
    let mut source = FakeMemorySource::from_ticks(vec![
        // Swap disabled (total_swap == 0)
        Ok(RawMemoryReading {
            total_ram: 16 * 1024 * 1024 * 1024,
            used_ram: 4 * 1024 * 1024 * 1024,
            available_ram: Some(12 * 1024 * 1024 * 1024),
            total_swap: 0,
            used_swap: 0,
        }),
        // Active swap + unavailable available_ram
        Ok(RawMemoryReading {
            total_ram: 16 * 1024 * 1024 * 1024,
            used_ram: 12 * 1024 * 1024 * 1024,
            available_ram: None,
            total_swap: 8 * 1024 * 1024 * 1024,
            used_swap: 2 * 1024 * 1024 * 1024,
        }),
    ]);

    let snap0 = collector
        .collect(&mut source)
        .expect("memory tick 0 should succeed");
    assert_eq!(snap0.ram_total_bytes, 16 * 1024 * 1024 * 1024);
    assert_eq!(snap0.ram_used_bytes, 4 * 1024 * 1024 * 1024);
    assert_eq!(
        snap0.ram_available_bytes,
        MetricAvailability::Available(12 * 1024 * 1024 * 1024)
    );
    assert_approx_eq(
        *snap0
            .ram_utilization_pct
            .as_option()
            .expect("RAM utilization should be available"),
        25.0,
        1e-9,
    );
    assert_eq!(snap0.swap_total_bytes, 0);
    assert_eq!(snap0.swap_used_bytes, 0);
    assert_eq!(snap0.swap_free_bytes, 0);
    assert_eq!(
        snap0.swap_utilization_pct,
        MetricAvailability::Unavailable(UnavailableReason::NotApplicable)
    );

    let snap1 = collector
        .collect(&mut source)
        .expect("memory tick 1 should succeed");
    assert_approx_eq(
        *snap1
            .ram_utilization_pct
            .as_option()
            .expect("RAM utilization should be available"),
        75.0,
        1e-9,
    );
    assert_eq!(
        snap1.ram_available_bytes,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    assert_eq!(snap1.swap_total_bytes, 8 * 1024 * 1024 * 1024);
    assert_eq!(snap1.swap_used_bytes, 2 * 1024 * 1024 * 1024);
    assert_eq!(snap1.swap_free_bytes, 6 * 1024 * 1024 * 1024);
    assert_approx_eq(
        *snap1
            .swap_utilization_pct
            .as_option()
            .expect("swap utilization should be available"),
        25.0,
        1e-9,
    );
}

// ---------------------------------------------------------------------------
// 3. Disk Collector Tests
// ---------------------------------------------------------------------------

#[test]
fn disk_collector_computes_capacity_io_rates_resets_and_prunes_unmounted_volumes() {
    let mut collector = DiskCollector::new();
    let make_disk = |mount: &str, total: u64, avail: u64, io: Option<(u64, u64)>| RawDiskReading {
        name: format!("dev-{mount}"),
        mount_point: mount.to_owned(),
        file_system: "NTFS".to_owned(),
        kind: "SSD".to_owned(),
        is_removable: false,
        total_bytes: total,
        available_bytes: avail,
        io_counters: io,
    };

    let mut source = FakeDiskSource::from_ticks(vec![
        // Tick 0: C:\ with I/O counters, D:\ without I/O counters, Z:\ with total == 0
        Ok(vec![
            make_disk("C:\\", 1000, 250, Some((1000, 2000))),
            make_disk("D:\\", 500, 500, None),
            make_disk("Z:\\", 0, 0, None),
        ]),
        // Tick 1 (dt = 2s): C:\ advances (+4000 read, +1000 write) => 2000 B/s read, 500 B/s write
        Ok(vec![make_disk("C:\\", 1000, 200, Some((5000, 3000)))]),
        // Tick 2 (dt = 1s): C:\ read counter resets (5000 -> 500), write advances (3000 -> 3500)
        Ok(vec![make_disk("C:\\", 1000, 200, Some((500, 3500)))]),
        // Tick 3 (dt = 1s): C:\ unmounted (empty list) -> tracked state pruned
        Ok(vec![]),
        // Tick 4 (dt = 1s): C:\ remounted -> must be WarmingUp, not computed from stale tick 2 baseline
        Ok(vec![make_disk("C:\\", 1000, 200, Some((9999, 9999)))]),
    ]);

    // Tick 0
    let snap0 = collector
        .collect(&mut source, None)
        .expect("disk tick 0 should succeed");
    assert_eq!(snap0.volumes.len(), 3);

    let vol_c = &snap0.volumes[0];
    assert_eq!(vol_c.mount_point, "C:\\");
    assert_eq!(vol_c.used_bytes, 750);
    assert_approx_eq(*vol_c.utilization_pct.as_option().unwrap(), 75.0, 1e-9);
    assert_eq!(vol_c.read_bytes_total, MetricAvailability::Available(1000));
    assert_eq!(
        vol_c.written_bytes_total,
        MetricAvailability::Available(2000)
    );
    assert_eq!(
        vol_c.read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(
        vol_c.write_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );

    let vol_d = &snap0.volumes[1];
    assert_eq!(vol_d.mount_point, "D:\\");
    assert_eq!(
        vol_d.read_bytes_total,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    assert_eq!(
        vol_d.written_bytes_total,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    assert_eq!(
        vol_d.read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );
    assert_eq!(
        vol_d.write_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );

    let vol_z = &snap0.volumes[2];
    assert_eq!(vol_z.mount_point, "Z:\\");
    assert_eq!(
        vol_z.utilization_pct,
        MetricAvailability::Unavailable(UnavailableReason::NotApplicable)
    );

    // Tick 1: exact B/s
    let snap1 = collector
        .collect(&mut source, Some(Duration::from_secs(2)))
        .expect("disk tick 1 should succeed");
    assert_approx_eq(
        *snap1.volumes[0]
            .read_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        2000.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.volumes[0]
            .write_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        500.0,
        1e-9,
    );

    // Tick 2: read counter reset, write normal
    let snap2 = collector
        .collect(&mut source, Some(Duration::from_secs(1)))
        .expect("disk tick 2 should succeed");
    assert_eq!(
        snap2.volumes[0].read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::CounterReset)
    );
    assert_approx_eq(
        *snap2.volumes[0]
            .write_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        500.0,
        1e-9,
    );

    // Tick 3: unmount C:\
    let snap3 = collector
        .collect(&mut source, Some(Duration::from_secs(1)))
        .expect("disk tick 3 should succeed");
    assert!(snap3.volumes.is_empty());

    // Tick 4: remount C:\ -> pruned state means WarmingUp
    let snap4 = collector
        .collect(&mut source, Some(Duration::from_secs(1)))
        .expect("disk tick 4 should succeed");
    assert_eq!(
        snap4.volumes[0].read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(
        snap4.volumes[0].write_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
}

// ---------------------------------------------------------------------------
// 4. Network Collector Tests
// ---------------------------------------------------------------------------

#[test]
fn network_collector_computes_rates_handles_resets_and_prunes_disappeared_interfaces() {
    let mut collector = NetworkCollector::new();
    let net = |name: &str, rx: u64, tx: u64| RawNetworkReading {
        name: name.to_owned(),
        total_received: rx,
        total_transmitted: tx,
    };

    let mut source = FakeNetworkSource::from_ticks(vec![
        // Tick 0: baseline for eth0 and wlan0
        Ok(vec![net("eth0", 1_000, 2_000), net("wlan0", 500, 500)]),
        // Tick 1 (500ms): eth0 +1000 rx / +500 tx => 2000 / 1000 B/s; wlan0 +250 rx / +750 tx => 500 / 1500 B/s
        Ok(vec![net("eth0", 2_000, 2_500), net("wlan0", 750, 1_250)]),
        // Tick 2 (2000ms): eth0 +8000 rx / +4000 tx => 4000 / 2000 B/s; wlan0 disappears
        Ok(vec![net("eth0", 10_000, 6_500)]),
        // Tick 3 (1000ms): eth0 rx resets 10_000 -> 100 (CounterReset), tx advances +1000 => 1000 B/s
        Ok(vec![net("eth0", 100, 7_500)]),
        // Tick 4 (1000ms): eth0 recovers cleanly (100 -> 1100 => 1000 B/s); wlan0 reappears (WarmingUp)
        Ok(vec![net("eth0", 1_100, 8_500), net("wlan0", 5_000, 5_000)]),
    ]);

    // Tick 0: WarmingUp
    let snap0 = collector
        .collect(&mut source, None)
        .expect("network tick 0 should succeed");
    assert_eq!(
        snap0.total_rx_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(
        snap0.total_tx_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );

    // Tick 1: 500ms elapsed
    let snap1 = collector
        .collect(&mut source, Some(Duration::from_millis(500)))
        .expect("network tick 1 should succeed");
    assert_approx_eq(
        *snap1.interfaces[0]
            .download_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        2000.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.interfaces[0]
            .upload_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        1000.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.interfaces[1]
            .download_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        500.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.interfaces[1]
            .upload_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        1500.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.total_rx_rate_bytes_per_sec.as_option().unwrap(),
        2500.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.total_tx_rate_bytes_per_sec.as_option().unwrap(),
        2500.0,
        1e-9,
    );

    // Tick 2: 2000ms elapsed, wlan0 removed
    let snap2 = collector
        .collect(&mut source, Some(Duration::from_millis(2000)))
        .expect("network tick 2 should succeed");
    assert_eq!(snap2.interfaces.len(), 1);
    assert_approx_eq(
        *snap2.total_rx_rate_bytes_per_sec.as_option().unwrap(),
        4000.0,
        1e-9,
    );
    assert_approx_eq(
        *snap2.total_tx_rate_bytes_per_sec.as_option().unwrap(),
        2000.0,
        1e-9,
    );

    // Tick 3: eth0 RX counter reset (10_000 -> 100)
    let snap3 = collector
        .collect(&mut source, Some(Duration::from_millis(1000)))
        .expect("network tick 3 should succeed");
    assert_eq!(
        snap3.interfaces[0].download_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::CounterReset)
    );
    assert_eq!(
        snap3.total_rx_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::CounterReset)
    );
    assert_approx_eq(
        *snap3.total_tx_rate_bytes_per_sec.as_option().unwrap(),
        1000.0,
        1e-9,
    );

    // Tick 4: eth0 recovers cleanly; reappeared wlan0 starts fresh as WarmingUp
    let snap4 = collector
        .collect(&mut source, Some(Duration::from_millis(1000)))
        .expect("network tick 4 should succeed");
    assert_eq!(snap4.interfaces.len(), 2);
    assert_approx_eq(
        *snap4.interfaces[0]
            .download_rate_bytes_per_sec
            .as_option()
            .unwrap(),
        1000.0,
        1e-9,
    );
    assert_eq!(
        snap4.interfaces[1].download_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(
        snap4.interfaces[1].upload_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_approx_eq(
        *snap4.total_rx_rate_bytes_per_sec.as_option().unwrap(),
        1000.0,
        1e-9,
    );
}

// ---------------------------------------------------------------------------
// 5. Process Collector Tests
// ---------------------------------------------------------------------------

#[test]
fn process_collector_normalizes_cpu_sorts_deterministically_and_handles_pid_reuse() {
    let mut collector = ProcessCollector::new(Duration::from_millis(200));
    let proc_row =
        |pid: u32, name: &str, raw_cpu: f32, rss: u64, virt: u64, io: Option<(u64, u64)>| {
            RawProcessReading {
                pid,
                name: name.to_owned(),
                status: "Run".to_owned(),
                raw_cpu_pct: raw_cpu,
                memory_rss_bytes: rss,
                virtual_memory_bytes: virt,
                io_counters: io,
            }
        };

    let mut source = FakeProcessSource::from_ticks(vec![
        // Tick 0: baseline (WarmingUp)
        Ok(vec![
            proc_row(100, "beta", 200.0, 100, 9_000, Some((1000, 500))),
            proc_row(200, "Alpha", 400.0, 500, 1_000, Some((2000, 1000))),
            proc_row(50, "gamma", 500.0, 200, 5_000, None),
        ]),
        // Tick 1 (dt = 1s, 4 logical cores):
        // pid 50: raw 500 / 4 = 125 -> clamped 100.0%
        // pid 200: raw 200 / 4 = 50.0%
        // pid 100: raw 80 / 4 = 20.0%, io +2000 read / +1000 write => 2000 / 1000 B/s
        Ok(vec![
            proc_row(100, "beta", 80.0, 100, 9_000, Some((3000, 1500))),
            proc_row(200, "Alpha", 200.0, 500, 1_000, Some((2500, 1250))),
            proc_row(50, "gamma", 500.0, 200, 5_000, None),
        ]),
        // Tick 2 (dt = 1s): pid 100 disappears -> pruned
        Ok(vec![proc_row(
            200,
            "Alpha",
            100.0,
            500,
            1_000,
            Some((3000, 1500)),
        )]),
        // Tick 3 (dt = 1s): pid 100 reused by a new process "reused_worker" -> must be WarmingUp for I/O
        Ok(vec![
            proc_row(100, "reused_worker", 40.0, 300, 2_000, Some((50, 25))),
            proc_row(200, "Alpha", 100.0, 500, 1_000, Some((3500, 1750))),
        ]),
    ]);

    // Tick 0: WarmingUp
    let snap0 = collector
        .collect(&mut source, None, 4, ProcessSortBy::Cpu)
        .expect("process tick 0 should succeed");
    assert_eq!(snap0.total_process_count, 3);
    for entry in &snap0.processes {
        assert_eq!(
            entry.cpu_utilization_pct,
            MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
        );
    }

    // Tick 1: CPU normalization + physical RSS vs virtual memory separation + sorting
    let snap1 = collector
        .collect(
            &mut source,
            Some(Duration::from_secs(1)),
            4,
            ProcessSortBy::Cpu,
        )
        .expect("process tick 1 should succeed");
    assert_eq!(snap1.sorted_by, ProcessSortBy::Cpu);
    let pids_by_cpu: Vec<u32> = snap1.processes.iter().map(|p| p.pid).collect();
    assert_eq!(pids_by_cpu, vec![50, 200, 100]);

    assert_approx_eq(
        *snap1.processes[0].cpu_utilization_pct.as_option().unwrap(),
        100.0,
        1e-9,
    );
    assert_approx_eq(
        *snap1.processes[0].cpu_raw_core_pct.as_option().unwrap(),
        500.0,
        1e-9,
    );
    assert_eq!(
        snap1.processes[0].disk_read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform)
    );

    let beta = &snap1.processes[2];
    assert_eq!(beta.pid, 100);
    assert_approx_eq(*beta.cpu_utilization_pct.as_option().unwrap(), 20.0, 1e-9);
    assert_eq!(beta.memory_rss_bytes, 100);
    assert_eq!(beta.virtual_memory_bytes, 9_000);
    assert_approx_eq(
        *beta.disk_read_rate_bytes_per_sec.as_option().unwrap(),
        2000.0,
        1e-9,
    );
    assert_approx_eq(
        *beta.disk_write_rate_bytes_per_sec.as_option().unwrap(),
        1000.0,
        1e-9,
    );

    // Deterministic sorting across Memory, Pid, Name
    let mut by_mem = snap1.processes.clone();
    ProcessSnapshot::sort_processes(&mut by_mem, ProcessSortBy::Memory);
    assert_eq!(
        by_mem.iter().map(|p| p.pid).collect::<Vec<_>>(),
        vec![200, 50, 100]
    );

    let mut by_pid = snap1.processes.clone();
    ProcessSnapshot::sort_processes(&mut by_pid, ProcessSortBy::Pid);
    assert_eq!(
        by_pid.iter().map(|p| p.pid).collect::<Vec<_>>(),
        vec![50, 100, 200]
    );

    let mut by_name = snap1.processes.clone();
    ProcessSnapshot::sort_processes(&mut by_name, ProcessSortBy::Name);
    assert_eq!(
        by_name.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        vec!["Alpha", "beta", "gamma"]
    );

    // Tick 2: pid 100 disappears
    let snap2 = collector
        .collect(
            &mut source,
            Some(Duration::from_secs(1)),
            4,
            ProcessSortBy::Pid,
        )
        .expect("process tick 2 should succeed");
    assert_eq!(snap2.total_process_count, 1);
    assert_eq!(snap2.processes.len(), 1);
    assert_eq!(snap2.processes[0].pid, 200);

    // Tick 3: pid 100 reused by "reused_worker" -> fresh WarmingUp, no CounterReset from old "beta"
    let snap3 = collector
        .collect(
            &mut source,
            Some(Duration::from_secs(1)),
            4,
            ProcessSortBy::Pid,
        )
        .expect("process tick 3 should succeed");
    assert_eq!(snap3.processes.len(), 2);
    let reused = &snap3.processes[0];
    assert_eq!(reused.pid, 100);
    assert_eq!(reused.name, "reused_worker");
    assert_eq!(
        reused.disk_read_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
    assert_eq!(
        reused.disk_write_rate_bytes_per_sec,
        MetricAvailability::Unavailable(UnavailableReason::WarmingUp)
    );
}

// ---------------------------------------------------------------------------
// 6. Collector Error Isolation & `to_metric_samples`
// ---------------------------------------------------------------------------

#[test]
fn failing_data_source_returns_collector_refresh_failed_error() {
    let mut cpu_collector = CpuCollector::default();
    let mut failing_cpu = FakeCpuSource::from_ticks(vec![Err(CollectorError::RefreshFailed {
        collector: "cpu",
        message: "simulated probe failure".to_owned(),
    })]);
    let err = cpu_collector
        .collect(&mut failing_cpu, None)
        .expect_err("failing CPU source should return error");
    assert!(matches!(
        err,
        CollectorError::RefreshFailed {
            collector: "cpu",
            ..
        }
    ));

    let mut mem_collector = MemoryCollector::new();
    let mut failing_mem = FakeMemorySource::from_ticks(vec![Err(CollectorError::RefreshFailed {
        collector: "memory",
        message: "simulated memory failure".to_owned(),
    })]);
    let err = mem_collector
        .collect(&mut failing_mem)
        .expect_err("failing memory source should return error");
    assert!(matches!(
        err,
        CollectorError::RefreshFailed {
            collector: "memory",
            ..
        }
    ));
}

#[test]
fn to_metric_samples_omits_unavailable_metrics_and_respects_process_cap_without_cmdline() {
    let snapshot = SystemSnapshot {
        timestamp_utc_ms: 1_700_000_000_000,
        timestamp_rfc3339: "2023-11-14T22:13:20Z".to_owned(),
        tick_number: 2,
        elapsed_ms: Some(1000),
        host: HostMetadata {
            hostname: MetricAvailability::Available("test-host".to_owned()),
            os_name: MetricAvailability::Available("Windows".to_owned()),
            os_version: MetricAvailability::Available("11".to_owned()),
            kernel_version: MetricAvailability::Available("10.0".to_owned()),
            architecture: "x86_64".to_owned(),
            uptime_seconds: MetricAvailability::Unavailable(UnavailableReason::UnsupportedPlatform),
        },
        cpu: MetricAvailability::Available(CpuSnapshot {
            brand: Some("Test CPU".to_owned()),
            vendor_id: Some("TestVendor".to_owned()),
            physical_cores: MetricAvailability::Available(2),
            logical_cores: 2,
            frequency_mhz: MetricAvailability::Available(3200),
            total_utilization_pct: MetricAvailability::Unavailable(UnavailableReason::WarmingUp),
            per_core_utilization_pct: vec![
                CoreCpuReading {
                    core_index: 0,
                    name: "cpu0".to_owned(),
                    utilization_pct: MetricAvailability::Available(45.0),
                    frequency_mhz: MetricAvailability::Available(3200),
                },
                CoreCpuReading {
                    core_index: 1,
                    name: "cpu1".to_owned(),
                    utilization_pct: MetricAvailability::Unavailable(UnavailableReason::WarmingUp),
                    frequency_mhz: MetricAvailability::Available(3200),
                },
            ],
        }),
        memory: MetricAvailability::Available(MemorySnapshot {
            ram_total_bytes: 16_000,
            ram_used_bytes: 8_000,
            ram_available_bytes: MetricAvailability::Unavailable(
                UnavailableReason::UnsupportedPlatform,
            ),
            ram_utilization_pct: MetricAvailability::Available(50.0),
            swap_total_bytes: 0,
            swap_used_bytes: 0,
            swap_free_bytes: 0,
            swap_utilization_pct: MetricAvailability::Unavailable(UnavailableReason::NotApplicable),
        }),
        disks: MetricAvailability::Available(DiskSnapshot {
            volumes: vec![DiskVolumeSnapshot {
                name: "nvme0".to_owned(),
                mount_point: "C:\\".to_owned(),
                file_system: "NTFS".to_owned(),
                kind: "SSD".to_owned(),
                is_removable: false,
                total_bytes: 1000,
                used_bytes: 400,
                available_bytes: 600,
                utilization_pct: MetricAvailability::Available(40.0),
                read_bytes_total: MetricAvailability::Unavailable(
                    UnavailableReason::UnsupportedPlatform,
                ),
                written_bytes_total: MetricAvailability::Unavailable(
                    UnavailableReason::UnsupportedPlatform,
                ),
                read_rate_bytes_per_sec: MetricAvailability::Unavailable(
                    UnavailableReason::UnsupportedPlatform,
                ),
                write_rate_bytes_per_sec: MetricAvailability::Unavailable(
                    UnavailableReason::UnsupportedPlatform,
                ),
            }],
        }),
        networks: MetricAvailability::Available(NetworkSnapshot {
            interfaces: vec![NetworkInterfaceSnapshot {
                name: "Ethernet".to_owned(),
                received_bytes_total: 100,
                transmitted_bytes_total: 200,
                download_rate_bytes_per_sec: MetricAvailability::Unavailable(
                    UnavailableReason::WarmingUp,
                ),
                upload_rate_bytes_per_sec: MetricAvailability::Available(50.0),
            }],
            total_rx_rate_bytes_per_sec: MetricAvailability::Unavailable(
                UnavailableReason::WarmingUp,
            ),
            total_tx_rate_bytes_per_sec: MetricAvailability::Available(50.0),
        }),
        processes: MetricAvailability::Available(ProcessSnapshot {
            total_process_count: 3,
            sorted_by: ProcessSortBy::Cpu,
            processes: vec![
                ProcessEntry {
                    pid: 1,
                    name: "top_cpu".to_owned(),
                    status: "Run".to_owned(),
                    cpu_utilization_pct: MetricAvailability::Available(90.0),
                    cpu_raw_core_pct: MetricAvailability::Available(180.0),
                    memory_rss_bytes: 100,
                    virtual_memory_bytes: 500,
                    disk_read_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                    disk_write_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                },
                ProcessEntry {
                    pid: 2,
                    name: "top_mem".to_owned(),
                    status: "Sleep".to_owned(),
                    cpu_utilization_pct: MetricAvailability::Available(5.0),
                    cpu_raw_core_pct: MetricAvailability::Available(10.0),
                    memory_rss_bytes: 9000,
                    virtual_memory_bytes: 12000,
                    disk_read_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                    disk_write_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                },
                ProcessEntry {
                    pid: 3,
                    name: "idle_proc".to_owned(),
                    status: "Sleep".to_owned(),
                    cpu_utilization_pct: MetricAvailability::Available(1.0),
                    cpu_raw_core_pct: MetricAvailability::Available(2.0),
                    memory_rss_bytes: 50,
                    virtual_memory_bytes: 100,
                    disk_read_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                    disk_write_rate_bytes_per_sec: MetricAvailability::Unavailable(
                        UnavailableReason::WarmingUp,
                    ),
                },
            ],
        }),
        issues: vec![],
    };

    let samples = snapshot.to_metric_samples(1);

    // Unavailable metrics must be completely omitted (zero synthetic 0.0 rows)
    let names: Vec<&str> = samples.iter().map(|s| s.metric_name.as_str()).collect();
    assert!(!names.contains(&"system.uptime"));
    assert!(!names.contains(&"cpu.total.utilization"));
    assert!(!names.contains(&"memory.ram.available"));
    assert!(!names.contains(&"memory.swap.utilization"));
    assert!(!names.contains(&"disk.io.read_rate"));
    assert!(!names.contains(&"disk.io.write_rate"));
    assert!(!names.contains(&"network.rx.rate"));

    // Only core:0 should be emitted (core:1 was WarmingUp)
    let core_samples: Vec<&str> = samples
        .iter()
        .filter(|s| s.metric_name == "cpu.core.utilization")
        .map(|s| s.scope_id.as_str())
        .collect();
    assert_eq!(core_samples, vec!["core:0"]);

    // persist_top_processes = 1 selects union of top 1 CPU (pid 1) and top 1 RAM (pid 2), omitting pid 3
    let proc_samples: Vec<_> = samples
        .iter()
        .filter(|s| s.scope_type == ScopeType::Process)
        .collect();
    assert!(proc_samples.iter().any(|s| s.scope_id == "1"));
    assert!(proc_samples.iter().any(|s| s.scope_id == "2"));
    assert!(!proc_samples.iter().any(|s| s.scope_id == "3"));

    // Privacy invariant: metadata_json contains only name and status (no cmdline/env)
    for sample in proc_samples {
        let meta_str = sample
            .metadata_json
            .as_deref()
            .expect("process sample should include metadata_json");
        let parsed: serde_json::Value =
            serde_json::from_str(meta_str).expect("metadata_json should be valid JSON");
        let obj = parsed.as_object().expect("metadata should be JSON object");
        assert_eq!(obj.len(), 2);
        assert!(obj.contains_key("name"));
        assert!(obj.contains_key("status"));
    }

    // persist_top_processes = 0 omits all process rows
    let no_proc_samples = snapshot.to_metric_samples(0);
    assert!(
        no_proc_samples
            .iter()
            .all(|s| s.scope_type != ScopeType::Process)
    );
}

// ---------------------------------------------------------------------------
// 7. Live Host Smoke Test
// ---------------------------------------------------------------------------

#[test]
fn live_host_sampling_engine_one_shot_smoke_test() {
    let mut engine = SamplingEngine::new(CollectorsConfig::default(), ProcessSortBy::Cpu)
        .expect("SamplingEngine should initialize on live host");

    let snapshot = engine.sample_one_shot(Duration::from_millis(250));

    let cpu = snapshot
        .cpu
        .as_option()
        .expect("CPU snapshot should be available on live host");
    assert!(cpu.logical_cores >= 1, "expected at least 1 logical core");
    assert!(
        cpu.total_utilization_pct.is_available(),
        "expected warmed-up total CPU utilization to be available, got {:?}",
        cpu.total_utilization_pct
    );

    let mem = snapshot
        .memory
        .as_option()
        .expect("Memory snapshot should be available on live host");
    assert!(mem.ram_total_bytes > 0, "expected ram_total_bytes > 0");

    let procs = snapshot
        .processes
        .as_option()
        .expect("Process snapshot should be available on live host");
    assert!(
        procs.total_process_count > 0,
        "expected total_process_count > 0"
    );
}
