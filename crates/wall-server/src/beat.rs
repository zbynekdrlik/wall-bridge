//! When each picture is due. They are counted from the start, so nothing adds up over the hours, and
//! one that comes too late is left out, never made up for.

use std::time::Duration;

#[derive(Debug)]
pub struct Beat {
    a_second: u32,
    /// The number of the next picture.
    next: u64,
    /// Left out since somebody asked.
    missed: u64,
}

impl Beat {
    pub fn new(a_second: u32) -> Beat {
        Beat {
            a_second,
            next: 0,
            missed: 0,
        }
    }

    /// `now` is the time since the start. Gives the time at which the next picture is due. Those whose
    /// time and the one of their successor have passed are left out.
    pub fn next(&mut self, now: Duration) -> Duration {
        let passed = (now.as_nanos() * u128::from(self.a_second) / 1_000_000_000) as u64;
        // A picture is still worth drawing until the next one is due.
        let missed = passed.saturating_sub(self.next);
        let number = self.next + missed;
        self.next = number + 1;
        self.missed += missed;
        self.at(number)
    }

    /// The picture that is due now is left out too.
    pub fn leave_out(&mut self) {
        self.missed += 1;
    }

    /// How many were left out since this was asked last.
    pub fn missed(&mut self) -> u64 {
        std::mem::take(&mut self.missed)
    }

    fn at(&self, number: u64) -> Duration {
        let nanos = u128::from(number) * 1_000_000_000;
        // Rounded up, so that at this time the picture counts as due.
        Duration::from_nanos(nanos.div_ceil(u128::from(self.a_second)) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn sixty_a_second_for_hours_without_drift() {
        let mut beat = Beat::new(60);
        let mut now = Duration::ZERO;
        for number in 0..60 * 3600 * 3 {
            let due = beat.next(now);
            assert!(due >= now, "{number}");
            now = due;
        }
        assert_eq!(beat.missed(), 0);
        // The last of three hours is due one picture before they end.
        assert_eq!(
            now,
            Duration::from_secs(3 * 3600) - Duration::from_nanos(16_666_666)
        );
    }

    #[test]
    fn a_picture_that_is_a_little_late_is_still_drawn() {
        let mut beat = Beat::new(50);
        assert_eq!(beat.next(MS(0)), MS(0));
        // The one of 20 ms is asked for at 39 ms.
        assert_eq!(beat.next(MS(39)), MS(20));
        assert_eq!(beat.next(MS(40)), MS(40));
        assert_eq!(beat.missed(), 0);
    }

    #[test]
    fn what_is_too_late_is_left_out_and_counted() {
        let mut beat = Beat::new(50);
        beat.next(MS(0));
        // 20, 40 and 60 ms are over when the one of 80 ms is due.
        assert_eq!(beat.next(MS(81)), MS(80));
        assert_eq!(beat.next(MS(82)), MS(100));
        assert_eq!(beat.missed(), 3);
        // 120 ms is over, and for the one of 140 ms there is no room.
        assert_eq!(beat.next(MS(145)), MS(140));
        beat.leave_out();
        beat.leave_out();
        assert_eq!((beat.missed(), beat.missed()), (3, 0));
    }
}
