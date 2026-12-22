//! Switching presets (#40): when a new preset replaces the running one, when it has come up,
//! and when the previous one comes back. Pure; the supervisor in wb-service starts and stops
//! the workers it asks for.

use crate::plan::{joins, preflight, Plan};
use crate::status::{foreign_span, wall_target_present};

/// Every output must hold its display this long before a new preset counts as up.
pub const SETTLE_MS: u64 = 3_000;
/// A new preset whose displays are there comes up within this long, or the previous one comes
/// back. An acquire takes ~1.7 s and the outputs open one after another; the rest is room for
/// the retries after 1, 2, 5 and 10 s.
pub const COME_UP_MS: u64 = 30_000;
/// The same when the keeper has to join the displays first: three reads 10 s apart, two driver
/// settles of 3 s, the Settings toggle (~10 s and 5 s) and the engine's next retry (10 s).
pub const JOIN_MS: u64 = 120_000;

/// One output's worker as the supervisor sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputFact {
    /// It holds its display.
    pub acquired: bool,
    /// Its thread is gone.
    pub ended: bool,
    /// Why it cannot show its picture.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The outputs already show exactly this; only the name changes.
    AlreadyOn,
    /// Stop the workers and start those of [`Switcher::running`], then call
    /// [`Switcher::started`].
    Switch,
    /// The running preset stays.
    Refuse(String),
    /// Another switch has not ended yet. Only the asker is told: the page shows that one.
    Busy(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    /// The new preset is up: save it as the active one.
    Confirm,
    /// The new preset did not come up. [`Switcher::running`] is the previous one again: replace
    /// the workers and call [`Switcher::started`].
    RollBack(String),
    /// The new preset did not come up and the previous one cannot: its displays are joined by
    /// now. The new one stays, without a deadline: replace its workers. [`Action::Confirm`]
    /// follows if it comes up.
    Stay(String),
    /// A worker of a settled preset is gone: leave the process, the task starts it again.
    Quit,
}

#[derive(Debug, Clone)]
struct Trial {
    previous: Plan,
    previous_waits: bool,
    started_ms: u64,
    limit_ms: u64,
}

#[derive(Debug, Clone)]
pub struct Switcher {
    running: Plan,
    trial: Option<Trial>,
    /// `running` never came up after [`Action::Stay`].
    waits: bool,
    /// Every output holds its display since then.
    up_since_ms: Option<u64>,
}

impl Switcher {
    /// `boot` has nothing to go back to: its workers retry until their displays are there.
    pub fn new(boot: Plan) -> Switcher {
        Switcher {
            running: boot,
            trial: None,
            waits: false,
            up_since_ms: None,
        }
    }

    /// The preset whose workers run or are to be started.
    pub fn running(&self) -> &Plan {
        &self.running
    }

    /// A new preset is being tried.
    pub fn on_trial(&self) -> bool {
        self.trial.is_some()
    }

    /// The running preset is not confirmed; the supervisor reads the workers' state only then.
    pub fn watched(&self) -> bool {
        self.on_trial() || self.waits
    }

    /// The page asks for a preset; `targets` are the displays there now.
    pub fn request(&mut self, want: Result<Plan, String>, targets: &[String]) -> Answer {
        if self.on_trial() {
            return Answer::Busy("Práve sa zapína iný preset.".into());
        }
        let want = match want {
            Ok(w) => w,
            Err(why) => return Answer::Refuse(why),
        };
        if want.same_outputs(&self.running) {
            if self.waits {
                return Answer::Busy("Tento preset sa už zapína, jeho výstupy čakajú.".into());
            }
            self.running = want;
            return Answer::AlreadyOn;
        }
        if let Err(why) = preflight(&self.running, &want, targets) {
            return Answer::Refuse(why);
        }
        let limit_ms = if joins(&self.running, &want) {
            JOIN_MS
        } else {
            COME_UP_MS
        };
        self.trial = Some(Trial {
            previous: std::mem::replace(&mut self.running, want),
            previous_waits: std::mem::take(&mut self.waits),
            started_ms: 0,
            limit_ms,
        });
        self.up_since_ms = None;
        Answer::Switch
    }

    /// The workers of [`Switcher::running`] were started at `now_ms`.
    pub fn started(&mut self, now_ms: u64) {
        if let Some(t) = &mut self.trial {
            t.started_ms = now_ms;
        }
    }

    /// One look at the workers. Of a confirmed preset only `ended` counts. `targets` reads the
    /// displays there now; it is asked only when the new preset is given up.
    pub fn tick(
        &mut self,
        now_ms: u64,
        outputs: &[OutputFact],
        targets: impl FnOnce() -> Vec<String>,
    ) -> Action {
        let ended = outputs.iter().any(|o| o.ended);
        if ended && self.trial.is_none() {
            return Action::Quit;
        }
        if !self.watched() {
            return Action::None;
        }
        if !ended && outputs.iter().all(|o| o.acquired && o.error.is_none()) {
            let since = *self.up_since_ms.get_or_insert(now_ms);
            if now_ms.saturating_sub(since) < SETTLE_MS {
                return Action::None;
            }
            self.trial = None;
            self.waits = false;
            return Action::Confirm;
        }
        self.up_since_ms = None;
        let over = |t: &mut Trial| ended || now_ms.saturating_sub(t.started_ms) >= t.limit_ms;
        let Some(t) = self.trial.take_if(over) else {
            return Action::None;
        };
        let why = why(&self.running, outputs);
        let targets = targets();
        let back = preflight(&self.running, &t.previous, &targets);
        let joined = joins(&t.previous, &self.running)
            && self.running.outputs.iter().any(|o| {
                wall_target_present(&targets, &o.monitor)
                    || foreign_span(&targets, &o.monitor).is_some()
            });
        if let (Err(e), true) = (&back, joined) {
            self.waits = true;
            return Action::Stay(format!("{why} Predošlý preset sa vrátiť nedá: {e}"));
        }
        self.running = t.previous;
        self.waits = t.previous_waits;
        Action::RollBack(match back {
            Ok(()) => why,
            Err(e) => format!("{why} Predošlý preset teraz tiež nesvieti: {e}"),
        })
    }
}

/// Which outputs did not come up, and why.
fn why(plan: &Plan, outputs: &[OutputFact]) -> String {
    let faults: Vec<String> = plan
        .outputs
        .iter()
        .zip(outputs)
        .enumerate()
        .filter_map(|(i, (p, f))| {
            let what = match (&f.error, f.ended, f.acquired) {
                (Some(e), _, _) => e.as_str(),
                (None, true, _) => "jeho vlákno skončilo",
                (None, false, false) => "displej sa nepodarilo získať",
                (None, false, true) => return None,
            };
            Some(format!("Výstup {} ({}): {what}.", i + 1, p.monitor))
        })
        .collect();
    if faults.is_empty() {
        return "Výstupy sa neustálili.".into();
    }
    faults.join(" ")
}

/// Shown on the page after a preset was refused or rolled back.
pub fn not_on(wanted: &str, running: &str, why: &str) -> String {
    if wanted == running {
        return format!("Zmenený preset „{wanted}“ sa nezapol, ostáva jeho predošlá podoba. {why}");
    }
    format!("Preset „{wanted}“ sa nezapol, zapnutý ostáva „{running}“. {why}")
}

/// Shown while a preset that did not come up stays on the outputs ([`Action::Stay`]).
pub fn still_dark(wanted: &str, why: &str) -> String {
    format!("Preset „{wanted}“ zatiaľ nesvieti, skúša sa ďalej. {why}")
}
