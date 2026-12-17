# PULSE — System Resource Intelligence

> Understand your system. Analyze every resource.

PULSE is a lightweight, local-first, cross-platform system monitoring and resource analysis tool built in stable Rust with both CLI and TUI interfaces.

## Project Status

- **Phase 0 — Discovery & Architecture:** Complete ([`docs/architecture.md`](docs/architecture.md), [`docs/metrics.md`](docs/metrics.md), [`docs/implementation-plan.md`](docs/implementation-plan.md))
- **Phase 1 — Rust Foundation:** Implemented (Cargo project, CLI skeleton, TOML configuration & validation, structured logging, typed errors, modular boundaries, tests, and CI)
- **Phase 2 — System Collectors & Live CLI:** Implemented (CPU, Memory, Disk, Network, and Process collectors with monotonic rate calculation, warm-up and counter-reset semantics, collector error isolation, `pulse status`, and `pulse watch` text/JSON/NDJSON modes)
- **Upcoming:** Phase 3 (Ratatui TUI), Phase 4 (SQLite Persistence, History & Export), Phase 5 (Analytics & Alerts), Phase 6 (Benchmarks & Release Readiness)

## Requirements

- **Rust:** Stable toolchain `>= 1.95` (Edition `2024`)
- **Platforms:** Windows 10/11 (primary), Linux (secondary), macOS (best-effort)

## Build, Test & Lint

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

## CLI Usage

```bash
# Display help and available subcommands
cargo run -- --help

# Generate a default TOML configuration file
cargo run -- config init

# Validate active configuration
cargo run -- config check

# Show resolved configuration, database, and log paths
cargo run -- config path

# Run environment, configuration, and storage readiness diagnostics
cargo run -- doctor
cargo run -- doctor --json

# One-shot system status (text or machine-readable JSON)
cargo run -- status
cargo run -- status --top 5 --sort memory
cargo run -- status --json --top 10

# Headless streaming watch mode (text or compact NDJSON)
cargo run -- watch --interval-ms 1000 --count 5 --top 10 --sort cpu
cargo run -- watch --interval-ms 500 --count 3 --json

# Planned subcommands (wired in Phase 1)
cargo run --            # Live TUI (Phase 3)
cargo run -- history    # Historical summaries (Phase 4)
cargo run -- export --format csv --output metrics.csv  # Data export (Phase 4)
```

## Configuration

See [`config/pulse.example.toml`](config/pulse.example.toml) for all supported settings and defaults.

Default configuration path resolution (overridable via `--config <PATH>` or `PULSE_CONFIG`):
- **Windows:** `%APPDATA%\pulse\pulse.toml`
- **Linux:** `$XDG_CONFIG_HOME/pulse/pulse.toml` (or `~/.config/pulse/pulse.toml`)
- **macOS:** `~/Library/Application Support/pulse/pulse.toml`

## Architecture Overview

```text
src/
├── main.rs        # Minimal CLI entrypoint and exit codes
├── lib.rs         # Library module exports for tests and benchmarks
├── app.rs         # Command execution separated from argument parsing
├── error.rs       # Typed application and configuration errors
├── cli/           # Clap command definitions
├── config/        # TOML config schema, validation, OS paths, structured logging
├── domain/        # Core units, scopes, availability, and severity types
├── collectors/    # System telemetry collector boundaries (Phase 2)
├── storage/       # Local SQLite persistence boundaries (Phase 4)
├── analytics/     # Baseline and statistical summary boundaries (Phase 4–5)
├── alerts/        # Threshold, hysteresis, and cooldown boundaries (Phase 5)
├── tui/           # Ratatui terminal interface boundaries (Phase 3)
└── output/        # Human-readable and machine-readable formatting
```

## Platform Limitations & Behavior

PULSE prioritizes metric honesty over synthetic zeros: when an OS API cannot provide a reliable reading, PULSE reports `Unavailable(<reason>)` explicitly rather than fabricating `0.0`.

- **Windows 11 (Verified Primary Target):**
  - Physical RAM (`ram_total_bytes`, `ram_used_bytes`, `ram_available_bytes`) is strictly separated from pagefile (`swap_*`) and committed virtual memory (`virtual_memory_bytes`).
  - Per-process I/O uses `GetProcessIoCounters`, which reports **all handle I/O** (file, pipe, and network handles), not solely block-device disk I/O.
  - UNC/network shares (`\\server\share`) and pseudo filesystems report disk I/O counters as `Unavailable(UnsupportedPlatform)`.
- **Linux (Secondary Target):**
  - Container `overlayfs`, `tmpfs`, `devtmpfs`, `squashfs`, and network mounts (`nfs`, `cifs`, `9p`, `fuse.sshfs`) do not map cleanly to `/proc/diskstats` block counters and report disk I/O as `Unavailable(UnsupportedPlatform)`.
  - Non-elevated users reading `/proc/[pid]/io` for other users' processes may encounter OS permission restrictions.
  - Linux VFS page-cache interaction means `available_ram` reflects reclaimable cache + free memory rather than only strictly unallocated pages.
- **macOS (Best-Effort Target):**
  - Unprivileged disk and per-process I/O counters are explicitly marked `Unavailable(UnsupportedPlatform)` rather than emitting synthetic zeros.
  - `available_ram` is an approximation because macOS dynamically compresses inactive memory pages.

## Privacy & Local-First Principles

- No cloud telemetry or outbound network transmission by default.
- No collection of file contents, keystrokes, or process command-line arguments by default.
- Data export happens only on explicit user invocation.
- Designed to run without elevated administrator/root privileges.
