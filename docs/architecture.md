# PULSE — System Architecture

> **Status:** Phase 0 — Discovery & Architecture (Approved Design Baseline)  
> **Product Source of Truth:** `PULSE-PRD.prd`

---

## 1. System Overview & Product Boundaries

**PULSE (System Resource Intelligence)** is a lightweight, local-first, cross-platform system monitoring and resource analysis tool written in stable Rust, exposing both a **CLI** and a **TUI**.

### In-Scope (MVP)
- Live collection of available CPU, physical memory/swap, disk capacity (and throughput where reliably supported), network interface rates, and process metrics.
- Responsive terminal UI (`ratatui` + `crossterm`) with Overview, Processes, Disks, Network, Alerts, and Help screens, resize handling, and small-terminal fallback.
- Local SQLite historical persistence with versioned migrations, bounded retention, and graceful degradation.
- Historical range summaries (`min`, `max`, `mean`, `p50`, `p95`, `p99`, linear trend slope), rolling baselines, explainable anomaly scoring, and threshold alerts with hysteresis and cooldown.
- Explicit CSV and JSON export on user demand.
- TOML configuration with safe defaults and actionable validation errors.

### Explicit Non-Goals (MVP)
- No cloud telemetry, remote fleet monitoring, or outbound network transmission by default.
- No kernel drivers or mandatory administrator/root privileges.
- No process termination or system mutation controls.
- No web dashboard.
- No machine-learning claims (all analytics are transparent, rule-based, and statistically explainable).
- No claims of universal hardware sensor support (temperatures, fans, GPUs).
- No persistence of process command-line arguments (`cmd`), environment variables (`environ`), file contents, or keystrokes by default.

---

## 2. Verified Environment & Toolchain Baseline

Inspected locally during Phase 0 on `d:\PULSE`:

| Property | Verified Value |
| :--- | :--- |
| **Host OS** | Microsoft Windows 11 Pro `10.0.26300` (64-bit) |
| **Git** | `git version 2.55.0.windows.2` (`d:\PULSE` not yet initialized; `git init` in Phase 1) |
| **Rust Compiler** | `rustc 1.100.1 (20ddd0171 2026-11-25)`, LLVM `23.1.5` |
| **Cargo** | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| **Active Toolchain** | `stable-x86_64-pc-windows-gnu` (default) |
| **Secondary Toolchain** | `stable-x86_64-pc-windows-msvc` (no Visual Studio C++ Build Tools / `vswhere.exe` installed) |
| **C Compiler (`cc` crate)** | WinLibs MinGW-w64 `gcc.exe 16.2.0` (`x86_64-ucrt-posix-seh`, r3) on `$PATH` |
| **Rust Edition / MSRV** | Edition `2024`, `rust-version = "1.95"` (set by `sysinfo 0.40.5`) |

### Environment Notes
- Rust's bundled `rust-mingw` self-contained `x86_64-w64-mingw32-gcc.exe` is linker-only (`GCC-WARNING.txt`); WinLibs `gcc.exe 16.2.0` on `$PATH` enables static C compilation for `rusqlite`'s `bundled` SQLite amalgamation on `x86_64-pc-windows-gnu`.
- **Phase 1 Setup Action:** `rustfmt` (`1.11.0`) and `clippy` (`0.1.100`) are currently installed on `stable-x86_64-pc-windows-msvc`, not on the active `stable-x86_64-pc-windows-gnu` toolchain. Phase 1 begins by running:
  ```powershell
  rustup component add rustfmt clippy --toolchain stable-x86_64-pc-windows-gnu
  ```
- GitHub Actions CI will validate `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, and `x86_64-unknown-linux-gnu`.

---

## 3. Resolved Phase 0 Architecture Decisions (PRD §19)

| Decision Area | Choice | Rationale |
| :--- | :--- | :--- |
| **Cargo Layout** | Single Cargo package (`src/lib.rs` + `src/main.rs`) | Clean module boundaries without premature workspace overhead; `lib.rs` exposes modules cleanly to `tests/` and `benches/`. Split only if binary/library reuse justifies it later. |
| **Telemetry Backend** | `sysinfo 0.40.5` behind PULSE `Collector` traits | Portable CPU, memory, swap, disks, networks, and processes behind a thin OS-isolating trait boundary. Unsupported metrics are marked `Unavailable` rather than zeroed; native probes can be added per-trait later without touching callers. |
| **SQLite Driver** | `rusqlite 0.44.0` (`features = ["bundled"]`) | Chosen over `sqlx` to avoid pulling an async runtime and connection-pool overhead for a single-writer local DB. Static `bundled` SQLite guarantees consistent WAL, JSON, and `incremental_vacuum` support across Windows, Linux, and macOS. |
| **Concurrency Model** | `std::thread` + bounded `std::sync::mpsc::sync_channel` | Chosen over `tokio`. All PULSE workloads (OS syscalls, SQLite WAL writes, crossterm polling, ratatui rendering) are synchronous/blocking. Avoiding `tokio` minimizes observer CPU/RAM overhead, binary size, and compile time. |
| **TUI Stack** | `ratatui 0.30.2` + `crossterm 0.29` | Modern `ratatui::init()` / `ratatui::restore()` lifecycle with panic hook, `TestBackend` for deterministic headless UI testing, and explicit `KeyEventKind::Press` filtering for Windows. |
| **CLI & Config** | `clap 4.6.10` (`derive`), `serde 1.0.230`, `toml 1.2.3`, `directories 6.0.0` | Type-safe subcommands, OS-native default paths (`%APPDATA%`/`%LOCALAPPDATA%` on Windows, XDG on Linux, `Library/Application Support` on macOS), and field-level config error diagnostics. |
| **Date & Time** | `jiff 0.2.30` | Chosen over `chrono` (deprecated/unmaintained on crates.io). Internal/stored timestamps are UTC Unix epoch milliseconds (`i64`); RFC 3339 UTC in exports; localized strictly at CLI/TUI display time. |
| **Errors & Logging** | `thiserror 2.0.21` (core) + `anyhow 1.0.105` (CLI), `tracing 0.1.45` + `tracing-subscriber 0.3.24` | Typed errors in library modules; rich user context at CLI entrypoint. TUI mode routes logs to a local file (or disabled) — never `stdout`/`stderr` — to prevent terminal corruption; CLI subcommands log to `stderr` so `stdout` stays pure for `--json`. |
| **Export & Signals** | `csv 1.4.0`, `serde_json 1.0.157`, `ctrlc 3.5.4` | Streaming CSV/JSON export; graceful `SIGINT`/`Ctrl+C` flush in headless `pulse watch`. |
| **Testing & Benches** | `tempfile 3.27.0`, `criterion 0.8.2` | Isolated SQLite integration tests and measured overhead benchmarks before making performance claims. |

### Critical `sysinfo 0.40.5` API Constraints
- **Persistent state:** Keep single long-lived `System`, `Disks`, and `Networks` instances inside stateful collectors; never recreate per tick.
- **Selective refresh (`RefreshKind`):** Use `ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage()` — explicitly omitting `cmd`, `environ`, and `tasks` for both low overhead and privacy (PRD §14).
- **`0.40.x` API specifics:**
  - `Disks::new_with_refreshed_list()` returns `Result<Disks, sysinfo::Error>`.
  - `.list()` methods on `Disks` and `Networks` were removed; iterate directly over `&disks` and `&networks`.
  - Interface names (`Networks`) and process names (`Process::name()`) are `&OsStr`; normalize via `to_string_lossy().into_owned()` at the collector boundary.
- **Warm-up:** Enforce `sysinfo::MINIMUM_CPU_UPDATE_INTERVAL` (~200 ms) between baseline and first valid CPU/rate sample.

---

## 4. Data Flow & Concurrency Architecture

### End-to-End Data Flow

```mermaid
flowchart LR
    OS["Operating System APIs"] --> Col["Collectors (sysinfo + Isolation)"]
    Col --> Norm["Normalization & RateCalculator"]
    Norm --> Snap["SystemSnapshot + MetricSample[]"]
    Snap --> Ana["Analytics & Alert Evaluator"]
    Snap --> Store["SQLite WAL Worker"]
    Ana --> Store
    Ana --> State["Immutable Arc<AppSnapshot>"]
    State --> UI["CLI Output / Ratatui TUI"]
    Store -. "StorageHealth" .-> State
    Store --> Hist["pulse history / pulse export"]
```

> **Strict Layering Rule:** `tui/` consumes `Arc<AppSnapshot>` and `StorageHealth` exclusively. It must **never** call `sysinfo`, OS APIs, or `rusqlite` directly.

### 3-Thread Live Runtime (`pulse` TUI)

```mermaid
flowchart TD
    subgraph T1["Thread 1: pulse-sampler"]
        S1["Monotonic Ticker (Instant += interval)"]
        S2["CollectorRegistry (Isolated per collector)"]
        S3["Rolling Analytics & Alert Evaluator"]
        S1 --> S2 --> S3
    end

    subgraph T2["Thread 2: pulse-storage"]
        D1["Single rusqlite::Connection (WAL)"]
        D2["1 Transaction / Tick (prepare_cached)"]
        D3["Bounded Retention + incremental_vacuum"]
        D1 --> D2 --> D3
    end

    subgraph T3["Thread 3: pulse-tui (Main)"]
        U1["crossterm::event::poll (250 ms)"]
        U2["KeyEventKind::Press Filter & TuiState"]
        U3["Ratatui Frame Render"]
        U1 --> U2 --> U3
    end

    S3 -- "Latest Arc<AppSnapshot>" --> U2
    S3 -- "try_send StorageBatch (sync_channel(64))" --> D1
    D1 -. "StorageHealth (Healthy / Degraded)" .-> U2
```

- **Non-blocking guarantee:** The sampler uses `try_send` onto a bounded `sync_channel(64)` for persistence. If SQLite is temporarily locked or slow, dropped batches are counted and surfaced via `StorageHealth::Backpressured` — neither sampling nor UI rendering blocks.
- **Degraded storage fallback:** If SQLite encounters disk-full, permission, or corruption errors, the storage worker transitions to `StorageHealth::Degraded(reason)` and notifies the UI; live in-memory monitoring continues uninterrupted (PRD §13).
- **Headless mode (`pulse watch`):** Runs sampler + storage threads with `ctrlc` `AtomicBool` shutdown, draining and committing the final batch before exit.
- **One-shot commands (`status`, `history`, `export`, `config init`, `doctor`):** Execute synchronously on the main thread and exit cleanly.

---

## 5. Module Layout

```text
pulse/
├── Cargo.toml
├── Cargo.lock
├── .gitignore
├── README.md
├── LICENSE
├── config/
│   └── pulse.example.toml
├── docs/
│   ├── architecture.md
│   ├── metrics.md
│   └── implementation-plan.md
├── src/
│   ├── main.rs                    # Binary entrypoint & exit codes
│   ├── lib.rs                     # Library root for tests & benches
│   ├── error.rs                   # Top-level error glue
│   ├── cli/
│   │   ├── mod.rs                 # Clap command definitions & dispatch
│   │   ├── status.rs              # One-shot summary (2-sample warm-up, text/JSON)
│   │   ├── watch.rs               # Headless collection loop
│   │   ├── history.rs             # Historical range summaries
│   │   ├── export.rs              # CSV/JSON exporter command
│   │   ├── config_cmd.rs          # `pulse config init`
│   │   └── doctor.rs              # Toolchain, DB, collector & terminal diagnostics
│   ├── config/
│   │   ├── mod.rs                 # TOML schema, defaults, validation, OS paths
│   │   └── logging.rs             # Tracing init (stderr for CLI; file/silent for TUI)
│   ├── domain/
│   │   ├── mod.rs
│   │   ├── metric.rs              # MetricUnit, ScopeType, MetricAvailability, UnavailableReason
│   │   ├── sample.rs              # MetricSample, SystemSnapshot & sub-snapshots
│   │   ├── alert.rs               # AlertSeverity, AlertRule, AlertEvent, AlertState
│   │   └── time_range.rs          # UTC epoch ms newtype & `--last 1h` / `--from --to` parser
│   ├── collectors/
│   │   ├── mod.rs                 # Collector trait, CollectorRegistry, RateCalculator
│   │   ├── cpu.rs                 # Global & per-core utilization + warm-up guard
│   │   ├── memory.rs              # Physical RAM vs swap/pagefile normalization
│   │   ├── disk.rs                # Mounted volume capacity + platform-gated I/O rates
│   │   ├── network.rs             # Interface counter delta rates + reset/hotplug handling
│   │   └── process.rs             # Process enumeration, normalized CPU %, RSS, sorting
│   ├── runtime/
│   │   └── pipeline.rs            # 3-thread sampler/storage/UI coordinator
│   ├── storage/
│   │   ├── mod.rs                 # SampleStore trait, RetentionPolicy, StorageHealth
│   │   ├── sqlite.rs              # Rusqlite WAL engine, batch tx, retention & size cap
│   │   └── migrations/
│   │       └── 0001_initial.sql   # Embedded initial schema & indexes
│   ├── analytics/
│   │   ├── mod.rs
│   │   ├── summary.rs             # Historical min/max/mean/p50/p95/p99 + trend slope
│   │   └── rolling.rs             # Ring-buffer SMA, Welford baseline & robust z-score
│   ├── alerts/
│   │   └── mod.rs                 # Threshold & anomaly evaluator (hysteresis + cooldown)
│   ├── tui/
│   │   ├── mod.rs                 # Terminal lifecycle guard (init/restore + panic hook)
│   │   ├── app.rs                 # Pure TuiState (tab, sort, scroll, pause, min-size check)
│   │   ├── events.rs              # Crossterm polling + Windows KeyEventKind::Press filter
│   │   ├── ui.rs                  # Root chrome, status bar & small-terminal fallback
│   │   └── screens/
│   │       ├── mod.rs
│   │       ├── overview.rs        # [1] System, CPU, RAM/Swap, Disk & Network summary
│   │       ├── processes.rs       # [2] Sortable process table (CPU / Memory)
│   │       ├── disks.rs           # [3] Volume capacity bars & I/O rates
│   │       ├── network.rs         # [4] Interface RX/TX rates & cumulative totals
│   │       ├── alerts.rs          # [5] Active & historical alerts with explanations
│   │       └── help.rs            # [?] Keybindings, unit legend, config/DB paths
│   └── output/
│       ├── mod.rs                 # IEC binary & rate display formatters
│       ├── json.rs                # JSON output & export serializer
│       └── csv_export.rs          # Streaming CSV writer
├── tests/
│   ├── cli_smoke.rs
│   ├── sqlite_persistence.rs
│   └── collector_semantics.rs
├── benches/
│   └── pulse_benchmarks.rs
└── .github/
    └── workflows/
        └── ci.yml
```

---

## 6. SQLite Schema, Indexes & Retention Policy

### Connection Pragmas
Applied on every connection open:
```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
```
`PRAGMA auto_vacuum = INCREMENTAL;` is executed in `0001_initial.sql` **before** table creation so periodic `PRAGMA incremental_vacuum(200);` reclaims disk pages incrementally without blocking full-database `VACUUM`.

### Schema (`src/storage/migrations/0001_initial.sql`)
```sql
PRAGMA auto_vacuum = INCREMENTAL;

CREATE TABLE IF NOT EXISTS schema_migrations (
    version        INTEGER PRIMARY KEY,
    name           TEXT    NOT NULL,
    applied_at_utc INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS metric_samples (
    id            INTEGER PRIMARY KEY,
    timestamp_utc INTEGER NOT NULL, -- Unix epoch milliseconds (UTC)
    metric_name   TEXT    NOT NULL,
    scope_type    TEXT    NOT NULL, -- global | cpu_core | disk | network | process
    scope_id      TEXT    NOT NULL,
    value         REAL    NOT NULL,
    unit          TEXT    NOT NULL, -- percent | bytes | bytes_per_sec | seconds | count
    metadata_json TEXT
);

CREATE TABLE IF NOT EXISTS alert_events (
    id              INTEGER PRIMARY KEY,
    timestamp_utc   INTEGER NOT NULL, -- Unix epoch milliseconds (UTC)
    metric_name     TEXT    NOT NULL,
    scope_id        TEXT    NOT NULL,
    severity        TEXT    NOT NULL, -- info | warning | critical
    rule_kind       TEXT    NOT NULL, -- threshold | anomaly
    observed_value  REAL    NOT NULL,
    threshold_value REAL    NOT NULL,
    message         TEXT    NOT NULL,
    acknowledged_at INTEGER
);

-- Drives `pulse history` per-metric/scope time-range aggregations
CREATE INDEX IF NOT EXISTS idx_samples_metric_scope_time
    ON metric_samples (metric_name, scope_id, timestamp_utc);

-- Drives time-window exports (`pulse export`) and bounded retention pruning
CREATE INDEX IF NOT EXISTS idx_samples_time
    ON metric_samples (timestamp_utc);

-- Drives TUI Alerts screen and alert history listing
CREATE INDEX IF NOT EXISTS idx_alerts_time_severity
    ON alert_events (timestamp_utc DESC, severity);
```

### Retention & Growth Bounds (Defaults)
- **Sampling interval:** `2000 ms` (`2s`, configurable `500 ms ..= 60_000 ms`); TUI event/refresh tick: `250 ms`.
- **Time retention:** `7 days` for `metric_samples`, `30 days` for `alert_events`.
- **Size cap:** `max_db_size_mb = 256` MiB. When exceeded, prunes oldest rows in bounded chunks (`DELETE ... LIMIT 5000`) followed by `PRAGMA incremental_vacuum(200)`.
- **Process persistence cap:** `persist_top_processes = 10` (union of top 10 by CPU and top 10 by physical memory per tick), preventing multi-GiB/day growth while keeping all processes visible in live memory.

---

## 7. Platform Limitations & Error Isolation Matrix

| Area | Windows 10/11 (Primary) | Linux (Secondary) | macOS (Best-Effort) | PULSE Mitigation |
| :--- | :--- | :--- | :--- | :--- |
| **Disk Capacity** | Supported via Win32 volume APIs (`C:\`, etc.) | Supported via `statvfs` / mount table | Supported via `statfs` | Exclude pseudo/network filesystems by default; show mount point + filesystem. |
| **Disk Volume I/O** | Supported for local volumes with physical disk mappings; SMB/virtual/BitLocker extents may lack counters | Supported via `/proc/diskstats`; container `overlayfs` mounts may not map to block devices | Restricted in public unprivileged APIs (often zeroed in `sysinfo`) | Mark unsupported/unmapped volumes `Unavailable(UnsupportedPlatform)`; never fabricate `0 B/s`. |
| **Process Disk I/O** | `GetProcessIoCounters` aggregates **all** handle I/O (pipes, console, SMB, disk) | `/proc/[pid]/io` reflects VFS/block I/O; other users' processes may deny access | Generally restricted/zeroed | Document Windows handle-I/O caveat in UI/docs; mark restricted processes `Unavailable(PermissionDenied)`. |
| **Physical RAM vs Swap** | `MEMORYSTATUSEX` physical RAM vs pagefile; no separate unzeroed "free" vs "available" | `/proc/meminfo` `MemTotal`, `MemAvailable`, `SwapTotal`, `SwapFree` | Mach `vm_statistics64` (compressed memory makes `available` approximate) | Strictly separate Physical RAM from Swap/Pagefile; never label Windows committed virtual memory as RAM. |
| **Process Permissions** | Protected system processes (`System`, `csrss.exe`) limit some fields without Admin | Root daemons restrict `/proc/[pid]/io` without `CAP_SYS_PTRACE` | SIP restricts cross-user process inspection | Degrade per-field gracefully; never crash enumeration or require elevation. |
| **Terminal Input** | `crossterm` emits **both** `KeyEventKind::Press` and `Release` | Typically emits `Press` only (unless Kitty protocol active) | Typically emits `Press` only | Strictly filter `key.kind == KeyEventKind::Press` in `tui/events.rs` to prevent double actions on Windows. |
| **Small Terminals & Crashes** | Windows Terminal / `conhost.exe` resizing varies | Standard `SIGWINCH` resize events | Standard `SIGWINCH` resize events | Below `60x18` render a dedicated Small Terminal Fallback view; restore terminal via `ratatui::restore()`, panic hook, and `Drop` guard. |
| **Hardware Sensors** | Not claimed in MVP | Not claimed in MVP | Not claimed in MVP | Excluded from MVP per PRD §4. |
