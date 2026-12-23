//! The scene reconnect against fake Arena and SongPlayer HTTP servers and real files (#39).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};
use wb_core::config::SceneCfg;
use wb_core::freeze::{Start, Word};
use wb_core::scene::{ArenaApi, ArenaId, Ended, LayerRead, Memory, Seen};
use wb_service::arena_api::{ArenaRest, Guard, SongPlayer};
use wb_service::freeze::Board;
use wb_service::scene::{Files, Watch};

const T0: u64 = 1_790_000_000_000;
const HOUR: u64 = 3_600_000;
const CRASH: u64 = T0 + HOUR;
const OLD: ArenaId = ArenaId {
    pid: 16568,
    started_ms: T0,
};
const NEW: ArenaId = ArenaId {
    pid: 4242,
    started_ms: CRASH + 11_000,
};
const SHOW_LOG: &str = "[2026-12-19T05:14:11.100+01:00]   INFO: NDI source found\n";
const QUIT_LOG: &str = "[2026-12-22T11:53:25.500+01:00]   INFO: Clean up UI\n\
                        [2026-12-22T11:53:26.288+01:00]   INFO: Clean up Compositon\n";

/// What the fake Arena and SongPlayer hold.
#[derive(Default)]
struct World {
    layers: u32,
    active: BTreeMap<u32, i64>,
    /// Every clip of the composition, with its layer.
    clips: BTreeMap<i64, u32>,
    guard_ends: u64,
    /// Fixed answers by path, before anything else.
    canned: BTreeMap<String, (u16, String)>,
    /// `METHOD path`, and the content length of each POST.
    requests: Vec<String>,
}

impl World {
    fn answer(&mut self, method: &str, path: &str) -> (u16, String) {
        if let Some(c) = self.canned.get(path) {
            return c.clone();
        }
        let clip = |id: i64, connected: &str| {
            (
                200,
                format!(
                    r#"{{"id":{id},"name":{{"value":"x"}},"connected":{{"id":7,"valuetype":"ParamState","value":"{connected}","index":3}}}}"#
                ),
            )
        };
        let none = (404, String::new());
        if path == "/api/v1/wall" {
            return (
                200,
                format!(
                    r#"{{"guard":{{"ends":{},"last":{{"why":"crash_window"}}}}}}"#,
                    self.guard_ends
                ),
            );
        }
        let Some(rest) = path.strip_prefix("/api/v1/composition/") else {
            return (500, String::new());
        };
        let parts: Vec<&str> = rest.split('/').collect();
        match (method, parts[..].as_ref()) {
            ("GET", ["layers", l, "clips", "active"]) => match self.active.get(&l.parse().unwrap())
            {
                Some(&id) => clip(id, "Connected"),
                None => none,
            },
            ("GET", ["layers", l, "clips", "1"]) => {
                if l.parse::<u32>().unwrap() <= self.layers {
                    clip(1, "Empty")
                } else {
                    none
                }
            }
            ("GET", ["clips", "by-id", id]) => {
                let id = id.parse().unwrap();
                if self.clips.contains_key(&id) {
                    clip(id, "Disconnected")
                } else {
                    none
                }
            }
            ("POST", ["clips", "by-id", id, "connect"]) => {
                let id = id.parse().unwrap();
                match self.clips.get(&id) {
                    Some(&layer) => {
                        self.active.insert(layer, id);
                        (204, String::new())
                    }
                    None => none,
                }
            }
            _ => (500, String::new()),
        }
    }
}

fn serve(world: Arc<Mutex<World>>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let (s, w) = (s.unwrap(), world.clone());
            std::thread::spawn(move || talk(s, &w));
        }
    });
    port
}

/// Requests on one connection until the client closes it.
fn talk(mut s: TcpStream, world: &Mutex<World>) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut length = None;
        loop {
            let mut h = String::new();
            r.read_line(&mut h).unwrap();
            if h.trim().is_empty() {
                break;
            }
            if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                length = Some(v.trim().parse::<usize>().unwrap());
            }
        }
        r.read_exact(&mut vec![0; length.unwrap_or(0)]).unwrap();
        let mut p = line.split_whitespace();
        let (method, path) = (p.next().unwrap(), p.next().unwrap());
        let (status, body) = {
            let mut w = world.lock().unwrap();
            w.requests.push(match method {
                "POST" => format!("POST {path} {length:?}"),
                _ => format!("{method} {path}"),
            });
            w.answer(method, path)
        };
        let length = match status {
            204 => String::new(),
            _ => format!("Content-Length: {}\r\n", body.len()),
        };
        write!(s, "HTTP/1.1 {status} X\r\n{length}\r\n{body}").unwrap();
    }
}

/// The PC: Arena, SongPlayer, the crash archive, and the engine's watch on top.
struct Pc {
    root: PathBuf,
    world: Arc<Mutex<World>>,
    port: u16,
    process: Rc<Cell<Option<ArenaId>>>,
    /// How the last Arena ended.
    ended: Rc<Cell<Option<Ended>>>,
    /// Where the watch tells the outputs what it saw.
    board: Arc<Board>,
    now: u64,
}

type BoxedProcess = Box<dyn FnMut() -> Result<Seen, String>>;

impl Pc {
    fn new(tag: &str) -> Pc {
        let root = std::env::temp_dir().join(format!("wb-scene-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let world = Arc::new(Mutex::new(World {
            layers: 4,
            active: [(1, 11), (3, 33)].into(),
            clips: [(11, 1), (12, 1), (22, 2), (33, 3)].into(),
            guard_ends: 2,
            ..Default::default()
        }));
        let pc = Pc {
            port: serve(world.clone()),
            root,
            world,
            process: Rc::new(Cell::new(Some(OLD))),
            ended: Rc::default(),
            board: Arc::default(),
            now: T0 + 60_000,
        };
        pc.write_log(SHOW_LOG, T0 + 60_000);
        pc
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn files(&self) -> Files {
        Files {
            memory: self.root.join("scene.json"),
            archive: self.root.join("crashes"),
            arena_log: self.root.join("arena.txt"),
        }
    }

    fn engine(&self) -> Watch<BoxedProcess> {
        let (process, ended) = (self.process.clone(), self.ended.clone());
        let cfg = SceneCfg {
            arena_port: self.port,
            songplayer_port: self.port,
            ..Default::default()
        };
        Watch::new(
            self.files(),
            &cfg,
            Box::new(move || {
                Ok(Seen {
                    running: process.get(),
                    ended: ended.get(),
                })
            }),
            self.board.clone(),
        )
    }

    fn tick(&mut self, e: &mut Watch<BoxedProcess>, n: usize) {
        for _ in 0..n {
            self.now += e.tick(self.now).as_millis() as u64;
        }
    }

    /// An engine that has learned the scene.
    fn learned(&mut self) -> Watch<BoxedProcess> {
        let mut e = self.engine();
        self.tick(&mut e, 20);
        let m = self.memory();
        assert!(m.scene.settled, "{m:?}");
        assert_eq!(m.scene.clips, [(1, 11), (3, 33)].into());
        e
    }

    /// One look and what the outputs hear of it: the Arena and its start.
    fn heard(&mut self, e: &mut Watch<BoxedProcess>) -> (Option<ArenaId>, Start) {
        let began = self.now;
        self.tick(e, 1);
        let w: Word = self.board.word().unwrap();
        assert_eq!(w.looked_ms, began);
        (w.arena, w.start)
    }

    fn memory(&self) -> Memory {
        serde_json::from_slice(&fs::read(self.files().memory).unwrap()).unwrap()
    }

    fn write_log(&self, text: &str, at_ms: u64) {
        write(&self.files().arena_log, text, at_ms);
    }

    /// The crash keep's copy.
    fn keep_crash(&self, guid: &str, log: &str) {
        let dir = self.files().archive.join("Arena-7.28.1.26535").join(guid);
        write(&dir.join("crash.dmp"), "dump", CRASH);
        write(&dir.join("kept-arena-log.txt"), log, CRASH - 1_000);
    }

    /// Arena ends; nothing plays any more.
    fn arena_ends(&mut self) {
        self.process.set(None);
        self.now = CRASH + 5_000;
        self.world().active.clear();
        self.world().requests.clear();
    }

    /// A new Arena, old enough for the decision, that has rewritten its log.
    fn arena_starts(&mut self, id: ArenaId) {
        self.process.set(Some(id));
        self.now = id.started_ms + 12_000;
        self.write_log("[2026-12-19T11:16:37.000+01:00]   INFO: Start\n", self.now);
    }

    fn connects(&self) -> Vec<String> {
        let w = self.world();
        let posts = w.requests.iter().filter(|r| r.starts_with("POST"));
        posts.cloned().collect()
    }

    /// The remembered Arena is the new one, so the decision is made; and it connected nothing.
    fn assert_left_alone(&self) {
        assert_eq!(self.memory().arena, NEW);
        assert_eq!(self.connects(), [] as [String; 0]);
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write(p: &Path, text: &str, at_ms: u64) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
    let f = fs::File::options().write(true).open(p).unwrap();
    f.set_modified(UNIX_EPOCH + Duration::from_millis(at_ms))
        .unwrap();
}

fn both_clips() -> [String; 2] {
    [11, 33].map(|c| format!("POST /api/v1/composition/clips/by-id/{c}/connect Some(0)"))
}

#[test]
fn a_crash_relaunch_gets_its_scene_back_exactly_once() {
    let mut pc = Pc::new("crash");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.tick(&mut e, 2);
    // The API answers before the composition is loaded.
    let clips = std::mem::take(&mut pc.world().clips);
    pc.arena_starts(NEW);
    pc.tick(&mut e, 3);
    assert_eq!(pc.memory().arena, OLD);
    pc.world().clips = clips;
    pc.tick(&mut e, 1);
    assert_eq!(pc.connects(), both_clips());
    assert_eq!(pc.world().active, [(1, 11), (3, 33)].into());

    // The engine goes on learning, restarts, and never connects again.
    pc.tick(&mut e, 20);
    drop(e);
    let mut e = pc.engine();
    pc.tick(&mut e, 20);
    assert_eq!(pc.connects(), both_clips());
    assert_eq!(pc.memory().scene.clips, [(1, 11), (3, 33)].into());
    assert_eq!(pc.memory().known_crashes, ["Arena-7.28.1.26535/G1"]);

    // The next ordinary quit of the same Arena is not taken for the old crash.
    pc.arena_ends();
    pc.now = NEW.started_ms + HOUR;
    pc.tick(&mut e, 2);
    pc.arena_starts(ArenaId {
        pid: 9,
        started_ms: NEW.started_ms + HOUR + 10_000,
    });
    pc.tick(&mut e, 5);
    assert_eq!(pc.memory().arena.pid, 9);
    assert_eq!(pc.connects(), [] as [String; 0]);
}

#[test]
fn the_whole_composition_is_never_read() {
    let mut pc = Pc::new("small");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    let mut seen: BTreeSet<String> = pc.world().requests.drain(..).collect();
    pc.arena_ends();
    pc.tick(&mut e, 1);
    pc.arena_starts(NEW);
    pc.tick(&mut e, 10);
    seen.extend(pc.world().requests.drain(..));
    for r in &seen {
        assert!(
            r.contains("/clips/") || r == "GET /api/v1/wall",
            "not a small read: {r}"
        );
    }
}

#[test]
fn an_engine_restart_between_the_crash_and_the_relaunch_loses_nothing() {
    let mut pc = Pc::new("restart");
    let e = pc.learned();
    drop(e);
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.arena_starts(NEW);
    let mut e = pc.engine();
    pc.tick(&mut e, 1);
    assert_eq!(pc.connects(), both_clips());
}

#[test]
fn an_engine_restart_alone_connects_nothing() {
    let mut pc = Pc::new("engine");
    let e = pc.learned();
    drop(e);
    // Even with a crash copy around and the wall cleared by a person.
    pc.keep_crash("G1", SHOW_LOG);
    pc.world().active.clear();
    let mut e = pc.engine();
    pc.tick(&mut e, 20);
    assert_eq!(pc.connects(), [] as [String; 0]);
    assert_eq!(pc.memory().arena, OLD);
    assert!(pc.memory().scene.clips.is_empty());
}

#[test]
fn a_normal_start_is_left_alone() {
    let mut pc = Pc::new("normal");
    let mut e = pc.learned();
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.tick(&mut e, 5);
    pc.assert_left_alone();
}

#[test]
fn a_crash_after_save_and_quit_is_left_alone() {
    let mut pc = Pc::new("teardown");
    let mut e = pc.learned();
    pc.keep_crash("G1", QUIT_LOG);
    pc.world().guard_ends = 3;
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.tick(&mut e, 5);
    pc.assert_left_alone();
}

/// A fail-fast in the graphics driver leaves no crash folder, only the exit code.
#[test]
fn a_crash_without_a_crash_folder_is_known_by_its_exit_code() {
    for (exit_code, restart, connected) in [
        (0xC000_0409, false, 2),
        (0xC000_0409, true, 2),
        (0, false, 0),
    ] {
        let mut pc = Pc::new(&format!("exit{exit_code}{restart}"));
        let mut e = pc.learned();
        pc.ended.set(Some(Ended {
            arena: OLD,
            exit_code,
        }));
        pc.arena_ends();
        pc.tick(&mut e, 1);
        if restart {
            // The new engine has not seen the old Arena end.
            pc.ended.set(None);
            e = pc.engine();
            pc.tick(&mut e, 1);
        }
        assert_eq!(pc.memory().exit_code, Some(exit_code));
        pc.arena_starts(NEW);
        pc.tick(&mut e, 1);
        assert_eq!(pc.connects().len(), connected, "{exit_code:#x} {restart}");
        assert_eq!(pc.memory().arena, NEW);
        assert_eq!(pc.memory().exit_code, None);
    }
}

#[test]
fn a_hang_ended_by_songplayer_uses_the_log_the_engine_read_before() {
    for (text, connected) in [(SHOW_LOG, 2), (QUIT_LOG, 0)] {
        let mut pc = Pc::new(&format!("hang{connected}"));
        let mut e = pc.learned();
        // The last lines come right before the end; the engine reads them while no Arena runs.
        pc.write_log(text, CRASH);
        pc.world().guard_ends = 3;
        pc.arena_ends();
        pc.tick(&mut e, 2);
        pc.arena_starts(NEW);
        pc.tick(&mut e, 5);
        assert_eq!(pc.memory().arena, NEW);
        assert_eq!(pc.connects().len(), connected, "{text}");
    }
}

#[test]
fn a_person_who_was_faster_is_left_alone() {
    let mut pc = Pc::new("person");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.world().active.insert(2, 22);
    pc.tick(&mut e, 5);
    pc.assert_left_alone();
}

#[test]
fn a_scene_changed_right_before_the_crash_is_left_alone() {
    let mut pc = Pc::new("changed");
    let mut e = pc.learned();
    pc.world().active.insert(1, 12);
    pc.tick(&mut e, 5);
    assert!(!pc.memory().scene.settled);
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.tick(&mut e, 5);
    pc.assert_left_alone();
}

#[test]
fn nothing_is_connected_while_the_decision_cannot_be_saved() {
    let mut pc = Pc::new("unsaved");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    // The part file cannot be created where a folder is.
    let part = pc.root.join("scene.json.part");
    fs::create_dir(&part).unwrap();
    pc.tick(&mut e, 3);
    assert_eq!(pc.connects(), [] as [String; 0]);
    fs::remove_dir(&part).unwrap();
    pc.tick(&mut e, 1);
    assert_eq!(pc.connects(), both_clips());
}

#[test]
fn a_damaged_memory_file_starts_from_nothing() {
    let mut pc = Pc::new("damaged");
    fs::write(pc.files().memory, "{ half").unwrap();
    let e = pc.learned();
    drop(e);
    assert_eq!(pc.connects(), [] as [String; 0]);
}

#[test]
fn arenas_answers_are_read_as_layers() {
    let pc = Pc::new("answers");
    let mut a = ArenaRest::new(pc.port);
    assert_eq!(a.active(1), LayerRead::Connected(11));
    assert_eq!(a.active(2), LayerRead::Empty);
    assert_eq!(a.layer_exists(4), Some(true));
    assert_eq!(a.layer_exists(5), Some(false));
    assert_eq!(a.clip_exists(22), Some(true));
    assert_eq!(a.clip_exists(23), Some(false));
    assert_eq!(a.last_error, None);
    assert!(a.connect(23).unwrap_err().contains("404"));

    let active = "/api/v1/composition/layers/1/clips/active".to_string();
    let clip = |v: &str| format!(r#"{{"id":11,"connected":{{"value":"{v}"}}}}"#);
    for (status, body, want) in [
        (
            200,
            clip("Connected & previewing"),
            LayerRead::Connected(11),
        ),
        (200, clip("Previewing"), LayerRead::Empty),
        (200, clip("Disconnected"), LayerRead::Empty),
        (200, "null".to_string(), LayerRead::Empty),
        (200, "<html>".to_string(), LayerRead::Failed),
        (200, String::new(), LayerRead::Failed),
        (400, String::new(), LayerRead::Failed),
        (500, String::new(), LayerRead::Failed),
    ] {
        pc.world()
            .canned
            .insert(active.clone(), (status, body.clone()));
        a.last_error = None;
        assert_eq!(a.active(1), want, "{status} {body}");
        assert_eq!(a.last_error.is_some(), want == LayerRead::Failed);
    }
}

#[test]
fn an_arena_that_is_not_there_is_a_failure_not_an_empty_layer() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut a = ArenaRest::new(port);
    assert_eq!(a.active(1), LayerRead::Failed);
    assert_eq!(a.layer_exists(1), None);
    assert_eq!(a.clip_exists(1), None);
    assert!(a.connect(1).is_err());
    assert!(SongPlayer::new(port).guard().is_err());
}

#[test]
fn songplayers_guard_is_read_with_and_without_a_last_end() {
    let pc = Pc::new("guard");
    let s = SongPlayer::new(pc.port);
    assert_eq!(
        s.guard(),
        Ok(Guard {
            ends: 2,
            why: Some("crash_window".into())
        })
    );
    let body = r#"{"guard":{"ends":0,"last":null}}"#.to_string();
    pc.world().canned.insert("/api/v1/wall".into(), (200, body));
    assert_eq!(s.guard(), Ok(Guard { ends: 0, why: None }));
}

/// What the outputs hear while their picture is frozen (#48).
#[test]
fn a_crash_is_told_once_its_scene_is_connected_again() {
    let mut pc = Pc::new("word-crash");
    assert!(!pc.board.watched());
    let mut e = pc.engine();
    assert!(pc.board.watched());
    assert_eq!(pc.heard(&mut e), (Some(OLD), Start::NoCrash));
    drop(e);
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    assert_eq!(pc.heard(&mut e), (None, Start::Pending));
    pc.arena_starts(NEW);
    // Too early to judge, then the composition is not loaded.
    pc.now = NEW.started_ms + 2_000;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::Pending));
    pc.now = NEW.started_ms + 12_000;
    let clips = std::mem::take(&mut pc.world().clips);
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::Pending));
    pc.world().clips = clips;
    // Not while a decision to connect cannot be saved, because nothing is connected then.
    let part = pc.root.join("scene.json.part");
    fs::create_dir(&part).unwrap();
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::Pending));
    fs::remove_dir(&part).unwrap();
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::AfterCrash));
    assert_eq!(pc.connects(), both_clips());
    // A sender that comes back only now hears it too, with the time of a new look.
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::AfterCrash));
}

#[test]
fn a_crash_whose_scene_is_left_alone_is_told_too() {
    let mut pc = Pc::new("word-person");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.world().active.insert(2, 22);
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::AfterCrash));
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::AfterCrash));
    pc.assert_left_alone();
}

#[test]
fn a_start_that_is_no_crash_is_told_as_soon_as_it_is_known() {
    // Arena quit by itself: known from its exit code and its log, long before the judge's 10 s.
    let mut pc = Pc::new("word-quit");
    let mut e = pc.learned();
    pc.write_log(QUIT_LOG, pc.now);
    let exit_code = 0;
    pc.ended.set(Some(Ended {
        arena: OLD,
        exit_code,
    }));
    pc.arena_ends();
    assert_eq!(pc.heard(&mut e), (None, Start::Pending));
    pc.arena_starts(NEW);
    pc.now = NEW.started_ms + 500;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::NoCrash));
    assert_eq!(pc.memory().arena, OLD);
    // The guard's count says otherwise, but the outputs show the live picture already.
    pc.world().guard_ends = 3;
    pc.now = NEW.started_ms + 12_000;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::NoCrash));
    assert_eq!(pc.memory().arena, NEW);
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::NoCrash));

    // Ended by somebody, without a sign of a crash: known from the judge.
    let mut pc = Pc::new("word-ended");
    let mut e = pc.learned();
    pc.arena_ends();
    pc.tick(&mut e, 2);
    pc.arena_starts(NEW);
    pc.now = NEW.started_ms + 5_000;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::Pending));
    pc.now = NEW.started_ms + 12_000;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::NoCrash));
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::NoCrash));
}

/// The crash reporter may end a crashed Arena with 0.
#[test]
fn an_exit_code_of_0_alone_is_no_quit() {
    let mut pc = Pc::new("word-zero");
    let mut e = pc.learned();
    pc.keep_crash("G1", SHOW_LOG);
    let exit_code = 0;
    pc.ended.set(Some(Ended {
        arena: OLD,
        exit_code,
    }));
    pc.arena_ends();
    pc.tick(&mut e, 1);
    pc.arena_starts(NEW);
    pc.now = NEW.started_ms + 500;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::Pending));
    pc.now = NEW.started_ms + 12_000;
    assert_eq!(pc.heard(&mut e), (Some(NEW), Start::AfterCrash));
}

/// The remembered Arena quit normally, but the one after it did not live to its decision.
#[test]
fn an_exit_code_says_nothing_about_the_arena_after_it() {
    let mut pc = Pc::new("word-twice");
    let mut e = pc.learned();
    let exit_code = 0;
    pc.ended.set(Some(Ended {
        arena: OLD,
        exit_code,
    }));
    pc.arena_ends();
    pc.tick(&mut e, 1);
    pc.arena_starts(NEW);
    pc.now = NEW.started_ms + 500;
    pc.tick(&mut e, 1);
    let third = ArenaId {
        pid: 9,
        started_ms: NEW.started_ms + 20_000,
    };
    pc.arena_starts(third);
    pc.now = third.started_ms + 500;
    assert_eq!(pc.heard(&mut e), (Some(third), Start::Pending));
    pc.now = third.started_ms + 12_000;
    assert_eq!(pc.heard(&mut e), (Some(third), Start::AfterCrash));
}
