use crate::domain::MetricAvailability;

/// Format a byte count using IEC binary units (`B`, `KiB`, `MiB`, `GiB`, `TiB`, base 1024).
pub fn format_bytes_iec(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit_idx = 0;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }

    format!("{value:.2} {}", UNITS[unit_idx])
}

/// Format a byte throughput rate using IEC binary units (`B/s`, `KiB/s`, `MiB/s`, `GiB/s`, base 1024).
pub fn format_rate_iec(bytes_per_sec: f64) -> String {
    const UNITS: [&str; 4] = ["B/s", "KiB/s", "MiB/s", "GiB/s"];

    if !bytes_per_sec.is_finite() {
        return "N/A".to_owned();
    }

    let mut value = bytes_per_sec.max(0.0);
    let mut unit_idx = 0;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }

    if unit_idx == 0 {
        format!("{value:.0} {}", UNITS[unit_idx])
    } else {
        format!("{value:.2} {}", UNITS[unit_idx])
    }
}

/// Format a percentage to one decimal place (e.g., `24.5%`).
pub fn format_pct(pct: f64) -> String {
    if !pct.is_finite() {
        return "N/A".to_owned();
    }
    format!("{pct:.1}%")
}

/// Format an uptime duration in seconds (e.g., `2d 04h 15m 08s` or `04h 15m 08s`).
pub fn format_uptime(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let minutes = (secs % 3_600) / 60;
    let seconds = secs % 60;

    if days > 0 {
        format!("{days}d {hours:02}h {minutes:02}m {seconds:02}s")
    } else {
        format!("{hours:02}h {minutes:02}m {seconds:02}s")
    }
}

/// Format a `MetricAvailability<T>`, explicitly rendering `N/A (<reason>)` when unavailable.
pub fn format_availability<T>(
    avail: &MetricAvailability<T>,
    fmt_fn: impl FnOnce(&T) -> String,
) -> String {
    match avail {
        MetricAvailability::Available(value) => fmt_fn(value),
        MetricAvailability::Unavailable(reason) => format!("N/A ({reason})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::UnavailableReason;

    #[test]
    fn formats_bytes_iec_units() {
        assert_eq!(format_bytes_iec(0), "0 B");
        assert_eq!(format_bytes_iec(512), "512 B");
        assert_eq!(format_bytes_iec(1024), "1.00 KiB");
        assert_eq!(format_bytes_iec(1536), "1.50 KiB");
        assert_eq!(format_bytes_iec(1024 * 1024), "1.00 MiB");
        assert_eq!(format_bytes_iec(1024 * 1024 * 1024), "1.00 GiB");
        assert_eq!(format_bytes_iec(2 * 1024_u64.pow(4)), "2.00 TiB");
    }

    #[test]
    fn formats_rate_iec_units() {
        assert_eq!(format_rate_iec(0.0), "0 B/s");
        assert_eq!(format_rate_iec(512.0), "512 B/s");
        assert_eq!(format_rate_iec(1024.0), "1.00 KiB/s");
        assert_eq!(format_rate_iec(2.5 * 1024.0 * 1024.0), "2.50 MiB/s");
        assert_eq!(format_rate_iec(1024.0_f64.powi(3)), "1.00 GiB/s");
        assert_eq!(format_rate_iec(f64::NAN), "N/A");
    }

    #[test]
    fn formats_percentages() {
        assert_eq!(format_pct(24.5), "24.5%");
        assert_eq!(format_pct(0.0), "0.0%");
        assert_eq!(format_pct(100.0), "100.0%");
        assert_eq!(format_pct(f64::INFINITY), "N/A");
    }

    #[test]
    fn formats_uptime_durations() {
        assert_eq!(format_uptime(0), "00h 00m 00s");
        assert_eq!(format_uptime(4 * 3600 + 15 * 60 + 8), "04h 15m 08s");
        assert_eq!(
            format_uptime(2 * 86_400 + 4 * 3600 + 15 * 60 + 8),
            "2d 04h 15m 08s"
        );
    }

    #[test]
    fn formats_availability_without_fake_zeros() {
        let avail = MetricAvailability::Available(42.5_f64);
        assert_eq!(format_availability(&avail, |v| format_pct(*v)), "42.5%");

        let unavail: MetricAvailability<f64> =
            MetricAvailability::Unavailable(UnavailableReason::WarmingUp);
        assert_eq!(
            format_availability(&unavail, |v| format_pct(*v)),
            "N/A (warming_up)"
        );
    }
}
