use std::fmt;
use std::time::Duration;

/// Stable benchmark identifier, e.g. `"kernel/integrate_aosoa"`.
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BenchId(pub String);

impl From<&str> for BenchId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Display for BenchId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchDescriptor {
    /// Workload origin. `timing` may be live even for a mock workload.
    pub meta: crate::ObservationMeta,
    pub id: BenchId,
    /// Grouping used by front ends, e.g. `"kernel"`, `"layout"`.
    pub group: String,
    pub description: String,
}

#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchRunConfig {
    pub warmup_iters: u32,
    pub samples: u32,
    /// Iterations timed together per sample; a sample is the per-iteration mean.
    pub iters_per_sample: u32,
}

impl Default for BenchRunConfig {
    fn default() -> Self {
        Self {
            warmup_iters: 10,
            samples: 100,
            iters_per_sample: 1,
        }
    }
}

/// Summary statistics over a set of timing samples.
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BenchStats {
    pub count: usize,
    pub min: Duration,
    pub max: Duration,
    pub mean: Duration,
    pub stddev: Duration,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
}

impl BenchStats {
    /// Returns `None` when `samples` is empty.
    pub fn from_samples(samples: &[Duration]) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();

        let secs: Vec<f64> = sorted.iter().map(Duration::as_secs_f64).collect();
        let n = secs.len() as f64;
        let mean = secs.iter().sum::<f64>() / n;
        let variance = secs.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / n;

        Some(Self {
            count: sorted.len(),
            min: sorted[0],
            max: sorted[sorted.len() - 1],
            mean: Duration::from_secs_f64(mean),
            stddev: Duration::from_secs_f64(variance.sqrt()),
            p50: percentile(&sorted, 0.50),
            p95: percentile(&sorted, 0.95),
            p99: percentile(&sorted, 0.99),
        })
    }
}

/// Nearest-rank percentile over pre-sorted samples.
fn percentile(sorted: &[Duration], q: f64) -> Duration {
    let rank = (q * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// Progress of a benchmark run.
#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq)]
pub enum BenchEvent {
    Started {
        meta: crate::ObservationMeta,
        id: BenchId,
        config: BenchRunConfig,
    },
    Sample {
        id: BenchId,
        index: u32,
        elapsed: Duration,
    },
    Finished {
        id: BenchId,
        stats: Option<BenchStats>,
    },
    Cancelled {
        id: BenchId,
    },
    /// The workload panicked or the runtime could not execute it.
    Failed {
        id: BenchId,
        reason: String,
    },
}

impl BenchEvent {
    pub fn id(&self) -> &BenchId {
        match self {
            Self::Started { id, .. }
            | Self::Sample { id, .. }
            | Self::Finished { id, .. }
            | Self::Cancelled { id }
            | Self::Failed { id, .. } => id,
        }
    }

    /// Whether this event ends a run.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Finished { .. } | Self::Cancelled { .. } | Self::Failed { .. }
        )
    }
}

#[cfg_attr(feature = "wire", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchError {
    Unknown(BenchId),
    /// Only one benchmark may run at a time.
    Busy(BenchId),
    /// No benchmark is running.
    NotRunning,
    InvalidConfig(String),
    /// The runtime is unavailable (e.g. its worker has shut down).
    Runtime(String),
}

impl fmt::Display for BenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "unknown benchmark `{id}`"),
            Self::Busy(id) => write!(f, "benchmark `{id}` is already running"),
            Self::NotRunning => f.write_str("no benchmark is running"),
            Self::InvalidConfig(why) => write!(f, "invalid benchmark config: {why}"),
            Self::Runtime(why) => write!(f, "bench runtime error: {why}"),
        }
    }
}

impl std::error::Error for BenchError {}

impl BenchRunConfig {
    pub fn validate(&self) -> Result<(), BenchError> {
        if self.samples == 0 {
            return Err(BenchError::InvalidConfig("samples must be > 0".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn empty_has_no_stats() {
        assert!(BenchStats::from_samples(&[]).is_none());
    }

    #[test]
    fn summarizes_samples() {
        let samples: Vec<_> = (1..=100).rev().map(ms).collect();
        let s = BenchStats::from_samples(&samples).unwrap();
        assert_eq!(s.count, 100);
        assert_eq!(s.min, ms(1));
        assert_eq!(s.max, ms(100));
        assert_eq!(s.p50, ms(50));
        assert_eq!(s.p95, ms(95));
        assert_eq!(s.p99, ms(99));
        assert!((s.mean.as_secs_f64() - 0.0505).abs() < 1e-9);
    }

    #[test]
    fn single_sample() {
        let s = BenchStats::from_samples(&[ms(7)]).unwrap();
        assert_eq!(s.p50, ms(7));
        assert_eq!(s.p99, ms(7));
        assert_eq!(s.stddev, Duration::ZERO);
    }
}
