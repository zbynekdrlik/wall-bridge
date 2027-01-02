//! Waiting until something can be drawn, but not for ever.

/// So many seconds a scene waits for its films, and a text for its letters. Then it comes, and what is
/// not there yet comes later.
const PATIENCE: f64 = 1.0;

/// What waits, and until when.
#[derive(Debug)]
pub struct Waiting<T>(Option<(T, f64)>);

impl<T> Waiting<T> {
    pub fn none() -> Waiting<T> {
        Waiting(None)
    }

    /// This waits from now on, and what waited before is forgotten.
    pub fn instead(&mut self, what: T, now: f64) {
        self.0 = Some((what, now + PATIENCE));
    }

    /// This waits from now on, unless something waits already.
    pub fn beside(&mut self, what: T, now: f64) {
        self.0.get_or_insert((what, now + PATIENCE));
    }

    pub fn what(&self) -> Option<&T> {
        self.0.as_ref().map(|(what, _)| what)
    }

    pub fn what_mut(&mut self) -> Option<&mut T> {
        self.0.as_mut().map(|(what, _)| what)
    }

    /// Gives it when it is ready or when it waited long enough, and says whether it is ready.
    pub fn take(&mut self, now: f64, is_ready: impl FnOnce(&T) -> bool) -> Option<(T, bool)> {
        let (what, until) = self.0.as_ref()?;
        let is_ready = is_ready(what);
        let is_over = now >= *until;
        if is_ready || is_over {
            self.0.take().map(|(what, _)| (what, is_ready))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_when_it_is_ready_or_after_a_second() {
        let mut waiting = Waiting::none();
        assert_eq!(waiting.take(0.0, |_: &&str| true), None);
        assert_eq!(waiting.what(), None);
        waiting.instead("a", 5.0);
        assert_eq!(waiting.take(5.0, |_| true), Some(("a", true)));
        assert_eq!(waiting.take(5.0, |_| true), None);
        waiting.instead("a", 5.0);
        assert_eq!(waiting.take(5.9, |_| false), None);
        assert_eq!(waiting.what(), Some(&"a"));
        assert_eq!(waiting.take(6.0, |_| false), Some(("a", false)));
        assert_eq!(waiting.take(9.0, |_| false), None);
    }

    #[test]
    fn something_new_has_its_own_second_only_when_it_is_instead() {
        let mut waiting = Waiting::none();
        waiting.instead("a", 5.0);
        waiting.beside("b", 5.5);
        assert_eq!(waiting.take(6.0, |_| false), Some(("a", false)));
        waiting.beside("b", 7.0);
        waiting.instead("x", 7.5);
        // What is changed waits no longer for that.
        *waiting.what_mut().unwrap() = "c";
        assert_eq!(waiting.take(8.0, |what| *what == "b"), None);
        assert_eq!(waiting.take(8.5, |_| false), Some(("c", false)));
        // And when nothing waits.
        waiting.beside("d", 9.0);
        assert_eq!(waiting.take(9.9, |_| false), None);
        assert_eq!(waiting.take(10.0, |_| false), Some(("d", false)));
    }
}
