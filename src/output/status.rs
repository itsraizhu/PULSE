use std::io;

use crate::domain::{MetricAvailability, ProcessEntry, SystemSnapshot};
use crate::output::format::{
    format_availability, format_bytes_iec, format_pct, format_rate_iec, format_uptime,
};

/// Write a one-shot `SystemSnapshot` in either pretty-printed JSON or structured text.
pub fn write_status_snapshot(
    out: &mut dyn io::Write,
    snapshot: &SystemSnapshot,
    top_processes: usize,
    json: bool,
) -> io::Result<()> {
    if json {
        serde_json::to_writer_pretty(&mut *out, snapshot).map_err(io::Error::other)?;
        writeln!(out)?;
        return out.flush();
    }

    let dt_display = snapshot
        .elapsed_ms
        .map_or_else(|| "baseline".to_owned(), |ms| format!("{ms}ms"));

    writeln!(out, "PULSE System Status")?;
    writeln!(
        out,
        "Timestamp: {} | Tick #{} | dt={dt_display}",
        snapshot.timestamp_rfc3339, snapshot.tick_number
    )?;
    writeln!(
        out,
        "========================================================================"
    )?;

    // Host & OS
    writeln!(out, "[Host & OS]")?;
    let hostname = format_availability(&snapshot.host.hostname, String::clone);
    let os_name = format_availability(&snapshot.host.os_name, String::clone);
    let os_version = format_availability(&snapshot.host.os_version, String::clone);
    let kernel = format_availability(&snapshot.host.kernel_version, String::clone);
    let uptime = format_availability(&snapshot.host.uptime_seconds, |&s| format_uptime(s));
    writeln!(out, "  Host:   {hostname} ({})", snapshot.host.architecture)?;
    writeln!(out, "  OS:     {os_name} {os_version} | Kernel: {kernel}")?;
    writeln!(out, "  Uptime: {uptime}")?;
    writeln!(out)?;

    // CPU
    writeln!(out, "[CPU]")?;
    match &snapshot.cpu {
        MetricAvailability::Available(cpu) => {
            let brand = cpu.brand.as_deref().unwrap_or("Unknown CPU");
            let physical = format_availability(&cpu.physical_cores, usize::to_string);
            let freq = format_availability(&cpu.frequency_mhz, |&mhz| format!("{mhz} MHz"));
            let total = format_availability(&cpu.total_utilization_pct, |&p| format_pct(p));

            writeln!(out, "  Model:  {brand}")?;
            writeln!(
                out,
                "  Cores:  {physical} physical / {} logical | Freq: {freq} | Total: {total}",
                cpu.logical_cores
            )?;

            if !cpu.per_core_utilization_pct.is_empty() {
                writeln!(out, "  Per-Core:")?;
                for chunk in cpu.per_core_utilization_pct.chunks(4) {
                    let entries: Vec<String> = chunk
                        .iter()
                        .map(|core| {
                            let pct =
                                format_availability(&core.utilization_pct, |&p| format_pct(p));
                            format!("C{:02}: {:>7}", core.core_index, pct)
                        })
                        .collect();
                    writeln!(out, "    {}", entries.join("   "))?;
                }
            }
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "  N/A ({reason})")?;
        }
    }
    writeln!(out)?;

    // Memory (explicitly separating Physical RAM from Swap/Pagefile)
    writeln!(out, "[Memory]")?;
    match &snapshot.memory {
        MetricAvailability::Available(mem) => {
            let ram_pct = format_availability(&mem.ram_utilization_pct, |&p| format_pct(p));
            let ram_avail = format_availability(&mem.ram_available_bytes, |&b| format_bytes_iec(b));
            let swap_pct = format_availability(&mem.swap_utilization_pct, |&p| format_pct(p));

            writeln!(
                out,
                "  Physical RAM:  {} / {} ({ram_pct}) | Available: {ram_avail}",
                format_bytes_iec(mem.ram_used_bytes),
                format_bytes_iec(mem.ram_total_bytes),
            )?;
            writeln!(
                out,
                "  Swap/Pagefile: {} / {} ({swap_pct}) | Free: {}",
                format_bytes_iec(mem.swap_used_bytes),
                format_bytes_iec(mem.swap_total_bytes),
                format_bytes_iec(mem.swap_free_bytes),
            )?;
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "  N/A ({reason})")?;
        }
    }
    writeln!(out)?;

    // Disks
    writeln!(out, "[Disks]")?;
    match &snapshot.disks {
        MetricAvailability::Available(disks) => {
            if disks.volumes.is_empty() {
                writeln!(out, "  (no disk volumes detected)")?;
            } else {
                writeln!(
                    out,
                    "  {:<16} {:<8} {:<6} {:>21} {:>10} {:>7} {:>12} {:>12}",
                    "Mount", "FS", "Kind", "Used / Total", "Avail", "Use%", "Read/s", "Write/s"
                )?;
                for vol in &disks.volumes {
                    let used_total = format!(
                        "{} / {}",
                        format_bytes_iec(vol.used_bytes),
                        format_bytes_iec(vol.total_bytes)
                    );
                    let avail = format_bytes_iec(vol.available_bytes);
                    let pct = format_availability(&vol.utilization_pct, |&p| format_pct(p));
                    let read_rate =
                        format_availability(&vol.read_rate_bytes_per_sec, |&r| format_rate_iec(r));
                    let write_rate =
                        format_availability(&vol.write_rate_bytes_per_sec, |&r| format_rate_iec(r));

                    writeln!(
                        out,
                        "  {:<16} {:<8} {:<6} {:>21} {:>10} {:>7} {:>12} {:>12}",
                        truncate_str(&vol.mount_point, 16),
                        truncate_str(&vol.file_system, 8),
                        truncate_str(&vol.kind, 6),
                        used_total,
                        avail,
                        pct,
                        read_rate,
                        write_rate,
                    )?;
                }
            }
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "  N/A ({reason})")?;
        }
    }
    writeln!(out)?;

    // Network
    writeln!(out, "[Network]")?;
    match &snapshot.networks {
        MetricAvailability::Available(net) => {
            let total_rx =
                format_availability(&net.total_rx_rate_bytes_per_sec, |&r| format_rate_iec(r));
            let total_tx =
                format_availability(&net.total_tx_rate_bytes_per_sec, |&r| format_rate_iec(r));
            writeln!(out, "  Aggregate: Down {total_rx} | Up {total_tx}")?;

            if net.interfaces.is_empty() {
                writeln!(out, "  (no network interfaces detected)")?;
            } else {
                writeln!(
                    out,
                    "  {:<22} {:>12} {:>12} {:>12} {:>12}",
                    "Interface", "RX Total", "TX Total", "Down/s", "Up/s"
                )?;
                for iface in &net.interfaces {
                    let down = format_availability(&iface.download_rate_bytes_per_sec, |&r| {
                        format_rate_iec(r)
                    });
                    let up = format_availability(&iface.upload_rate_bytes_per_sec, |&r| {
                        format_rate_iec(r)
                    });
                    writeln!(
                        out,
                        "  {:<22} {:>12} {:>12} {:>12} {:>12}",
                        truncate_str(&iface.name, 22),
                        format_bytes_iec(iface.received_bytes_total),
                        format_bytes_iec(iface.transmitted_bytes_total),
                        down,
                        up,
                    )?;
                }
            }
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "  N/A ({reason})")?;
        }
    }
    writeln!(out)?;

    // Top Processes
    writeln!(out, "[Top Processes]")?;
    match &snapshot.processes {
        MetricAvailability::Available(procs) => {
            let shown = procs.processes.len().min(top_processes);
            writeln!(
                out,
                "  Showing {shown} of {} processes (sorted by {})",
                procs.total_process_count, procs.sorted_by
            )?;
            if shown > 0 {
                write_process_table(out, &procs.processes[..shown])?;
            }
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "  N/A ({reason})")?;
        }
    }

    write_issues_section(out, snapshot)?;

    out.flush()
}

/// Write a streaming watch-mode `SystemSnapshot` as either compact NDJSON or a concise tick block.
pub fn write_watch_snapshot(
    out: &mut dyn io::Write,
    snapshot: &SystemSnapshot,
    top_processes: usize,
    json: bool,
) -> io::Result<()> {
    if json {
        serde_json::to_writer(&mut *out, snapshot).map_err(io::Error::other)?;
        writeln!(out)?;
        return out.flush();
    }

    let dt_display = snapshot
        .elapsed_ms
        .map_or_else(|| "baseline".to_owned(), |ms| format!("{ms}ms"));

    writeln!(
        out,
        "=== PULSE Watch | Tick #{} | {} | dt={dt_display} ===",
        snapshot.tick_number, snapshot.timestamp_rfc3339
    )?;

    // Compact CPU
    match &snapshot.cpu {
        MetricAvailability::Available(cpu) => {
            let total = format_availability(&cpu.total_utilization_pct, |&p| format_pct(p));
            let freq = format_availability(&cpu.frequency_mhz, |&mhz| format!("{mhz} MHz"));
            writeln!(
                out,
                "CPU:     {total} ({} logical cores, {freq})",
                cpu.logical_cores
            )?;
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "CPU:     N/A ({reason})")?;
        }
    }

    // Compact Physical RAM + Swap/Pagefile
    match &snapshot.memory {
        MetricAvailability::Available(mem) => {
            let ram_pct = format_availability(&mem.ram_utilization_pct, |&p| format_pct(p));
            let swap_pct = format_availability(&mem.swap_utilization_pct, |&p| format_pct(p));
            writeln!(
                out,
                "RAM:     {} / {} ({ram_pct}) | Swap/Pagefile: {} / {} ({swap_pct})",
                format_bytes_iec(mem.ram_used_bytes),
                format_bytes_iec(mem.ram_total_bytes),
                format_bytes_iec(mem.swap_used_bytes),
                format_bytes_iec(mem.swap_total_bytes),
            )?;
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "RAM:     N/A ({reason})")?;
        }
    }

    // Compact Disk totals
    match &snapshot.disks {
        MetricAvailability::Available(disks) => {
            let total_used: u64 = disks.volumes.iter().map(|v| v.used_bytes).sum();
            let total_cap: u64 = disks.volumes.iter().map(|v| v.total_bytes).sum();
            let read_sum =
                sum_available_rates(disks.volumes.iter().map(|v| &v.read_rate_bytes_per_sec));
            let write_sum =
                sum_available_rates(disks.volumes.iter().map(|v| &v.write_rate_bytes_per_sec));
            let read_str = read_sum.map_or_else(|| "N/A".to_owned(), format_rate_iec);
            let write_str = write_sum.map_or_else(|| "N/A".to_owned(), format_rate_iec);
            writeln!(
                out,
                "Disk:    {} vol(s) | {} / {} | R: {read_str} | W: {write_str}",
                disks.volumes.len(),
                format_bytes_iec(total_used),
                format_bytes_iec(total_cap),
            )?;
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "Disk:    N/A ({reason})")?;
        }
    }

    // Compact Network totals
    match &snapshot.networks {
        MetricAvailability::Available(net) => {
            let total_rx =
                format_availability(&net.total_rx_rate_bytes_per_sec, |&r| format_rate_iec(r));
            let total_tx =
                format_availability(&net.total_tx_rate_bytes_per_sec, |&r| format_rate_iec(r));
            writeln!(
                out,
                "Network: {} iface(s) | Down: {total_rx} | Up: {total_tx}",
                net.interfaces.len(),
            )?;
        }
        MetricAvailability::Unavailable(reason) => {
            writeln!(out, "Network: N/A ({reason})")?;
        }
    }

    // Compact Top Processes
    if top_processes > 0 {
        match &snapshot.processes {
            MetricAvailability::Available(procs) => {
                let shown = procs.processes.len().min(top_processes);
                writeln!(
                    out,
                    "Processes (top {shown}/{} by {}):",
                    procs.total_process_count, procs.sorted_by
                )?;
                if shown > 0 {
                    write_process_table(out, &procs.processes[..shown])?;
                }
            }
            MetricAvailability::Unavailable(reason) => {
                writeln!(out, "Processes: N/A ({reason})")?;
            }
        }
    }

    write_issues_section(out, snapshot)?;
    writeln!(out)?;

    out.flush()
}

fn write_process_table(out: &mut dyn io::Write, entries: &[ProcessEntry]) -> io::Result<()> {
    writeln!(
        out,
        "  {:>7} {:<24} {:<10} {:>8} {:>12} {:>12}",
        "PID", "Name", "Status", "CPU%", "Phys RAM", "Virt RAM"
    )?;
    for proc_entry in entries {
        let cpu_pct = format_availability(&proc_entry.cpu_utilization_pct, |&p| format_pct(p));
        writeln!(
            out,
            "  {:>7} {:<24} {:<10} {:>8} {:>12} {:>12}",
            proc_entry.pid,
            truncate_str(&proc_entry.name, 24),
            truncate_str(&proc_entry.status, 10),
            cpu_pct,
            format_bytes_iec(proc_entry.memory_rss_bytes),
            format_bytes_iec(proc_entry.virtual_memory_bytes),
        )?;
    }
    Ok(())
}

fn write_issues_section(out: &mut dyn io::Write, snapshot: &SystemSnapshot) -> io::Result<()> {
    if !snapshot.issues.is_empty() {
        writeln!(out)?;
        writeln!(out, "[Collector Warnings]")?;
        for issue in &snapshot.issues {
            writeln!(out, "  - [{}] {}", issue.collector, issue.message)?;
        }
    }
    Ok(())
}

fn sum_available_rates<'a>(iter: impl Iterator<Item = &'a MetricAvailability<f64>>) -> Option<f64> {
    let mut sum = 0.0_f64;
    let mut any = false;
    for item in iter {
        if let Some(&rate) = item.as_option() {
            sum += rate;
            any = true;
        }
    }
    any.then_some(sum)
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let char_count = s.chars().count();
    if char_count <= max_chars {
        return s.to_owned();
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}
