use std::collections::{BTreeMap, BTreeSet};
use wb_core::config::Config;
use wb_core::scene::*;

const START: u64 = 1_790_000_000_000;
const CRASH: u64 = START + 3_600_000;
const OLD: ArenaId = ArenaId {
    pid: 16568,
    started_ms: START,
};
const NEW: ArenaId = ArenaId {
    pid: 4242,
    started_ms: CRASH + 11_000,
};
const OK_AGE: u64 = 20_000;

/// Arena as the REST API shows it.
#[derive(Default)]
struct Fake {
    layers: u32,
    active: BTreeMap<u32, i64>,
    clips: BTreeSet<i64>,
    broken: BTreeSet<u32>,
    /// Connecting this clip fails.
    refuses: Option<i64>,
    /// When this clip is connected, a person connects clip 999 on that layer.
    person: Option<(i64, u32)>,
    /// `layer_exists` gives no answer.
    count_broken: bool,
    connects: Vec<i64>,
    requests: usize,
}

impl ArenaApi for Fake {
    fn active(&mut self, layer: u32) -> LayerRead {
        self.requests += 1;
        if self.broken.contains(&layer) {
            return LayerRead::Failed;
        }
        match self.active.get(&layer) {
            Some(&c) => LayerRead::Connected(c),
            None => LayerRead::Empty,
        }
    }
    fn layer_exists(&mut self, layer: u32) -> Option<bool> {
        self.requests += 1;
        (!self.count_broken).then_some(layer <= self.layers)
    }
    fn clip_exists(&mut self, clip: i64) -> Option<bool> {
        self.requests += 1;
        Some(self.clips.contains(&clip))
    }
    fn connect(&mut self, clip: i64) -> Result<(), String> {
        self.connects.push(clip);
        if self.refuses == Some(clip) {
            return Err("500".into());
        }
        if let Some((on, layer)) = self.person {
            if on == clip {
                self.active.insert(layer, 999);
            }
        }
        Ok(())
    }
}

/// The composition after a relaunch: loaded, nothing plays.
fn relaunched() -> Fake {
    Fake {
        layers: 5,
        clips: [11, 33, 55].into(),
        ..Default::default()
    }
}

fn playing() -> Fake {
    Fake {
        active: [(1, 11), (3, 33), (5, 55)].into(),
        ..relaunched()
    }
}

fn scene() -> Scene {
    Scene {
        layers: 5,
        clips: [(1, 11), (3, 33), (5, 55)].into(),
        settled: true,
    }
}

fn memory() -> Memory {
    Memory {
        scene: scene(),
        gone_ms: Some(CRASH + 5_000),
        relaunch: Some(NEW),
        ..Memory::new(OLD, vec!["Arena/OLDER".into()], Some(2))
    }
}

fn log(text: &str) -> Option<LogTail> {
    Some(LogTail {
        text: text.into(),
        modified_ms: CRASH,
    })
}

const SHOW_LOG: &str = "[2026-12-19T05:14:11.100+01:00]   INFO: NDI source found";
const QUIT_LOG: &str = "[2026-12-22T12:31:44.453+01:00]   INFO: Clean up renderer
[2026-12-22T12:31:44.470+01:00]   INFO: Clean up UI
[2026-12-22T12:31:45.125+01:00]   INFO: Clean up Compositon";
/// Every save of the composition writes these too (SNV, 22.12.2026 13:54).
const SAVE_LOG: &str = "[2026-12-22T13:54:28.561+01:00]   INFO: Composition writing is done
[2026-12-22T13:54:28.823+01:00]   INFO: Save Extensions Manager settings
[2026-12-22T13:54:28.824+01:00]   INFO: Save Mixers Manager settings
[2026-12-22T13:54:28.842+01:00]   INFO: Save MIDI preferences";
const START_LOG: &str =
    "[2026-12-22T12:33:51.300+01:00]   INFO: Application successfully initialized";

fn crash(text: &str) -> Evidence {
    Evidence {
        crashes: vec![Crash {
            name: "Arena/G1".into(),
            at_ms: CRASH,
            log: log(text),
        }],
        guard_ends: Some(3),
        log: None,
    }
}

fn run(t: &mut Tracker, api: &mut Fake, steps: usize) -> Vec<Event> {
    (0..steps).filter_map(|_| t.step(api)).collect()
}

/// Steps until the scene is settled.
fn learn(api: &mut Fake) -> Tracker {
    let mut t = Tracker::new(Scene::default());
    for _ in 0..100 {
        if t.step(api) == Some(Event::Settled) {
            return t;
        }
    }
    panic!("never settled: {t:?}");
}

#[test]
fn the_scene_is_learned_with_one_request_per_step() {
    let mut api = playing();
    let mut t = Tracker::new(Scene::default());
    // The first pass counts the layers and finds the clips; it changed the scene, so only the
    // second pass (5 layers + 1 look for a sixth) settles it.
    let first = run(&mut t, &mut api, 11);
    assert_eq!(first.len(), 3);
    assert_eq!(
        first[1],
        Event::Changed {
            layer: 3,
            from: None,
            to: Some(33),
            was_settled: false
        }
    );
    assert!(!t.scene().settled);
    assert_eq!(run(&mut t, &mut api, 5), []);
    assert_eq!(run(&mut t, &mut api, 1), [Event::Settled]);
    assert_eq!(*t.scene(), scene());
    assert_eq!(api.requests, 17);
    // Nothing changes: a pass costs six requests and says nothing.
    assert_eq!(run(&mut t, &mut api, 12), []);
    assert_eq!(api.requests, 29);
}

#[test]
fn a_change_unsettles_the_scene_until_a_whole_clean_pass() {
    let mut api = playing();
    let mut t = learn(&mut api);
    api.active.insert(3, 34);
    api.active.remove(&5);
    api.active.insert(2, 22);
    let changes = run(&mut t, &mut api, 6);
    assert_eq!(
        changes,
        [
            Event::Changed {
                layer: 2,
                from: None,
                to: Some(22),
                was_settled: true
            },
            Event::Changed {
                layer: 3,
                from: Some(33),
                to: Some(34),
                was_settled: false
            },
            Event::Changed {
                layer: 5,
                from: Some(55),
                to: None,
                was_settled: false
            },
        ]
    );
    assert!(!t.scene().settled);
    assert_eq!(run(&mut t, &mut api, 5), []);
    assert_eq!(run(&mut t, &mut api, 1), [Event::Settled]);
    assert_eq!(t.scene().clips, [(1, 11), (2, 22), (3, 34)].into());
}

#[test]
fn a_dying_arena_does_not_erase_the_scene() {
    let mut api = playing();
    let mut t = learn(&mut api);
    api.broken = (1..=5).collect();
    api.count_broken = true;
    assert_eq!(run(&mut t, &mut api, 30), []);
    assert_eq!(*t.scene(), scene());
}

#[test]
fn a_pass_with_a_failed_read_settles_nothing() {
    let mut api = playing();
    let mut t = Tracker::new(Scene {
        settled: false,
        ..scene()
    });
    api.broken = [4].into();
    assert_eq!(run(&mut t, &mut api, 6), []);
    api.broken.clear();
    api.count_broken = true;
    assert_eq!(run(&mut t, &mut api, 6), []);
    api.count_broken = false;
    assert_eq!(run(&mut t, &mut api, 6), [Event::Settled]);
}

#[test]
fn an_empty_composition_never_settles_and_a_huge_one_ends() {
    let mut none = Fake::default();
    let mut t = Tracker::new(Scene::default());
    assert_eq!(run(&mut t, &mut none, 10), []);
    assert!(!t.scene().settled);

    let mut huge = Fake {
        layers: u32::MAX,
        ..Default::default()
    };
    let t = {
        let mut t = Tracker::new(Scene::default());
        let events = run(&mut t, &mut huge, 2 * MAX_LAYERS as usize + 1);
        assert_eq!(events, [Event::Settled]);
        t
    };
    assert_eq!(t.scene().layers, MAX_LAYERS);
}

#[test]
fn a_restarted_engine_goes_on_with_the_remembered_scene() {
    let text = serde_json::to_string(&memory()).unwrap();
    let m: Memory = serde_json::from_str(&text).unwrap();
    assert_eq!(m, memory());
    let mut api = playing();
    let mut t = Tracker::new(m.scene);
    assert_eq!(run(&mut t, &mut api, 12), []);
    assert!(t.scene().settled);
}

#[test]
fn guard_count_takes_the_first_value_and_drops_but_never_a_rise() {
    let mut m = Memory::new(OLD, vec![], None);
    assert!(m.guard_seen(4));
    assert!(!m.guard_seen(4));
    // The guard ended this Arena: keep the old count, or the evidence is gone.
    assert!(!m.guard_seen(5));
    assert_eq!(m.guard_ends, Some(4));
    assert!(m.guard_seen(0));
    assert_eq!(m.guard_ends, Some(0));
}

#[test]
fn a_crash_brings_the_scene_back_once_the_composition_is_loaded() {
    let mut api = relaunched();
    api.clips.remove(&55);
    let m = memory();
    let ev = crash(SHOW_LOG);
    // The API answers before the composition is loaded.
    assert_eq!(decide(&m, NEW, OK_AGE, &ev, &mut api), Decision::Wait);
    api.clips.insert(55);
    assert_eq!(decide(&m, NEW, OK_AGE, &ev, &mut api), Decision::Reconnect);
    assert!(api.connects.is_empty());
    assert_eq!(
        reconnect(&m.scene, &mut api),
        Reconnected {
            connected: vec![1, 3, 5],
            ..Default::default()
        }
    );
    assert_eq!(api.connects, [11, 33, 55]);
}

#[test]
fn the_decision_waits_for_the_evidence_and_gives_up_on_a_late_load() {
    let m = memory();
    let ev = crash(SHOW_LOG);
    let mut api = relaunched();
    let mut at = |age| decide(&m, NEW, age, &ev, &mut api);
    assert_eq!(at(DECIDE_AFTER_MS - 1), Decision::Wait);
    assert_eq!(at(DECIDE_AFTER_MS), Decision::Reconnect);
    assert_eq!(at(DECIDE_WITHIN_MS), Decision::Reconnect);
    assert_eq!(at(DECIDE_WITHIN_MS + 1), Decision::Nothing(Why::NotLoaded));
    assert_eq!(DECIDE_WITHIN_MS, 300_000);
    assert_eq!(RELAUNCH_WITHIN_MS, 600_000);
}

#[test]
fn a_normal_start_connects_nothing_and_asks_arena_nothing() {
    let mut api = relaunched();
    let ev = Evidence {
        guard_ends: Some(2),
        log: log(SHOW_LOG),
        ..Default::default()
    };
    assert_eq!(
        decide(&memory(), NEW, OK_AGE, &ev, &mut api),
        Decision::Nothing(Why::NormalStart)
    );
    assert_eq!(api.requests, 0);
}

#[test]
fn a_crash_on_the_way_out_of_save_and_quit_is_a_normal_quit() {
    assert_eq!(judge(&memory(), NEW, &crash(QUIT_LOG)), Err(Why::QuitCrash));
    // Arena may crash after any of the quit lines.
    for line in QUIT_LOG.lines() {
        let text = format!("{SHOW_LOG}\n{line}");
        assert_eq!(judge(&memory(), NEW, &crash(&text)), Err(Why::QuitCrash));
    }
}

/// The trial of 22.12.2026: the composition was saved 3 minutes before the crash, and the log
/// still held the quit of the Arena before.
#[test]
fn a_save_or_an_earlier_quit_in_the_log_is_not_a_quit() {
    for text in [
        SAVE_LOG.to_string(),
        format!("{QUIT_LOG}\n{START_LOG}\n{SAVE_LOG}"),
    ] {
        assert_eq!(judge(&memory(), NEW, &crash(&text)), Ok(()), "{text}");
    }
    let text = format!("{QUIT_LOG}\n{START_LOG}\n{SAVE_LOG}\n{QUIT_LOG}");
    assert_eq!(judge(&memory(), NEW, &crash(&text)), Err(Why::QuitCrash));
}

/// SNV, 22.12.2026 16:07: the driver was reset, Arena died in it without a crash folder, and
/// the guard had nothing left to end.
#[test]
fn a_crash_code_is_enough_without_a_crash_folder() {
    let with = |exit_code, text| {
        let m = Memory {
            exit_code,
            ..memory()
        };
        let ev = Evidence {
            guard_ends: Some(2),
            log: log(text),
            ..Default::default()
        };
        judge(&m, NEW, &ev)
    };
    for code in [0xC000_0409, 0xC000_0005, 0xC000_0000] {
        assert_eq!(with(Some(code), SHOW_LOG), Ok(()), "{code:#x}");
        assert_eq!(with(Some(code), QUIT_LOG), Err(Why::QuitCrash), "{code:#x}");
    }
    // A quit, a process someone ended (taskkill; PowerShell and .NET with -1), a logoff, Ctrl+C,
    // unknown.
    for code in [
        Some(0),
        Some(1),
        Some(0xFFFF_FFFF),
        Some(0xD000_0000),
        Some(0x4001_0004),
        Some(0xBFFF_FFFF),
        Some(0xC000_013A),
        None,
    ] {
        assert_eq!(with(code, SHOW_LOG), Err(Why::NormalStart), "{code:x?}");
    }
}

#[test]
fn a_memory_file_from_before_the_exit_code_is_read() {
    let mut v = serde_json::to_value(memory()).unwrap();
    v.as_object_mut().unwrap().remove("exit_code").unwrap();
    assert_eq!(serde_json::from_value::<Memory>(v).unwrap(), memory());
}

#[test]
fn a_hang_that_songplayer_ended_counts_as_a_crash() {
    let ends = |guard_ends, text| Evidence {
        guard_ends,
        log: log(text),
        ..Default::default()
    };
    assert_eq!(judge(&memory(), NEW, &ends(Some(3), SHOW_LOG)), Ok(()));
    assert_eq!(
        judge(&memory(), NEW, &ends(Some(3), QUIT_LOG)),
        Err(Why::QuitCrash)
    );
    // SongPlayer restarted, or does not answer: no evidence.
    for e in [Some(1), None] {
        assert_eq!(
            judge(&memory(), NEW, &ends(e, SHOW_LOG)),
            Err(Why::NormalStart)
        );
    }
    let mut m = memory();
    m.guard_ends = None;
    assert_eq!(
        judge(&m, NEW, &ends(Some(3), SHOW_LOG)),
        Err(Why::NormalStart)
    );
}

#[test]
fn without_the_old_log_a_quit_cannot_be_ruled_out() {
    let mut ev = crash(SHOW_LOG);
    ev.crashes[0].log = None;
    assert_eq!(judge(&memory(), NEW, &ev), Err(Why::NoLog));
    // The engine's own last look at the log serves too.
    ev.log = log(SHOW_LOG);
    assert_eq!(judge(&memory(), NEW, &ev), Ok(()));
    // Quit lines in either log decide.
    ev.crashes[0].log = log(SHOW_LOG);
    ev.log = log(QUIT_LOG);
    assert_eq!(judge(&memory(), NEW, &ev), Err(Why::QuitCrash));
    ev.crashes[0].log = None;
    ev.log = log(" \n");
    assert_eq!(judge(&memory(), NEW, &ev), Err(Why::NoLog));
    // The new Arena's log, copied after the relaunch, says nothing about the old one.
    let mut late = crash(SHOW_LOG);
    late.crashes[0].log.as_mut().unwrap().modified_ms = NEW.started_ms;
    assert_eq!(judge(&memory(), NEW, &late), Err(Why::NoLog));
    late.crashes[0].log.as_mut().unwrap().modified_ms = NEW.started_ms - 1;
    assert_eq!(judge(&memory(), NEW, &late), Ok(()));
}

#[test]
fn two_new_crashes_are_a_doubt_but_an_older_one_copied_late_is_not() {
    let mut ev = crash(SHOW_LOG);
    let mut other = ev.crashes[0].clone();
    other.name = "Arena/G2".into();
    other.at_ms = OLD.started_ms + 1;
    ev.crashes.push(other);
    assert_eq!(judge(&memory(), NEW, &ev), Err(Why::SeveralCrashes));
    ev.crashes[1].at_ms = OLD.started_ms;
    assert_eq!(judge(&memory(), NEW, &ev), Ok(()));
}

#[test]
fn a_start_long_after_the_crash_is_not_a_relaunch() {
    let at = |started_ms| ArenaId {
        pid: 4242,
        started_ms,
    };
    let mut m = memory();
    m.relaunch = None;
    let ev = crash(SHOW_LOG);
    // The crash was before Arena was seen gone, so it counts from the crash.
    assert_eq!(judge(&m, at(CRASH + RELAUNCH_WITHIN_MS), &ev), Ok(()));
    let late = at(CRASH + RELAUNCH_WITHIN_MS + 1);
    assert_eq!(judge(&m, late, &ev), Err(Why::TooLate));

    let guard_only = Evidence {
        crashes: vec![],
        log: log(SHOW_LOG),
        ..ev
    };
    m.gone_ms = None;
    assert_eq!(judge(&m, NEW, &guard_only), Err(Why::UnknownTime));
}

#[test]
fn a_second_start_before_the_decision_connects_nothing() {
    let again = ArenaId { pid: 5, ..NEW };
    assert_eq!(
        judge(&memory(), again, &crash(SHOW_LOG)),
        Err(Why::RestartedAgain)
    );
}

#[test]
fn a_scene_changed_shortly_before_the_crash_is_not_connected() {
    let mut api = playing();
    let mut t = learn(&mut api);
    api.active.insert(3, 34);
    run(&mut t, &mut api, 3);
    let mut m = memory();
    m.scene = t.scene().clone();
    assert_eq!(judge(&m, NEW, &crash(SHOW_LOG)), Err(Why::NotSettled));
}

#[test]
fn no_clip_before_the_crash_means_none_after_it() {
    let mut m = memory();
    m.scene.clips.clear();
    assert_eq!(judge(&m, NEW, &crash(SHOW_LOG)), Err(Why::NothingPlayed));
}

#[test]
fn a_person_who_was_faster_wins_on_any_layer() {
    let m = memory();
    let ev = crash(SHOW_LOG);
    // Layer 2 and the last one; neither needs to be in the remembered scene.
    for layer in [2, 5] {
        let mut api = relaunched();
        api.active.insert(layer, 999);
        assert_eq!(
            decide(&m, NEW, OK_AGE, &ev, &mut api),
            Decision::Nothing(Why::ClipConnected)
        );
    }
    // A layer that gives no answer may have a clip: ask again.
    let mut api = relaunched();
    api.broken = [2].into();
    assert_eq!(decide(&m, NEW, OK_AGE, &ev, &mut api), Decision::Wait);
}

/// 22.12.2026: 30 s after the relaunch 7 layers already played what they had played before.
#[test]
fn a_layer_that_already_plays_its_clip_does_not_stop_the_rest() {
    let m = memory();
    let mut api = relaunched();
    api.active.insert(3, 33);
    assert_eq!(
        decide(&m, NEW, OK_AGE, &crash(SHOW_LOG), &mut api),
        Decision::Reconnect
    );
    assert_eq!(
        reconnect(&m.scene, &mut api),
        Reconnected {
            connected: vec![1, 5],
            ..Default::default()
        }
    );
    assert_eq!(api.connects, [11, 55]);
}

#[test]
fn a_person_during_the_reconnect_stops_it() {
    let mut api = relaunched();
    api.person = Some((11, 3));
    assert_eq!(
        reconnect(&scene(), &mut api),
        Reconnected {
            connected: vec![1],
            failed: vec![],
            stopped_at: Some(3)
        }
    );
    assert_eq!(api.connects, [11]);
}

#[test]
fn a_clip_that_fails_does_not_hold_up_the_others() {
    let mut api = relaunched();
    api.broken = [1].into();
    api.refuses = Some(33);
    assert_eq!(
        reconnect(&scene(), &mut api),
        Reconnected {
            connected: vec![5],
            failed: vec![(1, "layer not readable".into()), (3, "500".into())],
            stopped_at: None
        }
    );
    assert_eq!(api.connects, [33, 55]);
}

#[test]
fn every_reason_reads_differently_in_the_log() {
    let all = [
        Why::NormalStart,
        Why::QuitCrash,
        Why::SeveralCrashes,
        Why::RestartedAgain,
        Why::NoLog,
        Why::UnknownTime,
        Why::TooLate,
        Why::NotSettled,
        Why::NothingPlayed,
        Why::NotLoaded,
        Why::ClipConnected,
    ];
    let texts: BTreeSet<String> = all.iter().map(|w| w.to_string()).collect();
    assert_eq!(texts.len(), all.len());
    assert!(texts.iter().all(|t| !t.is_empty()));
}

#[test]
fn the_reconnect_is_on_by_default_and_can_be_switched_off() {
    let c = Config::from_toml("").unwrap();
    assert!(c.scene.reconnect);
    assert_eq!((c.scene.arena_port, c.scene.songplayer_port), (8090, 8920));
    let off = Config::from_toml("[scene]\nreconnect = false\n").unwrap();
    assert!(!off.scene.reconnect);
}
