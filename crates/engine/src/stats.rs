use serde::Serialize;

/// The documented period of the telemetry stream.
const PERIOD_US: f64 = 16_000.0;
/// Gaps beyond this are pauses (controller asleep), not lost packets.
const PAUSE_US: u64 = 1_000_000;

/// Running timing statistics of the telemetry stream.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    last: Option<u64>,
    samples: u64,
    intervals: u64,
    total_us: u64,
    squares: f64,
    longest_us: u64,
    lost: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub samples: u64,
    pub rate_hz: f64,
    /// Standard deviation of the time between samples.
    pub jitter_ms: f64,
    pub longest_gap_ms: f64,
    /// Estimated from gaps, assuming the documented 16 ms period.
    pub lost: u64,
}

impl Stats {
    pub fn push(&mut self, micros: u64) {
        self.samples += 1;
        let Some(last) = self.last.replace(micros) else { return };
        let gap = micros.saturating_sub(last);
        if gap >= PAUSE_US {
            return;
        }
        self.intervals += 1;
        self.total_us += gap;
        self.squares += (gap as f64).powi(2);
        self.longest_us = self.longest_us.max(gap);
        self.lost += ((gap as f64 / PERIOD_US).round() as u64).saturating_sub(1);
    }

    pub fn summary(&self) -> Summary {
        if self.intervals == 0 || self.total_us == 0 {
            return Summary { samples: self.samples, ..Default::default() };
        }
        let n = self.intervals as f64;
        let mean = self.total_us as f64 / n;
        Summary {
            samples: self.samples,
            rate_hz: 1e6 / mean,
            jitter_ms: (self.squares / n - mean * mean).max(0.0).sqrt() / 1000.0,
            longest_gap_ms: self.longest_us as f64 / 1000.0,
            lost: self.lost,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_rate_and_losses() {
        let mut stats = Stats::default();
        for n in (0..100).filter(|n| *n != 50 && *n != 51) {
            stats.push(n * 16_000);
        }
        let s = stats.summary();
        assert_eq!((s.samples, s.lost, s.longest_gap_ms), (98, 2, 48.0));
        stats.push(99 * 16_000 + 5_000_000); // slept
        assert_eq!(stats.summary().lost, 2);
    }

    #[test]
    fn steady_stream_is_62_5_hz() {
        let mut stats = Stats::default();
        (0..100).for_each(|n| stats.push(n * 16_000));
        let s = stats.summary();
        assert_eq!((s.rate_hz, s.jitter_ms, s.lost), (62.5, 0.0, 0));
        assert_eq!(Stats::default().summary(), Summary::default());
    }
}
