use std::{
    fs,
    io::{self, ErrorKind},
    thread,
    time::Duration,
};

use serde::Serialize;

use super::config::Config;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CPUMetrics {
    pub cpu_user_percent: f64,
    pub cpu_system_percent: f64,
    pub cpu_idle_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemoryMetrics {
    pub memory_used_mb: u64,
    pub memory_available_mb: u64,
    pub memory_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CpuCounters {
    user: u64,
    system: u64,
    idle: u64,
}

pub fn read_cpu_metrics(config: &Config) -> io::Result<CPUMetrics> {
    if config.sample_interval_ms == 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "CPU sample interval must be greater than zero",
        ));
    }

    let first = read_cpu_counters(&config.proc_stat_path)?;
    thread::sleep(Duration::from_millis(config.sample_interval_ms));
    let second = read_cpu_counters(&config.proc_stat_path)?;
    calculate_cpu_metrics(first, second)
}

pub fn read_memory_metrics(config: &Config) -> io::Result<MemoryMetrics> {
    let contents = fs::read_to_string(&config.proc_meminfo_path)?;
    parse_memory_metrics(&contents)
}

fn read_cpu_counters(path: &std::path::Path) -> io::Result<CpuCounters> {
    let contents = fs::read_to_string(path)?;
    parse_cpu_counters(&contents)
}

fn parse_cpu_counters(contents: &str) -> io::Result<CpuCounters> {
    let line = contents
        .lines()
        .find(|line| line.split_whitespace().next() == Some("cpu"))
        .ok_or_else(|| invalid_data("Missing aggregate CPU counters"))?;
    let mut fields = line.split_whitespace();
    fields.next();

    let values = fields
        .map(|field| {
            field
                .parse::<u64>()
                .map_err(|_| invalid_data("Invalid CPU counter"))
        })
        .collect::<io::Result<Vec<_>>>()?;

    if values.len() < 4 {
        return Err(invalid_data("Incomplete aggregate CPU counters"));
    }

    let field = |index: usize| values.get(index).copied().unwrap_or(0);

    Ok(CpuCounters {
        user: checked_sum([field(0), field(1)])?,
        system: checked_sum([field(2), field(5), field(6), field(7)])?,
        idle: checked_sum([field(3), field(4)])?,
    })
}

fn calculate_cpu_metrics(previous: CpuCounters, current: CpuCounters) -> io::Result<CPUMetrics> {
    let user = current
        .user
        .checked_sub(previous.user)
        .ok_or_else(|| invalid_data("CPU user counter decreased"))?;
    let system = current
        .system
        .checked_sub(previous.system)
        .ok_or_else(|| invalid_data("CPU system counter decreased"))?;
    let idle = current
        .idle
        .checked_sub(previous.idle)
        .ok_or_else(|| invalid_data("CPU idle counter decreased"))?;
    let total = checked_sum([user, system, idle])?;

    if total == 0 {
        return Err(invalid_data("CPU counters did not advance between samples"));
    }

    Ok(CPUMetrics {
        cpu_user_percent: percentage(user, total),
        cpu_system_percent: percentage(system, total),
        cpu_idle_percent: percentage(idle, total),
    })
}

fn parse_memory_metrics(contents: &str) -> io::Result<MemoryMetrics> {
    let total_kb = parse_meminfo_value(contents, "MemTotal")?;
    let available_kb = parse_meminfo_value(contents, "MemAvailable")?;

    if total_kb == 0 {
        return Err(invalid_data("Total memory must be greater than zero"));
    }

    let used_kb = total_kb
        .checked_sub(available_kb)
        .ok_or_else(|| invalid_data("Available memory exceeds total memory"))?;

    Ok(MemoryMetrics {
        memory_used_mb: used_kb / 1024,
        memory_available_mb: available_kb / 1024,
        memory_percent: percentage(used_kb, total_kb),
    })
}

fn parse_meminfo_value(contents: &str, key: &str) -> io::Result<u64> {
    let value = contents
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name == key).then_some(value)
        })
        .ok_or_else(|| invalid_data(format!("Missing {key} in /proc/meminfo")))?;

    let mut parts = value.split_whitespace();
    let amount = parts
        .next()
        .ok_or_else(|| invalid_data(format!("Missing value for {key}")))?
        .parse::<u64>()
        .map_err(|_| invalid_data(format!("Invalid value for {key}")))?;

    if parts.next() != Some("kB") {
        return Err(invalid_data(format!("Expected {key} to use kB units")));
    }

    Ok(amount)
}

fn checked_sum<const N: usize>(values: [u64; N]) -> io::Result<u64> {
    values.into_iter().try_fold(0_u64, |total, value| {
        total
            .checked_add(value)
            .ok_or_else(|| invalid_data("Metric counter sum overflowed"))
    })
}

fn percentage(part: u64, total: u64) -> f64 {
    (part as f64 / total as f64) * 100.0
}

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_cpu_percentages_from_counter_deltas() {
        let previous = parse_cpu_counters("cpu 100 0 100 700 100 0 0 0\n").unwrap();
        let current = parse_cpu_counters("cpu 120 0 130 840 110 0 0 0\n").unwrap();

        let metrics = calculate_cpu_metrics(previous, current).unwrap();

        assert_eq!(
            metrics,
            CPUMetrics {
                cpu_user_percent: 10.0,
                cpu_system_percent: 15.0,
                cpu_idle_percent: 75.0,
            }
        );
    }

    #[test]
    fn rejects_cpu_counters_that_decrease() {
        let previous = parse_cpu_counters("cpu 100 0 100 700\n").unwrap();
        let current = parse_cpu_counters("cpu 90 0 100 700\n").unwrap();

        assert_eq!(
            calculate_cpu_metrics(previous, current).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn calculates_memory_usage_from_meminfo() {
        let meminfo = "MemTotal: 1024000 kB\nMemAvailable: 512000 kB\nCached: 128000 kB\n";

        let metrics = parse_memory_metrics(meminfo).unwrap();

        assert_eq!(
            metrics,
            MemoryMetrics {
                memory_used_mb: 500,
                memory_available_mb: 500,
                memory_percent: 50.0,
            }
        );
    }

    #[test]
    fn rejects_available_memory_greater_than_total() {
        let meminfo = "MemTotal: 100 kB\nMemAvailable: 101 kB\n";

        assert_eq!(
            parse_memory_metrics(meminfo).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
}
