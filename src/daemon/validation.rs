use std::{error::Error, fmt};

use super::{config::Config, metrics::MemoryMetrics};

// CPU counters need no bounds check here: they are cumulative, so only a
// consumer holding the previous snapshot can tell whether one went backwards.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationError {
    MemoryUsageIsZero,
    MemoryUsageExceedsLimit { value_mb: u64, max_mb: u64 },
    MemoryPercentageOutOfRange { value: f64 },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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

#[cfg(test)]
mod tests {
    use super::*;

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
