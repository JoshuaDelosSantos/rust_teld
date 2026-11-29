use std::{error::Error, fmt};

use super::{
    config::Config,
    metrics::{CPUMetrics, MemoryMetrics},
};

const CPU_TOTAL_TOLERANCE_PERCENT: f64 = 0.1;

#[derive(Debug, Clone, PartialEq)]
pub enum ValidationError {
    CpuPercentageOutOfRange {
        metric: &'static str,
        value: f64,
        min: f64,
        max: f64,
    },
    CpuPercentagesDoNotSumTo100 {
        total: f64,
    },
    MemoryUsageIsZero,
    MemoryUsageExceedsLimit {
        value_mb: u64,
        max_mb: u64,
    },
    MemoryPercentageOutOfRange {
        value: f64,
    },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CpuPercentageOutOfRange {
                metric,
                value,
                min,
                max,
            } => write!(
                formatter,
                "{metric} CPU usage {value}% is outside the configured range {min}%..={max}%"
            ),
            Self::CpuPercentagesDoNotSumTo100 { total } => {
                write!(
                    formatter,
                    "CPU percentages sum to {total}%, expected approximately 100%"
                )
            }
            Self::MemoryUsageIsZero => write!(formatter, "Memory usage must be greater than zero"),
            Self::MemoryUsageExceedsLimit { value_mb, max_mb } => write!(
                formatter,
                "Memory usage {value_mb} MB exceeds the configured maximum of {max_mb} MB"
            ),
            Self::MemoryPercentageOutOfRange { value } => {
                write!(
                    formatter,
                    "Memory usage {value}% is outside the range 0%..=100%"
                )
            }
        }
    }
}

impl Error for ValidationError {}

pub fn validate_cpu_metrics(metrics: &CPUMetrics, config: &Config) -> Result<(), ValidationError> {
    validate_cpu_percentage("user", metrics.cpu_user_percent, config)?;
    validate_cpu_percentage("system", metrics.cpu_system_percent, config)?;
    validate_cpu_percentage("idle", metrics.cpu_idle_percent, config)?;

    let total = metrics.cpu_user_percent + metrics.cpu_system_percent + metrics.cpu_idle_percent;
    if (total - 100.0).abs() > CPU_TOTAL_TOLERANCE_PERCENT {
        return Err(ValidationError::CpuPercentagesDoNotSumTo100 { total });
    }

    Ok(())
}

pub fn validate_memory_metrics(
    metrics: &MemoryMetrics,
    config: &Config,
) -> Result<(), ValidationError> {
    if metrics.memory_used_mb == 0 {
        return Err(ValidationError::MemoryUsageIsZero);
    }

    if metrics.memory_used_mb > config.memory_max_mb {
        return Err(ValidationError::MemoryUsageExceedsLimit {
            value_mb: metrics.memory_used_mb,
            max_mb: config.memory_max_mb,
        });
    }

    if !metrics.memory_percent.is_finite() || !(0.0..=100.0).contains(&metrics.memory_percent) {
        return Err(ValidationError::MemoryPercentageOutOfRange {
            value: metrics.memory_percent,
        });
    }

    Ok(())
}

fn validate_cpu_percentage(
    metric: &'static str,
    value: f64,
    config: &Config,
) -> Result<(), ValidationError> {
    if !value.is_finite() || value < config.cpu_min_percent || value > config.cpu_max_percent {
        return Err(ValidationError::CpuPercentageOutOfRange {
            metric,
            value,
            min: config.cpu_min_percent,
            max: config.cpu_max_percent,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_cpu_metrics_within_bounds_and_balanced_total() {
        let metrics = CPUMetrics {
            cpu_user_percent: 25.0,
            cpu_system_percent: 15.0,
            cpu_idle_percent: 60.0,
        };

        assert!(validate_cpu_metrics(&metrics, &Config::default()).is_ok());
    }

    #[test]
    fn rejects_cpu_metric_above_configured_range() {
        let metrics = CPUMetrics {
            cpu_user_percent: 100.1,
            cpu_system_percent: 0.0,
            cpu_idle_percent: 0.0,
        };

        assert!(matches!(
            validate_cpu_metrics(&metrics, &Config::default()),
            Err(ValidationError::CpuPercentageOutOfRange { metric: "user", .. })
        ));
    }

    #[test]
    fn rejects_cpu_percentages_that_do_not_sum_to_100() {
        let metrics = CPUMetrics {
            cpu_user_percent: 25.0,
            cpu_system_percent: 15.0,
            cpu_idle_percent: 50.0,
        };

        assert!(matches!(
            validate_cpu_metrics(&metrics, &Config::default()),
            Err(ValidationError::CpuPercentagesDoNotSumTo100 { .. })
        ));
    }

    #[test]
    fn accepts_memory_metrics_within_bounds() {
        let metrics = MemoryMetrics {
            memory_used_mb: 500,
            memory_available_mb: 500,
            memory_percent: 50.0,
        };

        assert!(validate_memory_metrics(&metrics, &Config::default()).is_ok());
    }

    #[test]
    fn rejects_memory_usage_above_configured_limit() {
        let config = Config {
            memory_max_mb: 499,
            ..Config::default()
        };
        let metrics = MemoryMetrics {
            memory_used_mb: 500,
            memory_available_mb: 500,
            memory_percent: 50.0,
        };

        assert!(matches!(
            validate_memory_metrics(&metrics, &config),
            Err(ValidationError::MemoryUsageExceedsLimit {
                value_mb: 500,
                max_mb: 499
            })
        ));
    }

    #[test]
    fn rejects_non_finite_memory_percentage() {
        let metrics = MemoryMetrics {
            memory_used_mb: 500,
            memory_available_mb: 500,
            memory_percent: f64::NAN,
        };

        assert!(matches!(
            validate_memory_metrics(&metrics, &Config::default()),
            Err(ValidationError::MemoryPercentageOutOfRange { .. })
        ));
    }
}
