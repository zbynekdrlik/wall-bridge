//! Runs the active preset (#40): one worker thread for each output, the change to another
//! preset, and the way back when that one does not come up. `wb_core::switcher` decides, this
//! module starts and stops.

use crate::api::{Shared, SharedArrivals, SharedWindows};
use crate::engine::{self, Halt, Job};
use crate::numbers::Numbers;
use crate::presets::{PresetStore, SaveError, SwitchRequest};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tracing::{error, info, info_span, warn};
use wb_core::config::Config;
use wb_core::plan::{plan, Plan};
use wb_core::preset::{Preset, PresetFile};
use wb_core::switcher::{not_on, still_dark, Action, Answer, OutputFact, Switcher};

/// How soon a stop, an ended worker or a request of the page is noticed.
const TICK: Duration = Duration::from_millis(20);
/// The workers' state is read this often, and only while a new preset is tried: each read
/// takes the status lock, which the vblank threads write under.
const TRIAL_LOOK: Duration = Duration::from_millis(250);
/// A worker leaves its loop within a vblank, or after an acquire (~1.7 s) in progress.
const WORKER_END: Duration = Duration::from_secs(15);

/// Whether the keeper holds the Surround. The keeper keeps it locked during each check and
/// restore, so it never changes in the middle of one.
pub type KeepSurround = Arc<Mutex<bool>>;

pub struct Engine {
    pub cfg: Config,
    pub status: Shared,
    pub windows: SharedWindows,
    pub arrivals: SharedArrivals,
    pub reacquire: Arc<AtomicBool>,
    pub stop: Arc<AtomicBool>,
    pub keep: KeepSurround,
    pub presets: Arc<PresetStore>,
    pub numbers: Arc<Numbers>,
    pub requests: Receiver<SwitchRequest>,
}

/// Reads of the displays before a failure counts as "none there" when a preset is given up.
const TARGET_READS: u32 = 10;

fn targets() -> Vec<String> {
    wb_scanout::list_targets().unwrap_or_else(|e| {
        warn!(err = ?e, "list display targets failed");
        Vec::new()
    })
}

struct Workers {
    halt: Halt,
    threads: Vec<JoinHandle<windows::core::Result<()>>>,
}

impl Workers {
    /// Ends every worker and waits for them. `false` = one hangs in a driver call.
    fn end(self) -> bool {
        self.halt.workers.store(true, Ordering::SeqCst);
        let until = Instant::now() + WORKER_END;
        for t in self.threads {
            while !t.is_finished() {
                if Instant::now() >= until {
                    error!(thread = ?t.thread().name(), "output worker does not end");
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            match t.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => error!(err = ?e, "output worker failed"),
                Err(_) => error!("output worker panicked"),
            }
        }
        true
    }
}

impl Engine {
    /// Runs `boot` and then what the page asks for, until a graceful stop (`Ok`). An error means
    /// that the process has to start again: a worker is gone or hangs.
    pub fn run(self, boot: Plan) -> Result<(), String> {
        let started = Instant::now();
        let mut sw = Switcher::new(boot);
        let mut workers = self.start(sw.running(), started)?;
        let mut waiting: Option<SwitchRequest> = None;
        // The preset of `Action::Stay` and its entry on disk then: its asker has been answered,
        // it may still come up.
        let mut late: Option<(Preset, Option<Preset>)> = None;
        let mut looked = Instant::now();
        loop {
            // Before `stop` is read: a worker that ended because of it is not a fault.
            let ended: Vec<bool> = workers.threads.iter().map(|t| t.is_finished()).collect();
            if self.stop.load(Ordering::SeqCst) {
                return self.end(workers);
            }
            let now_ms = started.elapsed().as_millis() as u64;
            let action = if sw.watched() {
                if looked.elapsed() >= TRIAL_LOOK || ended.contains(&true) {
                    looked = Instant::now();
                    sw.tick(now_ms, &self.facts(&ended), || self.targets_at_rest())
                } else {
                    Action::None
                }
            } else {
                let fact = |ended| OutputFact {
                    ended,
                    ..Default::default()
                };
                sw.tick(
                    now_ms,
                    &ended.into_iter().map(fact).collect::<Vec<_>>(),
                    targets,
                )
            };
            match action {
                Action::None => {}
                Action::Confirm => {
                    self.status.write().expect("status lock").preset.switching = false;
                    info!(preset = %sw.running().name, "preset is up");
                    let late = late.take();
                    if let Some(r) = waiting.take() {
                        self.save(r);
                    } else if let Some((p, before)) = late {
                        self.tell(None);
                        // The page shows a failure as the preset's error.
                        let _ = self.confirmed(&p, self.presets.confirm_late(&p, before.as_ref()));
                    }
                }
                Action::Stay(why) => {
                    let running = sw.running().clone();
                    error!(preset = %running.name, %why, "preset did not come up and the previous one cannot, waiting for its displays");
                    self.tell(Some(still_dark(&running.name, &why)));
                    if let Some(r) = waiting.take() {
                        // Read before others may save again.
                        let mut saved = self.presets.get().presets.into_iter();
                        let before = saved.find(|p| p.name == r.preset.name);
                        late = Some((r.preset, before));
                        let _ = r.reply.send(Err(why));
                    }
                    self.presets.hold(false);
                    let Some(w) = self.replace(workers, &running, false, started)? else {
                        return Ok(());
                    };
                    workers = w;
                }
                Action::RollBack(why) => {
                    let running = sw.running().clone();
                    let wanted = waiting.as_ref().map_or("", |r| r.preset.name.as_str());
                    let text = not_on(wanted, &running.name, &why);
                    error!(wanted, running = %running.name, %why, "preset did not come up, going back");
                    self.tell(Some(text));
                    self.presets.hold(false);
                    if let Some(r) = waiting.take() {
                        let _ = r.reply.send(Err(why));
                    }
                    let Some(w) = self.replace(workers, &running, false, started)? else {
                        return Ok(());
                    };
                    workers = w;
                    sw.started(started.elapsed().as_millis() as u64);
                }
                Action::Quit => {
                    workers.end();
                    return Err("an output worker ended".into());
                }
            }

            let Ok(request) = self.requests.recv_timeout(TICK) else {
                continue;
            };
            let name = request.preset.name.clone();
            let targets = targets();
            let before = sw.running().name.clone();
            match sw.request(plan(&request.preset, &self.cfg), &targets) {
                Answer::Refuse(why) => {
                    warn!(preset = %name, %why, ?targets, "preset refused, the outputs stay");
                    self.tell(Some(not_on(&name, &before, &why)));
                    let _ = request.reply.send(Err(why));
                }
                Answer::Busy(why) => {
                    info!(preset = %name, %why, "preset refused, another switch runs");
                    let _ = request.reply.send(Err(why));
                }
                Answer::AlreadyOn => {
                    self.tell(None);
                    self.status.write().expect("status lock").preset.running = name;
                    self.save(request);
                }
                Answer::Switch => {
                    info!(from = %before, to = %name, "switching presets");
                    self.tell(None);
                    self.presets.hold(true);
                    waiting = Some(request);
                    let next = sw.running().clone();
                    let Some(w) = self.replace(workers, &next, true, started)? else {
                        return Ok(());
                    };
                    workers = w;
                    sw.started(started.elapsed().as_millis() as u64);
                }
            }
        }
    }

    fn end(&self, workers: Workers) -> Result<(), String> {
        if workers.end() {
            Ok(())
        } else {
            Err("an output worker hangs".into())
        }
    }

    fn tell(&self, error: Option<String>) {
        self.status.write().expect("status lock").preset.error = error;
    }

    fn save(&self, r: SwitchRequest) {
        let _ = r
            .reply
            .send(self.confirmed(&r.preset, self.presets.confirm(&r.preset)));
    }

    /// The preset runs: only now is it the active one on disk, so a crash while it was tried
    /// starts the previous one.
    fn confirmed(
        &self,
        preset: &Preset,
        saved: Result<PresetFile, SaveError>,
    ) -> Result<(), String> {
        saved.map(|_| ()).map_err(|e| {
            error!(preset = %preset.name, err = ?e, "running preset not saved as the active one");
            let why = match e {
                SaveError::Stale => "Medzitým ho niekto zmenil, zapni ho znova.".to_string(),
                e => format!("({e:?})"),
            };
            let text = format!(
                "Preset „{}“ beží, ale neuložil sa ako zapnutý: po reštarte pobeží predošlý. {why}",
                preset.name
            );
            self.tell(Some(text.clone()));
            text
        })
    }

    /// The displays there now, read when the keeper is not in the middle of a restore, and it
    /// starts none after it: until [`Engine::replace`] it keeps nothing.
    fn targets_at_rest(&self) -> Vec<String> {
        while !self.set_keep(false) && !self.stop.load(Ordering::SeqCst) {
            std::thread::sleep(TICK);
        }
        // One failed read would look like displays that are gone.
        for _ in 0..TARGET_READS {
            match wb_scanout::list_targets() {
                Ok(t) => return t,
                Err(e) => warn!(err = ?e, "list display targets failed, reading again"),
            }
            std::thread::sleep(TICK);
        }
        targets()
    }

    fn facts(&self, ended: &[bool]) -> Vec<OutputFact> {
        let st = self.status.read().expect("status lock");
        st.outputs
            .iter()
            .zip(ended)
            .map(|(o, &ended)| OutputFact {
                acquired: o.display.target_acquired,
                ended,
                error: o.error.clone(),
            })
            .collect()
    }

    /// Hands the Surround over to the keeper (or takes it), ends the old workers and starts
    /// those of `next`. `None` = a graceful stop came meanwhile and the workers have ended.
    fn replace(
        &self,
        old: Workers,
        next: &Plan,
        switching: bool,
        started: Instant,
    ) -> Result<Option<Workers>, String> {
        // The old outputs still show their picture while the keeper finishes a restore.
        while !self.set_keep(next.surround) {
            if self.stop.load(Ordering::SeqCst) {
                return self.end(old).map(|()| None);
            }
            std::thread::sleep(TICK);
        }
        self.end(old)?;
        if self.stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        // Meant for the workers that are gone.
        self.reacquire.store(false, Ordering::SeqCst);
        self.status
            .write()
            .expect("status lock")
            .begin(next, switching);
        self.start(next, started).map(Some)
    }

    fn set_keep(&self, on: bool) -> bool {
        match self.keep.try_lock() {
            Ok(mut k) => {
                *k = on;
                true
            }
            Err(TryLockError::WouldBlock) => false,
            // The keeper panicked: there is none to wait for.
            Err(TryLockError::Poisoned(_)) => true,
        }
    }

    fn start(&self, plan: &Plan, started: Instant) -> Result<Workers, String> {
        info!(?plan, "starting the outputs of the preset");
        let mut workers = Workers {
            halt: Halt {
                engine: self.stop.clone(),
                workers: Arc::new(AtomicBool::new(false)),
            },
            threads: vec![],
        };
        let many = plan.outputs.len() > 1;
        for (index, output) in plan.outputs.iter().enumerate() {
            let job = Job {
                cfg: self.cfg.clone(),
                index,
                output: output.clone(),
                lead: index == plan.lead(),
                status: self.status.clone(),
                windows: self.windows.clone(),
                arrivals: self.arrivals.clone(),
                reacquire: self.reacquire.clone(),
                numbers: self.numbers.clone(),
                halt: workers.halt.clone(),
                started,
            };
            let n = index + 1;
            let made = std::thread::Builder::new()
                .name(format!("output-{n}"))
                .spawn(move || {
                    // Log lines name their output only when there are several.
                    let _span = many.then(|| info_span!("output", n).entered());
                    engine::run(job)
                });
            match made {
                Ok(t) => workers.threads.push(t),
                Err(e) => {
                    workers.end();
                    return Err(format!("output thread {n}: {e}"));
                }
            }
        }
        Ok(workers)
    }
}
