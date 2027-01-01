//! Whether pictures still go out. What sends them can hang in a library of others, and then nobody else
//! would notice.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Nothing holds up sixty pictures a second for so long that goes on afterwards by itself.
const STILL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct Pulse(Arc<Mutex<Instant>>);

impl Pulse {
    pub fn new() -> Pulse {
        Pulse(Arc::new(Mutex::new(Instant::now())))
    }

    /// A picture went out now, or the wall is turned on and the first one is to come.
    pub fn beat(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    pub fn is_still(&self) -> bool {
        let last = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        STILL.checked_sub(last.elapsed()).is_none()
    }

    /// As if the last picture had gone out so long ago.
    #[cfg(test)]
    pub fn back(&self, ago: Duration) {
        *self.0.lock().unwrap() = Instant::now() - ago;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_seconds_without_a_picture_are_too_long() {
        let pulse = Pulse::new();
        assert!(!pulse.is_still());
        pulse.back(Duration::from_millis(1500));
        assert!(!pulse.is_still());
        pulse.back(Duration::from_millis(2100));
        assert!(pulse.is_still());
        pulse.clone().beat();
        assert!(!pulse.is_still());
    }
}
