//! A transfer's rate and the time it still needs, from the byte counts its progress reports.
use std::time::Duration;

/// How quickly the rate follows a change, in seconds: a measurement this old weighs 1/e of a new one.
const SMOOTHING: f64 = 4.0;
/// No time left is estimated before a phase has been measured for this long, so the first burst promises nothing.
const SETTLE: f64 = 3.0;
/// Samples closer together than this wait for the next one, so the rate is measured over time, not per read.
const STEP: f64 = 0.25;

/// The smoothed rate of one phase of a transfer. Sample it with the bytes done as often as convenient, including
/// while nothing arrives, so a stall slows the rate down.
#[derive(Clone, Debug, Default)]
pub struct TransferRate {
    phase: &'static str,
    /// When this phase was first sampled.
    started: f64,
    /// The last measured time and count.
    last: Option<(f64, u64)>,
    /// Bytes per second, smoothed.
    rate: Option<f64>,
}

impl TransferRate {
    /// Records that `done` bytes of `phase` were through `at` seconds after some fixed start. A new phase, or a
    /// count that went back, starts the measurement over.
    pub fn sample(&mut self, phase: &'static str, at: f64, done: u64) {
        let Some((then, before)) = self.last.filter(|(_, before)| phase == self.phase && done >= *before) else {
            *self = Self { phase, started: at, last: Some((at, done)), rate: None };
            return;
        };
        let elapsed = at - then;
        if elapsed < STEP {
            return;
        }
        let measured = (done - before) as f64 / elapsed;
        let weight = 1. - (-elapsed / SMOOTHING).exp();
        self.rate = Some(self.rate.map_or(measured, |rate| rate + weight * (measured - rate)));
        self.last = Some((at, done));
    }

    /// Bytes per second, once a step has been measured.
    pub fn per_second(&self) -> Option<f64> {
        self.rate
    }

    /// The time the rest of `total` needs at this rate. None until the phase has been measured for a few seconds,
    /// while nothing arrives, and once nothing is left.
    pub fn left(&self, total: u64) -> Option<Duration> {
        let (at, done) = self.last?;
        let rate = self.rate.filter(|rate| *rate > 0.)?;
        if at - self.started < SETTLE || done >= total {
            return None;
        }
        Duration::try_from_secs_f64((total - done) as f64 / rate).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    /// Samples `phase` every half second from `from` to `to` seconds at `per_second`, starting at `done` bytes.
    fn run(rate: &mut TransferRate, phase: &'static str, from: f64, to: f64, per_second: u64, mut done: u64) -> u64 {
        let mut at = from;
        while at <= to {
            rate.sample(phase, at, done);
            done += per_second / 2;
            at += 0.5;
        }
        done
    }

    #[test]
    fn a_steady_transfer_estimates_the_time_left_only_after_it_settles() {
        let mut rate = TransferRate::default();
        let total = 300 * MIB;
        run(&mut rate, "Downloading", 0., 1., 10 * MIB, 0);
        assert!(rate.per_second().is_some());
        assert_eq!(rate.left(total), None, "an estimate from the first second");
        let done = run(&mut rate, "Downloading", 1.5, 10., 10 * MIB, 15 * MIB);
        let left = rate.left(total).expect("an estimate once settled").as_secs_f64();
        let truth = (total - done + 5 * MIB) as f64 / (10 * MIB) as f64;
        assert!((left - truth).abs() < truth * 0.1, "{left} s left, truly {truth} s");
    }

    #[test]
    fn a_change_of_speed_moves_the_rate_gradually() {
        let mut rate = TransferRate::default();
        let done = run(&mut rate, "Downloading", 0., 10., 10 * MIB, 0);
        let steady = rate.per_second().expect("rate");
        rate.sample("Downloading", 10.5, done + 40 * MIB);
        let burst = rate.per_second().expect("rate");
        assert!(burst > steady && burst < (80 * MIB) as f64, "{steady} then {burst}");
        // Nothing arrives: the rate falls but does not drop to nothing at once, and the time left grows.
        let before = rate.left(1000 * MIB).expect("estimate");
        rate.sample("Downloading", 11.5, done + 40 * MIB);
        let stalled = rate.per_second().expect("rate");
        assert!(stalled < burst && stalled > 0.);
        assert!(rate.left(1000 * MIB).expect("estimate") > before);
    }

    #[test]
    fn a_new_phase_or_a_count_that_goes_back_starts_over() {
        let mut rate = TransferRate::default();
        let done = run(&mut rate, "Downloading", 0., 10., 10 * MIB, 0);
        assert!(rate.left(1000 * MIB).is_some());
        rate.sample("Checking existing image", 10.5, 0);
        assert_eq!((rate.per_second(), rate.left(1000 * MIB)), (None, None));
        run(&mut rate, "Downloading", 11., 20., 10 * MIB, done);
        rate.sample("Downloading", 20.5, 0);
        assert_eq!((rate.per_second(), rate.left(1000 * MIB)), (None, None));
    }

    #[test]
    fn nothing_is_left_once_the_count_reaches_the_total() {
        let mut rate = TransferRate::default();
        let done = run(&mut rate, "Downloading", 0., 10., 10 * MIB, 0);
        assert_eq!(rate.left(done - 5 * MIB), None);
    }
}
