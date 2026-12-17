# PULSE — Implementation Plan & Acceptance Criteria

> **Status:** Phase 0 — Discovery & Architecture (Awaiting Approval for Phase 1)  
> **Workflow Reference:** `PULSE-ANTIGRAVITY-PROMPT.md`

---

## 1. Phase Workflow & Mandatory Quality Gates

Every implementation phase (Phases 1–6) follows the same discipline:
1. Confirm phase objective, file ownership, and acceptance criteria.
2. Implement incrementally (delegating only disjoint, independent modules).
3. Run quality gates before declaring the phase complete:
   - `cargo fmt --check`
   - `cargo clippy --all-targets --all-features -- -D warnings`
   - `cargo test`
   - `cargo check` (for available host/target triples)
4. Review diffs for correctness, simplicity, privacy compliance, and scope discipline.
5. Report changed files, decisions, **actually executed** commands and outcomes, known limitations, and acceptance status (distinguishing implemented, automated-tested, and manually verified behavior).

---

## 2. Phased Implementation Roadmap

### Phase 0 — Discovery & Architecture *(Current)*
- **Deliverables:** Repository/toolchain audit, crate & MSRV verification, [`docs/architecture.md`](architecture.md), [`docs/metrics.md`](metrics.md), [`docs/implementation-plan.md`](implementation-plan.md). Zero application code.
- **Acceptance Criteria:** All Phase 0 decisions (PRD §19) resolved and documented; no `Cargo.toml` or `src/` files created; plan presented for user approval.

---

### Phase 1 — Foundation
- **Objective:** Establish a clean, linted, tested Cargo project with CLI skeleton, TOML configuration, logging, typed errors, and CI.
- **Tasks:**
  1. Initialize Git repository (`git init`) and `.gitignore` (`/target`, `*.db`, `*.db-wal`, `*.db-shm`, `*.log`).
  2. Install missing components on active toolchain: `rustup component add rustfmt clippy --toolchain stable-x86_64-pc-windows-gnu`.
  3. Create `Cargo.toml` (Edition `2024`, `rust-version = "1.95"`, verified dependencies) + `src/lib.rs`, `src/main.rs`, `src/error.rs`.
  4. Implement `src/config/mod.rs` (TOML schema, safe defaults, OS-native path resolution via `directories`, validation reporting file + field name and suggesting `pulse config init`) and `config/pulse.example.toml`.
  5. Implement `src/config/logging.rs` (`tracing-subscriber` with `stderr` for CLI commands and file/silent sink for TUI mode).
  6. Implement `src/cli/` skeleton with `clap` derive: default TUI command, `status`, `watch`, `history`, `export`, `config init`, `doctor`, plus global `--config`, `--db`, `--json`, `-v`.
  7. Add `.github/workflows/ci.yml` running `fmt`, `clippy`, `test`, and `check` on `windows-latest` and `ubuntu-latest`.
  8. Add unit tests for config parsing/validation and CLI smoke tests (`tests/cli_smoke.rs`).
- **Acceptance Criteria:**
  - `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and `cargo test` pass on local `x86_64-pc-windows-gnu`.
  - `pulse --help` lists all required subcommands; `pulse config init` writes a valid TOML file; invalid TOML reports file, field, and `pulse config init` hint.
  - Zero `unwrap()`/`expect()` in library production paths.

---

### Phase 2 — Collectors & Domain Models
- **Objective:** Implement normalized domain models, monotonic rate calculations, and isolated `sysinfo 0.40.5` collectors.
- **Tasks:**
  1. Implement `src/domain/{metric.rs,sample.rs,alert.rs,time_range.rs}` (`MetricAvailability`, `UnavailableReason`, `MetricUnit`, `ScopeType`, `MetricSample`, `SystemSnapshot`, UTC epoch ms & `--last` duration parser).
  2. Implement `src/collectors/mod.rs` (`Collector` trait, `CollectorRegistry` with per-collector error isolation, and monotonic `RateCalculator` with warm-up & counter-reset handling).
  3. Implement `cpu.rs`, `memory.rs`, `disk.rs`, `network.rs`, and `process.rs` using persistent `sysinfo` instances and privacy-preserving `RefreshKind` (omitting `cmd`/`environ`/`tasks`).
  4. Wire `pulse doctor` to inspect OS environment, active collectors, available vs. unsupported metrics, config path, and DB path writability.
  5. Write comprehensive unit & integration tests (`tests/collector_semantics.rs`): unit conversions, tick-0 `WarmingUp`, counter reset (`new < prev`), zero-denominator guards (`swap.total == 0`), collector failure isolation, and `Process::cpu_usage` normalization.
- **Acceptance Criteria:**
  - All collector and domain unit/integration tests pass.
  - `pulse doctor` runs cleanly on Windows 11 without elevation and accurately reports available vs. unavailable metrics.
  - Unsupported or warming-up metrics are explicitly `Unavailable`, never fabricated as `0`.

---

### Phase 3 — CLI Status & Ratatui TUI
- **Objective:** Deliver `pulse status` and a responsive, resilient, keyboard-driven Ratatui TUI decoupled from OS APIs.
- **Tasks:**
  1. Implement `src/output/mod.rs` (IEC binary formatters `KiB`/`MiB`/`GiB`, byte-rate formatters, uptime/duration formatting, local timestamp formatting).
  2. Implement `src/cli/status.rs` (2-phase warm-up collection with `>= MINIMUM_CPU_UPDATE_INTERVAL`, human table + `--json` output).
  3. Implement `src/runtime/pipeline.rs` (non-blocking sampler thread publishing `Arc<AppSnapshot>` to the main UI thread; storage hook ready for Phase 4).
  4. Implement `src/tui/mod.rs` (`ratatui::init()` / `ratatui::restore()`, panic hook, `Drop` guard) and `src/tui/events.rs` (250 ms poll + strict `KeyEventKind::Press` filter for Windows).
  5. Implement `src/tui/app.rs` (pure `TuiState` independent of terminal I/O) and `src/tui/ui.rs` + `screens/{overview,processes,disks,network,alerts,help}.rs`.
  6. Implement keys: `q` quit, `1` Overview, `2` Processes (sortable by CPU/Memory via `c`/`m`, row navigation `j`/`k`/`Up`/`Down`), `3` Disks, `4` Network, `5` Alerts, `?` Help, `p` Pause/Resume sampling.
  7. Implement small-terminal fallback (`< 60 cols x 18 rows`).
  8. Add `TuiState` unit tests and `ratatui::backend::TestBackend` rendering tests across normal and small terminal sizes.
- **Acceptance Criteria:**
  - `pulse status` and `pulse status --json` return accurate, non-zero-warm-up metrics.
  - `pulse` launches cleanly, navigates all 6 screens without double-keypress on Windows, handles resize and `< 60x18` fallback, and restores terminal state on `q` and `Ctrl+C`.
  - `tui/` has zero imports of `sysinfo` or `rusqlite`.
  - All `TuiState` and `TestBackend` tests pass.

---

### Phase 4 — SQLite Persistence, History & Export
- **Objective:** Persist normalized samples locally in WAL SQLite with migrations, bounded retention, `pulse watch`, `pulse history`, and `pulse export`.
- **Tasks:**
  1. Create `src/storage/migrations/0001_initial.sql` (`auto_vacuum = INCREMENTAL`, `schema_migrations`, `metric_samples`, `alert_events`, query-driven indexes).
  2. Implement `src/storage/{mod.rs,sqlite.rs}` (WAL pragmas, transactional migration runner, `prepare_cached` batch inserts, time + size-cap retention with `incremental_vacuum`, graceful `StorageHealth::Degraded` reporting on lock/disk-full).
  3. Wire the `pulse-storage` worker thread into `src/runtime/pipeline.rs` (`sync_channel(64)` + `try_send` non-blocking handoff) and implement `src/cli/watch.rs` with `ctrlc` graceful flush.
  4. Implement `src/analytics/summary.rs` (`count`, `min`, `max`, `mean`, `p50`, `p95`, `p99`, linear trend slope) and `src/cli/history.rs` (`--last 1h`, `--from/--to`, `--metric`, `--scope`, `--json`).
  5. Implement `src/output/{json.rs,csv_export.rs}` and `src/cli/export.rs` (`--format csv|json --output <path>`, range/path validation, row count summary).
  6. Write SQLite & export integration tests (`tests/sqlite_persistence.rs` using `tempfile`): migration idempotency, batch round-trip, retention pruning, history calculations, CSV/JSON export validation, and DB error handling.
- **Acceptance Criteria:**
  - `pulse watch` persists timestamped UTC samples to SQLite and flushes cleanly on `Ctrl+C`.
  - `pulse history --last 1h` returns accurate summary statistics and percentiles (both text and `--json`).
  - `pulse export --format csv --output <path>` and `--format json` validate inputs, write RFC 3339 UTC rows, and report exact row count.
  - Live TUI continues running in-memory if SQLite path is unwritable, surfacing a clear degraded-storage indicator.

---

### Phase 5 — Resource Intelligence & Alerts
- **Objective:** Implement rolling baselines, explainable anomaly scoring, threshold alert rules with hysteresis & cooldown, and wire alert history into SQLite and the TUI Alerts screen.
- **Tasks:**
  1. Implement `src/analytics/rolling.rs`: fixed-window ring buffer, SMA, Welford rolling mean/stddev (excluding current sample), minimum baseline sample gate (`min_baseline_samples`), noise-floored z-score, and plain-English explanation generator.
  2. Implement `src/alerts/mod.rs`: configurable CPU/memory/disk/network threshold rules (`Info`/`Warning`/`Critical`), hysteresis clear margins, cooldown timers, severity escalation, and alert event emission.
  3. Persist `AlertEvent`s in `alert_events` and render live + historical alerts with explanations on TUI Screen `[5] Alerts` (and status badge in header).
  4. Write exhaustive unit tests: minimum baseline gate, flat-line `stddev == 0` noise floor, threshold crossing, hysteresis anti-flapping, cooldown suppression, severity escalation (`Warning -> Critical`), and explanation formatting.
- **Acceptance Criteria:**
  - Threshold and anomaly alerts fire with clear, explainable messages and zero flapping across boundary jitter.
  - Cooldown suppresses duplicate spam while still allowing immediate severity escalation.
  - Alerts persist in SQLite and display accurately in TUI Screen `[5]`.

---

### Phase 6 — Release Readiness & Verification
- **Objective:** Validate cross-platform builds, measure real performance with Criterion benchmarks, finalize documentation, and verify all MVP acceptance criteria.
- **Tasks:**
  1. Implement `benches/pulse_benchmarks.rs` (Criterion `0.8.2`): collector tick overhead, SQLite batch insert throughput, and rolling analytics latency. Run benchmarks and record measured numbers (never fabricated claims).
  2. Audit privacy compliance (no default network calls, no process `cmd`/env persistence, no elevated privileges required) and platform `cfg` gates across Windows and Linux.
  3. Finalize `README.md` with installation instructions, CLI/TUI usage, architecture overview, platform limitations, privacy guarantees, measured benchmark table, and terminal screenshots/recordings.
  4. Verify GitHub Actions CI passes on Windows and Linux and complete final MVP checklist against `PULSE-PRD.prd` §17.
- **Acceptance Criteria:**
  - Every item in `PULSE-PRD.prd` §17 passes with observed command/test output.
  - Windows and Linux CI workflows are green.
  - Benchmark numbers in `README.md` match recorded `cargo bench` output.

---

## 3. Specialist Agent Delegation & File-Ownership Matrix

To prevent merge conflicts and maintain architectural coherence, **no two agents may edit the same file concurrently**. Shared contracts (`Cargo.toml`, `src/lib.rs`, `src/domain/**`) are frozen before parallel delegation begins.

| Agent Role | Owned Files / Directories | Active Phases | Safe Parallelization Window |
| :--- | :--- | :--- | :--- |
| **Orchestrator (Lead Rust Architect)** | `Cargo.toml`, `Cargo.lock`, `src/main.rs`, `src/lib.rs`, `src/error.rs`, `src/config/**`, `src/cli/**`, `src/runtime/**`, `docs/**` | All Phases (0–6) | Owns integration, trait contracts, code review, and phase gates. |
| **Rust Core Agent** | `src/domain/**`, `src/collectors/**`, `tests/collector_semantics.rs` | Phase 2 | Runs after Phase 1 foundation merges; freezes `src/domain/**` contracts for downstream agents. |
| **TUI Agent** | `src/tui/**`, `src/output/mod.rs` | Phase 3 | **Can run in parallel with Storage & Analytics Agent** once `src/domain/**` is frozen at end of Phase 2. |
| **Storage & Analytics Agent** | `src/storage/**`, `src/analytics/**`, `src/alerts/**`, `src/output/{json.rs,csv_export.rs}`, `tests/sqlite_persistence.rs` | Phases 4–5 (core modules eligible in parallel during Phase 3) | **Can run in parallel with TUI Agent** once `src/domain/**` is frozen; Orchestrator wires into `runtime/` & `cli/`. |
| **QA & Platform Agent** | `.github/workflows/ci.yml`, `tests/cli_smoke.rs`, `benches/pulse_benchmarks.rs`, `README.md`, `config/pulse.example.toml` | Phases 1 & 6 (+ end-of-phase audits) | Independent of `src/` internals in Phase 1 (CI & example config) and Phase 6 (benchmarks, docs, platform audit). |
