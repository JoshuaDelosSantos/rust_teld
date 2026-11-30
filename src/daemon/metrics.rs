use std::{
    fs,
    io::{self, ErrorKind},
};

use serde::Serialize;

use super::config::Config;

/// Cumulative CPU time since boot, in kernel ticks. Callers derive percentages
/// from the difference between two snapshots, so the tick unit cancels out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CpuCounters {
    pub user_ticks: u64,
    pub system_ticks: u64,
    pub idle_ticks: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MemoryMetrics {
    pub memory_used_mb: u64,
    pub memory_available_mb: u64,
    pub memory_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub cpu: CpuCounters,
    pub memory: MemoryMetrics,
}

pub fn read_snapshot(config: &Config) -> io::Result<Snapshot> {
    let cpu = parse_cpu_counters(&fs::read_to_string(&config.proc_stat_path)?)?;
    let memory = parse_memory_metrics(&fs::read_to_string(&config.proc_meminfo_path)?)?;

    Ok(Snapshot { cpu, memory })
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

    // Guest time is already included in user time, so fields 8 and 9 are ignored.
    Ok(CpuCounters {
        user_ticks: checked_sum([field(0), field(1)])?,
        system_ticks: checked_sum([field(2), field(5), field(6), field(7)])?,
        idle_ticks: checked_sum([field(3), field(4)])?,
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
    fn groups_cpu_counters_into_user_system_and_idle() {
        let counters =
            parse_cpu_counters("cpu 100 5 100 700 100 1 2 3 9 9\ncpu0 1 1 1 1\n").unwrap();

        assert_eq!(
            counters,
            CpuCounters {
                user_ticks: 105,
                system_ticks: 106,
                idle_ticks: 800,
            }
        );
    }

    #[test]
    fn rejects_incomplete_or_overflowing_cpu_counters() {
        assert_eq!(
            parse_cpu_counters("cpu 1 2 3\n").unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(
            parse_cpu_counters(&format!("cpu {} 1 0 0\n", u64::MAX))
                .unwrap_err()
                .kind(),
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
