//! Something that goes evenly from one value to another.

/// Goes evenly from one share to another.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ramp {
    from: f32,
    pub(crate) to: f32,
    began: f64,
    time: f32,
}

impl Ramp {
    pub(crate) fn stays(share: f32) -> Ramp {
        Ramp {
            from: share,
            to: share,
            began: 0.0,
            time: 0.0,
        }
    }

    /// It is at 0 and stays there.
    pub(crate) fn is_gone(&self, at: f64) -> bool {
        self.to == 0.0 && self.at(at) == 0.0
    }

    pub(crate) fn at(&self, at: f64) -> f32 {
        let gone = (at - self.began) as f32;
        if gone >= self.time {
            return self.to;
        }
        self.from + (self.to - self.from) * (gone / self.time).max(0.0)
    }

    /// From where it is now to `to`.
    pub(crate) fn turn(&mut self, to: f32, at: f64, time: f32) {
        *self = Ramp {
            from: self.at(at),
            to,
            began: at,
            time,
        };
    }
}
