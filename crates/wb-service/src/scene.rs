//! Connects the scene again after an Arena crash (#39). The decisions are in `wb_core::scene`;
//! this is the BELOW_NORMAL helper thread around them.
//!
//! While Arena runs, each tick is one small REST read, so the scene is learned at ~2 requests
//! a second. A new Arena process gets exactly one decision. It is on disk before the first
//! clip is connected, so an engine that dies in between does not connect again.
//!
//! Each look also tells the outputs which Arena runs and how it started (#48).

use crate::arena_api::{ArenaRest, Guard, SongPlayer};
use crate::atomic::write_atomic;
use crate::crash_keep::{kept_crashes, log_tail, unix_ms, ARENA_LOG_COPY};
use crate::freeze::Board;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tracing::{error, info, warn};
use wb_core::config::SceneCfg;
use wb_core::freeze::{Start, Word};
use wb_core::scene::{
    decide, reconnect, ArenaId, Crash, Decision, Event, Evidence, LogTail, Memory, Scene, Seen,
    Tracker,
};

/// Between two reads of the scene.
pub const TICK: Duration = Duration::from_millis(500);

/// Between two looks at a new Arena that is still loading.
pub const PENDING_TICK: Duration = Duration::from_secs(2);

/// Between two reads of SongPlayer's guard while Arena runs.
const GUARD_EVERY_MS: u64 = 10_000;

#[derive(Debug, Clone)]
pub struct Files {
    /// `C:\ProgramData\WallBridge\scene.json`
    pub memory: PathBuf,
    /// The crash keep's archive.
    pub archive: PathBuf,
    /// Arena's own log.
    pub arena_log: PathBuf,
}

pub struct Watch<P> {
    files: Files,
    arena: ArenaRest,
    songplayer: SongPlayer,
    /// The running Arena process, and how the last one ended.
    process: P,
    memory: Option<Memory>,
    tracker: Tracker,
    /// The end of the remembered Arena's log, read while no newer Arena could rewrite it.
    log: Option<LogTail>,
    /// When the remembered Arena was last seen running (Unix ms), in this engine's life.
    alive_ms: Option<u64>,
    guard_read_ms: Option<u64>,
    /// What was just connected, to compare with the next settled scene.
    expect: Option<Scene>,
    /// What fails right now. A failure is logged when it starts and when it ends, not on
    /// every tick.
    failing: BTreeSet<&'static str>,
    board: Arc<Board>,
    /// How the remembered Arena started, as far as this engine knows.
    start: Start,
}

impl<P: FnMut() -> Result<Seen, String>> Watch<P> {
    pub fn new(files: Files, cfg: &SceneCfg, process: P, board: Arc<Board>) -> Watch<P> {
        let memory = match read_memory(&files.memory) {
            Ok(m) => m,
            Err(e) => {
                warn!(path = %files.memory.display(), err = %e, "remembered scene unreadable, starting without it");
                None
            }
        };
        match &memory {
            Some(m) => {
                info!(arena = ?m.arena, clips = m.scene.clips.len(), settled = m.scene.settled, "remembered scene read")
            }
            None => info!("no remembered scene"),
        }
        board.watching();
        Watch {
            tracker: Tracker::new(memory.as_ref().map(|m| m.scene.clone()).unwrap_or_default()),
            arena: ArenaRest::new(cfg.arena_port),
            songplayer: SongPlayer::new(cfg.songplayer_port),
            files,
            process,
            memory,
            log: None,
            alive_ms: None,
            guard_read_ms: None,
            expect: None,
            failing: BTreeSet::new(),
            board,
            start: Start::NoCrash,
        }
    }

    /// One look, which begins at `now_ms`; returns how long to wait before the next.
    pub fn tick(&mut self, now_ms: u64) -> Duration {
        let seen = (self.process)();
        let Some(seen) = self.checked("arena process", seen) else {
            return PENDING_TICK;
        };
        self.note_exit(&seen);
        match (seen.running, self.memory.as_ref().map(|m| m.arena)) {
            (None, None) => {
                self.say(now_ms, None, Start::Pending);
                PENDING_TICK
            }
            (None, Some(_)) => {
                self.say(now_ms, None, Start::Pending);
                self.gone(now_ms);
                TICK
            }
            (Some(id), None) => {
                info!(arena = ?id, "first Arena seen, learning its scene");
                self.adopt(id);
                self.say(now_ms, Some(id), self.start);
                TICK
            }
            (Some(id), Some(known)) if id == known => {
                // Before Arena is asked anything: a hung one answers late.
                self.say(now_ms, Some(id), self.start);
                self.running(id, now_ms);
                TICK
            }
            (Some(id), Some(_)) => {
                self.relaunched(id, now_ms);
                PENDING_TICK
            }
        }
    }

    fn say(&self, looked_ms: u64, arena: Option<ArenaId>, start: Start) {
        self.board.say(Word {
            looked_ms,
            arena,
            start,
        });
    }

    fn running(&mut self, id: ArenaId, now_ms: u64) {
        self.alive_ms = Some(now_ms);
        self.read_log(id);
        if self
            .guard_read_ms
            .is_none_or(|t| now_ms.saturating_sub(t) >= GUARD_EVERY_MS)
        {
            self.guard_read_ms = Some(now_ms);
            if let (Some(g), Some(m)) = (self.guard(), &mut self.memory) {
                if m.guard_seen(g.ends) {
                    self.save();
                }
            }
        }
        let event = self.tracker.step(&mut self.arena);
        self.arena_checked();
        match event {
            None => {}
            Some(Event::Changed {
                layer,
                from,
                to,
                was_settled,
            }) => {
                info!(layer, ?from, ?to, "scene changed");
                // On disk the scene is in doubt from the first change until it settles.
                if was_settled {
                    self.save_scene();
                }
            }
            Some(Event::Settled) => {
                let scene = self.tracker.scene();
                info!(layers = scene.layers, clips = ?scene.clips, "scene settled, remembered");
                if let Some(want) = self.expect.take() {
                    if want.clips == scene.clips {
                        info!("the reconnected scene is what plays");
                    } else {
                        warn!(want = ?want.clips, plays = ?scene.clips, "the scene differs from the reconnected one");
                    }
                }
                self.save_scene();
            }
        }
    }

    /// Keeps the exit code of the remembered Arena, on disk for an engine that restarts before
    /// the decision.
    fn note_exit(&mut self, seen: &Seen) {
        let Some(m) = &mut self.memory else { return };
        let Some(ended) = seen.ended.filter(|e| e.arena == m.arena) else {
            return;
        };
        if m.exit_code.is_none() {
            m.exit_code = Some(ended.exit_code);
            info!(arena = ?ended.arena, exit_code = %format!("{:#x}", ended.exit_code), "arena's exit code");
            self.save();
        }
    }

    /// The remembered Arena ended and no new one runs yet.
    fn gone(&mut self, now_ms: u64) {
        let Some(m) = &mut self.memory else { return };
        let id = m.arena;
        if m.gone_ms.is_none() {
            m.gone_ms = Some(now_ms);
            info!(arena = ?id, "arena ended");
            self.save();
        }
        self.read_log(id);
    }

    /// A new Arena process: decide once whether it gets the scene back.
    fn relaunched(&mut self, now: ArenaId, now_ms: u64) {
        let Some(m) = &mut self.memory else { return };
        if m.relaunch.is_none() {
            m.relaunch = Some(now);
            m.gone_ms = m.gone_ms.or(self.alive_ms);
            info!(old = ?m.arena, new = ?now, clips = m.scene.clips.len(), settled = m.scene.settled, "arena started again, looking for a crash");
            self.save();
        }
        // The Arena before this one quit: its exit code and its log both say so. The code alone
        // is not enough, nobody knows it for a crash that the crash reporter handled. Neither
        // says anything about an Arena in between that ended too.
        let quit = self.log.as_ref().is_some_and(LogTail::quitting)
            && self
                .memory
                .as_ref()
                .is_some_and(|m| m.exit_code == Some(0) && m.relaunch == Some(now));
        let told = if quit { Start::NoCrash } else { Start::Pending };
        self.say(now_ms, Some(now), told);
        let guard = self.guard();
        let evidence = self.evidence(guard.as_ref());
        let Some(evidence) = self.checked("crash archive", evidence) else {
            return;
        };
        let Some(m) = self.memory.clone() else { return };
        let age_ms = now_ms.saturating_sub(now.started_ms);
        let decision = decide(&m, now, age_ms, &evidence, &mut self.arena);
        self.arena_checked();
        if decision == Decision::Wait {
            return;
        }
        let crashes: Vec<&str> = evidence.crashes.iter().map(|c| c.name.as_str()).collect();
        info!(
            ?crashes,
            guard_ends_before = ?m.guard_ends,
            guard_ends_now = ?evidence.guard_ends,
            exit_code = ?m.exit_code.map(|c| format!("{c:#x}")),
            guard_why = ?guard.and_then(|g| g.why),
            age_ms,
            "arena start judged"
        );
        let start = Start::of(decision);
        if decision != Decision::Reconnect {
            self.say(now_ms, Some(now), start);
        }
        // From here on this Arena is the remembered one. Without that on disk an engine
        // restart would decide again, so nothing is connected.
        if !self.adopt(now) {
            return;
        }
        self.start = start;
        match decision {
            Decision::Wait => {}
            Decision::Nothing(why) => info!(%why, "scene not connected"),
            Decision::Reconnect => {
                warn!(clips = ?m.scene.clips, "arena crashed, connecting its scene again");
                let done = reconnect(&m.scene, &mut self.arena);
                for (layer, err) in &done.failed {
                    error!(layer, %err, "clip not connected");
                }
                match done.stopped_at {
                    Some(layer) => {
                        warn!(layer, connected = ?done.connected, "someone connected a clip meanwhile, the rest is left alone")
                    }
                    None => {
                        info!(connected = ?done.connected, failed = done.failed.len(), "scene connected again")
                    }
                }
                self.expect = Some(m.scene);
                self.say(now_ms, Some(now), start);
            }
        }
    }

    /// Makes `id` the remembered Arena, with an empty scene. `false` when it could not be
    /// saved; the next tick tries again.
    fn adopt(&mut self, id: ArenaId) -> bool {
        let kept = kept_crashes(&self.files.archive);
        let Some(kept) = self.checked("crash archive", kept) else {
            return false;
        };
        let known = kept.into_iter().map(|(name, _)| name).collect();
        let m = Memory::new(id, known, self.guard().map(|g| g.ends));
        let saved = write_atomic(&self.files.memory, &m).map_err(|e| e.to_string());
        if self.checked("memory file", saved).is_none() {
            return false;
        }
        self.memory = Some(m);
        self.tracker = Tracker::new(Scene::default());
        self.log = None;
        self.alive_ms = None;
        self.expect = None;
        true
    }

    fn evidence(&self, guard: Option<&Guard>) -> Result<Evidence, String> {
        let known = self.memory.as_ref().map_or(&[][..], |m| &m.known_crashes);
        let crashes = kept_crashes(&self.files.archive)?
            .into_iter()
            .filter(|(name, _)| !known.contains(name))
            .map(|(name, at_ms)| Crash {
                log: log_tail(&self.files.archive.join(&name).join(ARENA_LOG_COPY)).ok(),
                name,
                at_ms,
            })
            .collect();
        Ok(Evidence {
            crashes,
            guard_ends: guard.map(|g| g.ends),
            log: self.log.clone(),
        })
    }

    /// Reads the end of Arena's log when it changed. It is kept only when no other Arena than
    /// `id` ran right after the read: a new one rewrites the file.
    fn read_log(&mut self, id: ArenaId) {
        let Ok(modified) = fs::metadata(&self.files.arena_log).and_then(|m| m.modified()) else {
            return;
        };
        if self
            .log
            .as_ref()
            .is_some_and(|l| l.modified_ms == unix_ms(modified))
        {
            return;
        }
        let tail = log_tail(&self.files.arena_log).map_err(|e| e.to_string());
        if let Some(tail) = self.checked("arena log", tail) {
            if (self.process)().is_ok_and(|p| p.running.is_none_or(|p| p == id)) {
                self.log = Some(tail);
            }
        }
    }

    fn guard(&mut self) -> Option<Guard> {
        let g = self.songplayer.guard();
        self.checked("SongPlayer's guard", g)
    }

    fn save_scene(&mut self) {
        if let Some(m) = &mut self.memory {
            m.scene = self.tracker.scene().clone();
            self.save();
        }
    }

    fn save(&mut self) {
        let Some(m) = &self.memory else { return };
        let saved = write_atomic(&self.files.memory, m).map_err(|e| e.to_string());
        self.checked("memory file", saved);
    }

    fn arena_checked(&mut self) {
        let r = self.arena.last_error.take().map_or(Ok(()), Err);
        self.checked("arena API", r);
    }

    fn checked<T>(&mut self, what: &'static str, r: Result<T, String>) -> Option<T> {
        match r {
            Ok(v) => {
                if self.failing.remove(what) {
                    info!(what, "scene watch: works again");
                }
                Some(v)
            }
            Err(e) => {
                if self.failing.insert(what) {
                    warn!(what, err = %e, "scene watch: fails");
                }
                None
            }
        }
    }
}

fn read_memory(path: &std::path::Path) -> Result<Option<Memory>, String> {
    match fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The helper thread.
pub fn run(
    files: Files,
    cfg: &SceneCfg,
    process: impl FnMut() -> Result<Seen, String>,
    board: Arc<Board>,
) {
    info!(memory = %files.memory.display(), arena_port = cfg.arena_port, songplayer_port = cfg.songplayer_port, "scene reconnect watching");
    let mut watch = Watch::new(files, cfg, process, board);
    loop {
        let wait = watch.tick(unix_ms(SystemTime::now()));
        std::thread::sleep(wait);
    }
}
