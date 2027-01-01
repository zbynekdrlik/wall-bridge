//! Counts how long the pictures took, and how many were missed.

use std::fmt;
use std::time::Duration;

#[derive(Debug, Default)]
pub struct Counter {
    /// Of each picture, in microseconds.
    took: Vec<u32>,
    /// The part of it until the card had the work.
    wrote: Vec<u32>,
    missed: u64,
}

/// What came out. Times are in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    pub pictures: usize,
    pub missed: u64,
    pub p50: f64,
    pub p99: f64,
    pub worst: f64,
    /// As `p99`, until the card had the work. The rest of it waits for the card.
    pub wrote: f64,
}

impl Counter {
    /// A picture was drawn and read back, and so many before it were left out.
    pub fn drawn(&mut self, wrote: Duration, took: Duration, missed: u64) {
        let number = |time: Duration| time.as_micros().try_into().unwrap_or(u32::MAX);
        self.wrote.push(number(wrote));
        self.took.push(number(took));
        self.missed += missed;
    }

    pub fn report(&self) -> Report {
        let [took, wrote] = [&self.took, &self.wrote].map(|times| {
            let mut times = times.clone();
            times.sort_unstable();
            times
        });
        Report {
            pictures: took.len(),
            missed: self.missed,
            p50: of(&took, 50),
            p99: of(&took, 99),
            worst: of(&took, 100),
            wrote: of(&wrote, 99),
        }
    }
}

/// The time that so many of a hundred pictures did not exceed. `times` are in order.
fn of(times: &[u32], hundredth: usize) -> f64 {
    let at = (times.len() * hundredth).div_ceil(100).max(1) - 1;
    times.get(at).map_or(0.0, |us| f64::from(*us) / 1000.0)
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Report {
            pictures,
            missed,
            p50,
            p99,
            worst,
            wrote,
        } = self;
        write!(
            f,
            "pictures {pictures}, missed {missed}, p50 {p50:.2} ms, p99 {p99:.2} ms, worst {worst:.2} ms, \
             until the card had it p99 {wrote:.2} ms"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(took: impl IntoIterator<Item = u64>) -> Counter {
        let mut counter = Counter::default();
        for took in took {
            counter.drawn(
                Duration::from_micros(took / 2),
                Duration::from_micros(took),
                0,
            );
        }
        counter
    }

    #[test]
    fn so_many_of_a_hundred_took_no_longer() {
        // 1 to 200 ms, the longest first.
        let report = counted((1..=200).rev().map(|ms| ms * 1000)).report();
        assert_eq!(report.pictures, 200);
        assert_eq!(
            (report.p50, report.p99, report.worst),
            (100.0, 198.0, 200.0)
        );
        assert_eq!(report.wrote, 99.0);
        let report = counted([7500]).report();
        assert_eq!((report.p50, report.p99, report.worst), (7.5, 7.5, 7.5));
    }

    #[test]
    fn nothing_counted_is_all_zeros() {
        let text = Counter::default().report().to_string();
        assert_eq!(
            text,
            "pictures 0, missed 0, p50 0.00 ms, p99 0.00 ms, worst 0.00 ms, \
             until the card had it p99 0.00 ms"
        );
    }

    #[test]
    fn what_was_missed_is_added_up() {
        let mut counter = counted([1000, 3000]);
        counter.drawn(Duration::ZERO, Duration::from_micros(2000), 2);
        counter.drawn(Duration::ZERO, Duration::from_secs(9000), 1);
        let report = counter.report();
        assert_eq!((report.pictures, report.missed), (4, 3));
        assert_eq!(report.p50, 2.0);
        assert_eq!(report.worst, f64::from(u32::MAX) / 1000.0);
    }
}
