# PULSE — Metrics, Units & Analytics Semantics

> **Status:** Phase 2 — Collectors & Live CLI Implemented  
> **Product Source of Truth:** `PULSE-PRD.prd` (§8, §12, §14)

---

## 1. Core Correctness Principles

1. **Explicit Availability (Never Fabricate Zero):**
   Every live metric value is wrapped in `MetricAvailability<T>`:
   ```rust
   pub enum MetricAvailability<T> {
       Available(T),
       Unavailable(UnavailableReason),
   }

   pub enum UnavailableReason {
       WarmingUp,           // First tick; delta-based metric requires >= 2 samples
       UnsupportedPlatform, // OS lacks a reliable public API for this metric
       PermissionDenied,    // Insufficient privileges for non-elevated user
       CounterReset,        // Cumulative counter wrapped or interface/device reset
       CollectorError,      // Isolated transient probe failure
       NotApplicable,       // Denominator is 0 (e.g., swap utilization when swap is disabled)
       DisabledByConfig,    // Collector disabled in pulse.toml
   }
   ```
   - Live views (`pulse`, `pulse status`, `pulse doctor`) display `Unavailable` explicitly (e.g., `N/A (warming up)`, `N/A (unsupported)`).
   - SQLite `metric_samples` persists **only** `Available(f64)` rows so historical `MIN`, `MAX`, `AVG`, and percentiles are never skewed by sentinel `0` or `-1` values.

2. **Canonical Storage Units vs. Display Formatting:**
   - **Storage & Exports (SQLite, JSON, CSV):** Always store canonical base units (`Percent`, `Bytes`, `BytesPerSecond`, `Seconds`, `Count`) as IEEE-754 `f64` (exact integer precision up to `2^53` bytes = `9 PiB`).
   - **Human Display (TUI & Text CLI):**
     - Memory, Swap, and Disk Capacity use **IEC binary prefixes** (base `1024`): `B`, `KiB`, `MiB`, `GiB`, `TiB` (never ambiguous `GB`).
     - Throughput (Disk I/O and Network) uses **IEC binary byte rates**: `B/s`, `KiB/s`, `MiB/s`, `GiB/s`.
     - Utilization uses `0.0%`–`100.0%` with 1 decimal place.

3. **Timestamp Policy:**
   - All persisted timestamps (`timestamp_utc`, `acknowledged_at`) are stored as **UTC Unix epoch milliseconds (`i64`)**.
   - JSON and CSV exports format timestamps as **RFC 3339 UTC** (e.g., `2026-12-17T12:45:00.000Z`).
   - Conversion to local system timezone via `jiff::Zoned` occurs **only** at the human display layer (TUI and text CLI).

---

## 2. Rate, Warm-Up & Counter-Reset Semantics

### Monotonic Rate Calculation
All byte-rate metrics (`network.rx.rate`, `network.tx.rate`, `disk.io.read_rate`, `disk.io.write_rate`, `process.io.*`) are computed strictly from cumulative counters and a monotonic `std::time::Instant` clock (`dt_secs > 0.0`), making rates immune to NTP or manual wall-clock jumps:

$$\text{rate (B/s)} = \frac{\text{counter}_{t_1} - \text{counter}_{t_0}}{\Delta t_{\text{mono}}}$$

### Tick-0 Warm-Up Rule (FR-02)
- **Live TUI & `pulse watch`:** Tick 0 captures baseline CPU ticks and cumulative byte counters. CPU utilization and all rate metrics emit `Unavailable(WarmingUp)`. First valid utilization and rate values appear on Tick 1 (`t >= sampling_interval_ms`).
- **One-Shot `pulse status`:** Captures baseline refresh `t0`, sleeps `max(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL, 250ms)`, then captures measurement refresh `t1` using measured monotonic `dt` so one-shot output reports accurate CPU utilization and throughput immediately.

### Counter Resets & Dynamic Devices (FR-05)
- If `counter_t1 < counter_t0` (counter wrap, driver reload, NIC reconnect, or PID reuse), `RateCalculator` emits `Unavailable(CounterReset)` for that single interval and re-anchors the baseline to `counter_t1`.
- Unmounted disks and removed network interfaces are pruned via `refresh(true)`; newly attached devices/interfaces begin with `Unavailable(WarmingUp)` for one tick.

---

## 3. Canonical Metric Catalog

| Metric Name | Scope Type | Scope ID Example | Unit | Source / Formula | Tick-0 Behavior | Platform Support (Win / Linux / macOS) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `system.uptime` | `global` | `system` | `Seconds` | `System::uptime()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `cpu.total.utilization` | `global` | `system` | `Percent` | `System::global_cpu_usage()` clamped `0.0..=100.0` | `WarmingUp` | Win ✅ / Linux ✅ / macOS ✅ |
| `cpu.core.utilization` | `cpu_core` | `core:0` | `Percent` | `Cpu::cpu_usage()` per logical core clamped `0.0..=100.0` | `WarmingUp` | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.ram.total` | `global` | `system` | `Bytes` | `System::total_memory()` (physical RAM only) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.ram.used` | `global` | `system` | `Bytes` | `System::used_memory()` (physical RAM in use) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.ram.available` | `global` | `system` | `Bytes` | `System::available_memory()` (immediately allocatable physical RAM) | Available | Win ✅ / Linux ✅ / macOS ⚠️ (approx. w/ compression) |
| `memory.ram.utilization` | `global` | `system` | `Percent` | `(used / total) * 100.0` (`NotApplicable` if `total == 0`) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.swap.total` | `global` | `system` | `Bytes` | `System::total_swap()` (pagefile on Windows, swap on Linux/macOS) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.swap.used` | `global` | `system` | `Bytes` | `System::used_swap()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `memory.swap.utilization` | `global` | `system` | `Percent` | `(swap_used / swap_total) * 100.0` (`NotApplicable` if `swap_total == 0`) | Available / `NotApplicable` | Win ✅ / Linux ✅ / macOS ✅ |
| `disk.space.total` | `disk` | `C:\` or `/` | `Bytes` | `Disk::total_space()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `disk.space.available` | `disk` | `C:\` or `/` | `Bytes` | `Disk::available_space()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `disk.space.used` | `disk` | `C:\` or `/` | `Bytes` | `total.saturating_sub(available)` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `disk.space.utilization` | `disk` | `C:\` or `/` | `Percent` | `(used / total) * 100.0` (`NotApplicable` if `total == 0`) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `disk.io.read_rate` | `disk` | `C:\` or `/` | `BytesPerSecond` | `Δ(Disk::usage().total_read_bytes) / dt` | `WarmingUp` | Win ⚠️ (local vols) / Linux ⚠️ (`/proc/diskstats`) / macOS ❌ (`UnsupportedPlatform`) |
| `disk.io.write_rate` | `disk` | `C:\` or `/` | `BytesPerSecond` | `Δ(Disk::usage().total_written_bytes) / dt` | `WarmingUp` | Win ⚠️ (local vols) / Linux ⚠️ (`/proc/diskstats`) / macOS ❌ (`UnsupportedPlatform`) |
| `network.rx.rate` | `network` | `Ethernet` / `eth0` | `BytesPerSecond` | `Δ(NetworkData::total_received()) / dt` | `WarmingUp` | Win ✅ / Linux ✅ / macOS ✅ |
| `network.tx.rate` | `network` | `Ethernet` / `eth0` | `BytesPerSecond` | `Δ(NetworkData::total_transmitted()) / dt` | `WarmingUp` | Win ✅ / Linux ✅ / macOS ✅ |
| `network.rx.total` | `network` | `Ethernet` / `eth0` | `Bytes` | `NetworkData::total_received()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `network.tx.total` | `network` | `Ethernet` / `eth0` | `Bytes` | `NetworkData::total_transmitted()` | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `process.cpu.utilization` | `process` | `{pid}` | `Percent` | `(Process::cpu_usage() / logical_cpus) ` clamped `0.0..=100.0` (total-machine share; live view also exposes raw core-relative `cpu_core_pct`) | `WarmingUp` | Win ✅ / Linux ✅ / macOS ✅ |
| `process.memory.rss` | `process` | `{pid}` | `Bytes` | `Process::memory()` (Working Set on Windows, RSS on Linux/macOS — never virtual address reservation) | Available | Win ✅ / Linux ✅ / macOS ✅ |
| `process.io.read_rate` | `process` | `{pid}` | `BytesPerSecond` | `Δ(Process::disk_usage().total_read_bytes) / dt` | `WarmingUp` | Win ⚠️ (all handle I/O) / Linux ⚠️ (own user) / macOS ❌ (`UnsupportedPlatform`) |
| `process.io.write_rate` | `process` | `{pid}` | `BytesPerSecond` | `Δ(Process::disk_usage().total_written_bytes) / dt` | `WarmingUp` | Win ⚠️ (all handle I/O) / Linux ⚠️ (own user) / macOS ❌ (`UnsupportedPlatform`) |

### Memory Semantic Guard (FR-03)
- **Never** label Windows committed virtual memory (`CommitTotal` / `Process::virtual_memory()`) as physical RAM.
- Process `virtual_memory` may be shown only if explicitly labeled `Virtual` in detail views, never mixed into physical RAM totals or `process.memory.rss`.

### Privacy & Process Persistence Policy (FR-08 & §14 Privacy)
- **Live memory:** All visible processes are enumerated and sortable by CPU or physical memory in the TUI and `pulse status`.
- **SQLite persistence:** To prevent unbounded database growth (300+ processes × multiple metrics/tick), SQLite persists the deduplicated union of the **Top N processes by CPU** and **Top N processes by physical RAM** (`persist_top_processes = 10` default; configurable to `0` to disable).
- **Privacy:** `metadata_json` stores `{"name": "<process_name>", "status": "<status>"}` only — command-line arguments and environment variables are not collected or persisted by default.

### Platform Limitations & Behavior
- **Windows 11 (Primary Verified Target):**
  - Physical RAM is strictly separated from pagefile (`memory.swap.*`) and per-process virtual address reservations (`virtual_memory_bytes`).
  - `process.io.*` relies on `GetProcessIoCounters`, which aggregates all handle I/O (files, pipes, and sockets), not strictly physical block-device I/O.
  - UNC network mounts (`\\...`) and pseudo filesystems emit `Unavailable(UnsupportedPlatform)` for `disk.io.*`.
- **Linux (Secondary Target):**
  - `/proc/diskstats` does not expose per-mount counters for container `overlayfs`, pseudo filesystems (`tmpfs`, `devtmpfs`, `squashfs`, `proc`, `sysfs`), or network filesystems (`nfs`, `nfs4`, `cifs`, `smbfs`, `9p`, `fuse.sshfs`); these emit `Unavailable(UnsupportedPlatform)`.
  - Reading `/proc/[pid]/io` across users is restricted by kernel permissions for non-root processes.
  - `memory.ram.available` accounts for reclaimable Linux VFS page cache in addition to free pages.
- **macOS (Best-Effort Target):**
  - Unprivileged disk I/O (`disk.io.*`) and process I/O (`process.io.*`) are explicitly marked `Unavailable(UnsupportedPlatform)` rather than reporting zeroed counters.
  - `memory.ram.available` is an approximation due to macOS memory compression.

---

## 4. Analytics & Alert Evaluation Semantics (FR-09, FR-10)

### Historical Range Summaries (`pulse history`)
For a queried `(metric_name, scope_id)` over `[from_utc, to_utc]`:
- **`count`**: Number of `Available` samples in window (if `0`, report empty window cleanly without fabricating statistics).
- **`min`, `max`, `mean`**: Exact min, max, and arithmetic mean.
- **`p50`, `p95`, `p99`**: Nearest-rank / linear-interpolated percentiles over sorted sample values.
- **`trend_per_hour`**: Ordinary least squares (OLS) linear slope over `(timestamp_hours, value)` when `count >= 2`, indicating upward/downward drift (e.g., gradual memory leak detection).

### Rolling Baseline & Explainable Anomaly Score
- Maintained per `(metric_name, scope_id)` in a fixed-capacity ring buffer of `W = baseline_window_samples` (default `30`).
- **Minimum baseline gate:** Anomaly scoring is inactive until `baseline_count >= min_baseline_samples` (default `15`).
- **Baseline statistics:** Simple Moving Average ($\mu_{t-1}$) and Welford sample standard deviation ($\sigma_{t-1}$) computed strictly over the trailing window **excluding** the current observation $x_t$ so a sudden spike does not dilute its own baseline.
- **Noise floor ($\sigma_{\min}$):** Prevents false infinite z-scores on flat metrics (e.g., constant disk usage):
  - `Percent`: `1.0%`
  - `Bytes`: `16 MiB` (`16_777_216.0`)
  - `BytesPerSecond`: `64 KiB/s` (`65_536.0`)
- **Anomaly Score:**
  $$z = \frac{|x_t - \mu_{t-1}|}{\max(\sigma_{t-1}, \sigma_{\min})}$$
- Flagged when `baseline_count >= min_baseline_samples` and $z \ge z_{\text{threshold}}$ (default `3.0`).
- **Mandatory Explanation Format:** Every anomaly event includes a plain-English reason, e.g.:
  > `cpu.total.utilization reached 94.2% (+3.8σ above 30-sample baseline mean 28.4%, σ=17.3%)`

### Alert State Machine (Thresholds, Hysteresis & Cooldown)
Each `(rule_id, scope_id)` tracks state `Normal | Firing { severity, last_emitted_utc }`:
1. **Trigger:** Fires when `observed_value >= trigger_threshold` (optionally sustained for `sustain_samples`, default `1`).
2. **Hysteresis (Anti-Flapping):** A firing upper-bound alert clears back to `Normal` only when `observed_value <= (trigger_threshold - hysteresis_margin)` (e.g., CPU Critical triggers at `>= 90.0%` and clears at `<= 85.0%` with `5.0%` hysteresis).
3. **Cooldown & Escalation:** After emitting an `AlertEvent`, duplicate alerts for the same `(rule_id, scope_id)` are suppressed until `cooldown_secs` (default `300s`) elapses **after** clearing — except on **severity escalation** (e.g., `Warning -> Critical`), which emits immediately so critical regressions are never masked by a warning cooldown.
