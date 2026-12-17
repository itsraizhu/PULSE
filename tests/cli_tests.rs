use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(label: &str) -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir_name = format!("pulse-cli-test-{}-{}-{id}", std::process::id(), label);
        let path = std::env::temp_dir().join(dir_name);
        if path.exists() {
            let _ = fs::remove_dir_all(&path);
        }
        fs::create_dir_all(&path).expect("failed to create temporary test directory");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write_file(&self, name: &str, contents: &str) -> PathBuf {
        let file_path = self.path.join(name);
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent).expect("failed to create parent directory");
        }
        fs::write(&file_path, contents).expect("failed to write test file");
        file_path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn pulse_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pulse"));
    cmd.env_remove("PULSE_LOG").env_remove("RUST_LOG");
    cmd
}

#[test]
fn help_lists_all_primary_subcommands() {
    let output = pulse_cmd()
        .arg("--help")
        .output()
        .expect("failed to execute `pulse --help`");

    assert!(
        output.status.success(),
        "`pulse --help` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    for subcommand in ["status", "watch", "history", "export", "config", "doctor"] {
        assert!(
            stdout.contains(subcommand),
            "expected `--help` stdout to list subcommand `{subcommand}`, got:\n{stdout}"
        );
    }
}

#[test]
fn config_init_creates_file_and_config_check_validates_it() {
    let dir = TestDir::new("config-init-check");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to execute `pulse config init`");

    assert!(
        init_output.status.success(),
        "`pulse config init` should exit 0, stderr: {}",
        String::from_utf8_lossy(&init_output.stderr)
    );
    assert!(
        config_path.exists(),
        "expected config file to be created at {}",
        config_path.display()
    );

    let check_output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["config", "check"])
        .output()
        .expect("failed to execute `pulse config check`");

    assert!(
        check_output.status.success(),
        "`pulse config check` should exit 0, stderr: {}",
        String::from_utf8_lossy(&check_output.stderr)
    );

    let check_stdout = String::from_utf8_lossy(&check_output.stdout);
    assert!(
        check_stdout.contains("Configuration valid"),
        "expected `config check` stdout to report valid config, got:\n{check_stdout}"
    );
}

#[test]
fn broken_config_exits_nonzero_with_actionable_stderr() {
    let dir = TestDir::new("broken-config");
    let broken_path = dir.write_file("broken.toml", "[collection]\nsampling_interval_ms = 50\n");

    let output = pulse_cmd()
        .arg("--config")
        .arg(&broken_path)
        .arg("status")
        .output()
        .expect("failed to execute `pulse --config broken.toml status`");

    assert!(
        !output.status.success(),
        "invalid config should cause non-zero exit"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    let path_str = broken_path.display().to_string();
    assert!(
        stderr.contains(&path_str),
        "expected stderr to include config path '{path_str}', got:\n{stderr}"
    );
    assert!(
        stderr.contains("collection.sampling_interval_ms"),
        "expected stderr to name invalid field, got:\n{stderr}"
    );
    assert!(
        stderr.contains("pulse config init"),
        "expected stderr to include `pulse config init` hint, got:\n{stderr}"
    );
}

#[test]
fn verbose_doctor_writes_diagnostics_to_stdout_and_logs_to_stderr() {
    let dir = TestDir::new("verbose-doctor");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["-v", "doctor"])
        .output()
        .expect("failed to execute `pulse -v doctor`");

    assert!(
        output.status.success(),
        "`pulse -v doctor` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.contains("PULSE Doctor Report"),
        "expected diagnostics on stdout, got:\n{stdout}"
    );
    assert!(
        !stdout.contains("DEBUG") && !stdout.contains("INFO"),
        "expected structured logs NOT to pollute stdout, got:\n{stdout}"
    );
    assert!(
        stderr.contains("DEBUG") || stderr.contains("INFO"),
        "expected structured debug/info logs on stderr, got:\n{stderr}"
    );
    assert!(
        stderr.contains("configuration loaded") || stderr.contains("running doctor diagnostics"),
        "expected structured tracing messages on stderr, got:\n{stderr}"
    );
}

#[test]
fn doctor_json_emits_valid_json_structure_on_stdout() {
    let dir = TestDir::new("doctor-json");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["doctor", "--json"])
        .output()
        .expect("failed to execute `pulse doctor --json`");

    assert!(
        output.status.success(),
        "`pulse doctor --json` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    assert!(
        trimmed.starts_with('{') && trimmed.ends_with('}'),
        "expected JSON object on stdout, got:\n{trimmed}"
    );
    assert!(
        trimmed.contains("\"config_path\""),
        "expected JSON output to contain `\"config_path\"`, got:\n{trimmed}"
    );
    assert!(
        trimmed.contains("\"enabled_collectors\""),
        "expected JSON output to contain `\"enabled_collectors\"`, got:\n{trimmed}"
    );
}

#[test]
fn status_outputs_host_cpu_memory_disk_network_and_processes() {
    let dir = TestDir::new("status-text");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["status", "--top", "5"])
        .output()
        .expect("failed to execute `pulse status --top 5`");

    assert!(
        output.status.success(),
        "`pulse status --top 5` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    for section in [
        "PULSE System Status",
        "[Host & OS]",
        "[CPU]",
        "[Memory]",
        "Physical RAM:",
        "Swap/Pagefile:",
        "[Disks]",
        "[Network]",
        "[Top Processes]",
    ] {
        assert!(
            stdout.contains(section),
            "expected `pulse status` output to contain `{section}`, got:\n{stdout}"
        );
    }
}

#[test]
fn status_json_emits_valid_parseable_snapshot() {
    let dir = TestDir::new("status-json");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["status", "--json", "--top", "5"])
        .output()
        .expect("failed to execute `pulse status --json --top 5`");

    assert!(
        output.status.success(),
        "`pulse status --json --top 5` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout)
        .expect("`pulse status --json` stdout should be valid JSON");

    let obj = parsed
        .as_object()
        .expect("status JSON root should be an object");
    for field in [
        "timestamp_utc_ms",
        "timestamp_rfc3339",
        "tick_number",
        "host",
        "cpu",
        "memory",
        "disks",
        "networks",
        "processes",
    ] {
        assert!(
            obj.contains_key(field),
            "expected status JSON to contain `{field}`, got:\n{parsed}"
        );
    }
}

#[test]
fn watch_bounded_count_collects_multiple_ticks_and_exits_cleanly() {
    let dir = TestDir::new("watch-text");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args([
            "watch",
            "--count",
            "2",
            "--interval-ms",
            "250",
            "--top",
            "5",
        ])
        .output()
        .expect("failed to execute `pulse watch --count 2`");

    assert!(
        output.status.success(),
        "`pulse watch --count 2` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let tick_headers = stdout.matches("=== PULSE Watch | Tick #").count();
    assert_eq!(
        tick_headers, 2,
        "expected 2 watch tick blocks for `--count 2`, got {tick_headers}:\n{stdout}"
    );
    for label in ["CPU:", "RAM:", "Disk:", "Network:", "Processes"] {
        assert!(
            stdout.contains(label),
            "expected watch output to include `{label}`, got:\n{stdout}"
        );
    }
}

#[test]
fn watch_json_emits_ndjson_lines() {
    let dir = TestDir::new("watch-json");
    let config_path = dir.path().join("pulse.toml");

    let init_output = pulse_cmd()
        .args(["config", "init", "--output"])
        .arg(&config_path)
        .output()
        .expect("failed to run `pulse config init`");
    assert!(init_output.status.success());

    let output = pulse_cmd()
        .arg("--config")
        .arg(&config_path)
        .args(["watch", "--count", "2", "--interval-ms", "250", "--json"])
        .output()
        .expect("failed to execute `pulse watch --count 2 --json`");

    assert!(
        output.status.success(),
        "`pulse watch --count 2 --json` should exit 0, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "expected exactly 2 NDJSON lines for `--count 2`, got {}:\n{stdout}",
        lines.len()
    );

    let mut tick_numbers = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap_or_else(|err| {
            panic!("NDJSON line {} is not valid JSON ({err}): {line}", idx + 1)
        });
        let tick = value
            .get("tick_number")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_else(|| panic!("NDJSON line {} missing numeric `tick_number`", idx + 1));
        tick_numbers.push(tick);
        assert!(
            value.get("cpu").is_some() && value.get("memory").is_some(),
            "NDJSON line {} missing expected snapshot fields: {line}",
            idx + 1
        );
    }
    assert!(
        tick_numbers[1] > tick_numbers[0],
        "expected strictly increasing tick_number across NDJSON lines, got {:?}",
        tick_numbers
    );
}
