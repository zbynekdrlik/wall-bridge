//! When the card has to be asked for its displays again (#40). The full read, with the modes of
//! each display, cost the running wall 1-2 refreshes on SNV (22.12.2026), so it is done only for a
//! display that was not there before. What is connected comes from the list of targets, which the
//! keeper reads every 10 s on a running wall without a missed refresh.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Nothing,
    Changed {
        /// The connected displays, by id, and whether each is on the Windows desktop.
        now: Vec<(String, bool)>,
        /// One of them is new.
        read: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct DisplayWatch {
    /// The joined wall (a part of its id): it is no display to choose, so it is never read.
    wall: Option<String>,
    /// The last look. A plug event comes and goes a few times, so two must agree.
    last: Option<Vec<(String, bool)>>,
    told: Vec<(String, bool)>,
    known: Vec<String>,
}

impl DisplayWatch {
    pub fn new(wall: Option<String>) -> DisplayWatch {
        DisplayWatch {
            wall,
            ..Default::default()
        }
    }

    /// These displays were read.
    pub fn displays_read(&mut self, ids: Vec<String>) {
        self.known = ids;
    }

    /// The user had the displays read: what is there now counts as untold, so a display that the
    /// read missed is noticed at the next looks.
    pub fn look_afresh(&mut self) {
        self.told.clear();
    }

    /// `targets` are the lines of `wb_scanout::list_targets`.
    pub fn look(&mut self, targets: &[String]) -> Look {
        let mut now: Vec<(String, bool)> = targets
            .iter()
            .filter_map(|t| t.strip_suffix(" connected=true"))
            .filter_map(|t| t.rsplit_once(" usage="))
            .map(|(id, usage)| (id.to_string(), usage != "2"))
            .collect();
        now.sort();
        now.dedup();
        if self.last.as_ref() != Some(&now) {
            self.last = Some(now);
            return Look::Nothing;
        }
        if self.told == now {
            return Look::Nothing;
        }
        let wall = |id: &str| self.wall.as_ref().is_some_and(|w| id.contains(w));
        let new = |id: &String| !self.known.contains(id) && !wall(id);
        let read = now.iter().any(|(id, _)| new(id));
        self.known = now.iter().map(|(id, _)| id.clone()).collect();
        self.told = now.clone();
        Look::Changed { now, read }
    }
}
