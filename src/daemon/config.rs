use std::path::PathBuf;

pub const SOCKET_PATH: &str = "/run/telemetry/telemetry.sock";
pub const SOCKET_PERMS: u32 = 0o660;
pub const MAX_CONNECTIONS: usize = 10;
pub const PROC_STAT_PATH: &str = "/proc/stat";
pub const PROC_MEMINFO_PATH: &str = "/proc/meminfo";
pub const MEMORY_MAX_MB: u64 = 1_000_000;
pub const READ_BUFFER_SIZE: usize = 4096;
pub const MAX_RESPONSE_SIZE: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub socket_path: PathBuf,
    pub socket_perms: u32,
    pub max_connections: usize,
    pub proc_stat_path: PathBuf,
    pub proc_meminfo_path: PathBuf,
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
            proc_stat_path: PROC_STAT_PATH.into(),
            proc_meminfo_path: PROC_MEMINFO_PATH.into(),
            memory_max_mb: MEMORY_MAX_MB,
            read_buffer_size: READ_BUFFER_SIZE,
            max_response_size: MAX_RESPONSE_SIZE,
        }
    }
}
