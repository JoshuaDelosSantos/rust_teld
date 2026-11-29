use std::path::PathBuf;

pub const SOCKET_PATH: &str = "/run/telemetry/telemetry.sock";
pub const SOCKET_PERMS: u32 = 0o660;
pub const MAX_CONNECTIONS: usize = 10;
pub const SAMPLE_INTERVAL_MS: u64 = 100;
pub const PROC_STAT_PATH: &str = "/proc/stat";
pub const PROC_MEMINFO_PATH: &str = "/proc/meminfo";
pub const CPU_MIN_PERCENT: f64 = 0.0;
pub const CPU_MAX_PERCENT: f64 = 100.0;
pub const MEMORY_MAX_MB: u64 = 1_000_000;
pub const READ_BUFFER_SIZE: usize = 4096;
pub const MAX_RESPONSE_SIZE: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub socket_path: PathBuf,
    pub socket_perms: u32,
    pub max_connections: usize,
    pub sample_interval_ms: u64,
    pub proc_stat_path: PathBuf,
    pub proc_meminfo_path: PathBuf,
    pub cpu_min_percent: f64,
    pub cpu_max_percent: f64,
    pub memory_max_mb: u64,
    pub read_buffer_size: usize,
    pub max_response_size: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            socket_path: SOCKET_PATH.into(),
            socket_perms: SOCKET_PERMS,
            max_connections: MAX_CONNECTIONS,
            sample_interval_ms: SAMPLE_INTERVAL_MS,
            proc_stat_path: PROC_STAT_PATH.into(),
            proc_meminfo_path: PROC_MEMINFO_PATH.into(),
            cpu_min_percent: CPU_MIN_PERCENT,
            cpu_max_percent: CPU_MAX_PERCENT,
            memory_max_mb: MEMORY_MAX_MB,
            read_buffer_size: READ_BUFFER_SIZE,
            max_response_size: MAX_RESPONSE_SIZE,
        }
    }
}
