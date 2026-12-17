#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TuiRuntimeOptions {
    pub refresh_interval_ms: u64,
    pub sampling_interval_ms: u64,
}

pub fn foundation_banner(opts: TuiRuntimeOptions) -> String {
    format!(
        "PULSE TUI foundation ready (refresh: {} ms, sampling: {} ms)",
        opts.refresh_interval_ms, opts.sampling_interval_ms
    )
}
