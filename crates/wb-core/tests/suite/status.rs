use wb_core::config::Config;
use wb_core::health::{evaluate, Inputs, Reason, State};
use wb_core::pacing::PacingWindow;
use wb_core::sender::SenderState;
use wb_core::slow_show::SlowShow;
use wb_core::status::{DisplayState, Status, TopologyState};

fn sender(connected: bool, age: Option<u64>) -> SenderState {
    SenderState {
        name: "Arena - Screen 2".into(),
        connected,
        listed: connected,
        width: 7680,
        height: 1080,
        last_picture_age_ms: age,
    }
}

fn display(acquired: bool) -> DisplayState {
    DisplayState {
        specialized: true,
        target_acquired: acquired,
        width: 7680,
        height: 1080,
        hz: 59.978,
    }
}

fn topo(matches: bool, failures: u32) -> TopologyState {
    TopologyState {
        matches,
        last_restore_ms: None,
        failures,
        gave_up: false,
    }
}

fn window(missed: u64) -> PacingWindow {
    PacingWindow {
        vblanks: 600,
        new: 300,
        repeats: 300,
        missed_vblanks: missed,
        ..Default::default()
    }
}

#[test]
fn healthy_is_ok() {
    let s = evaluate(&Inputs {
        display: &display(true),
        topology: &topo(true, 0),
        sender: &sender(true, Some(40)),
        pacing: &window(0),
    });
    assert_eq!(s, State::Ok);
}

#[test]
fn lost_sender_is_degraded() {
    let s = evaluate(&Inputs {
        display: &display(true),
        topology: &topo(true, 0),
        sender: &sender(false, Some(5000)),
        pacing: &window(0),
    });
    assert_eq!(s, State::Degraded(vec![Reason::SenderLost]));
}

#[test]
fn no_target_is_failed() {
    let s = evaluate(&Inputs {
        display: &display(false),
        topology: &topo(true, 0),
        sender: &sender(true, Some(40)),
        pacing: &window(0),
    });
    assert_eq!(s, State::Failed(vec![Reason::DisplayNotAcquired]));
}

#[test]
fn topology_mismatch_and_missed_vblanks_listed() {
    let s = evaluate(&Inputs {
        display: &display(true),
        topology: &topo(false, 1),
        sender: &sender(true, Some(40)),
        pacing: &window(3),
    });
    assert_eq!(
        s,
        State::Degraded(vec![Reason::TopologyMismatch, Reason::MissedVblanks(3)])
    );
}

#[test]
fn topology_gave_up_is_failed() {
    let mut t = topo(false, 3);
    t.gave_up = true;
    let s = evaluate(&Inputs {
        display: &display(true),
        topology: &t,
        sender: &sender(true, Some(40)),
        pacing: &window(0),
    });
    assert_eq!(s, State::Failed(vec![Reason::TopologyGaveUp]));
}

#[test]
fn status_json_shape() {
    let st = Status {
        version: "0.2.0".into(),
        state: State::Degraded(vec![Reason::SenderLost]),
        uptime_s: 12,
        display: display(true),
        topology: topo(true, 0),
        sender: sender(false, None),
        pacing: window(0),
        warnings: vec!["nvidia driver 590.1 != 581.57".into()],
        slow_shows: vec![SlowShow {
            at_ms: 1_794_582_766_123,
            us: 9_500,
            present: 4,
        }],
        slow_shows_total: 3,
        preset: Default::default(),
        outputs: vec![],
    };
    let v: serde_json::Value = serde_json::to_value(&st).unwrap();
    // JSON object key order carries no meaning: compare the key set.
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(|k| k.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "display",
            "outputs",
            "pacing",
            "preset",
            "reasons",
            "sender",
            "slow_shows",
            "slow_shows_total",
            "state",
            "topology",
            "uptime_s",
            "version",
            "warnings"
        ]
    );
    assert_eq!(v["state"], "degraded");
    assert_eq!(v["reasons"][0], "sender_lost");
    assert_eq!(v["sender"]["last_picture_age_ms"], serde_json::Value::Null);
    assert_eq!(v["display"]["hz"], 59.978);
    assert_eq!(v["pacing"]["missed_vblanks"], 0);
    assert_eq!(v["slow_shows"][0]["at_utc"], "15:12:46.123");
    assert_eq!(v["slow_shows"][0]["us"], 9_500);
    assert_eq!(v["slow_shows_total"], 3);
}

#[test]
fn config_defaults() {
    let c = Config::from_toml("").unwrap();
    assert_eq!(c.api.port, 8930);
    assert_eq!(c.sender.name, "Arena - Screen 2");
    assert_eq!(c.wall.monitor, "GSM779465795");
    assert_eq!(c.wall.width, 7680);
    assert_eq!(c.wall.height, 1080);
    assert_eq!(c.pacing.guard_us, 3500);
    assert_eq!(c.pacing.ring, 5);
}

#[test]
fn config_overrides_and_rejects_unknown_keys() {
    let c = Config::from_toml("[api]\nport = 9000\n[sender]\nname = \"Test\"\n").unwrap();
    assert_eq!(c.api.port, 9000);
    assert_eq!(c.sender.name, "Test");
    assert!(Config::from_toml("[api]\nprot = 1\n").is_err());
}

fn temp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("wb-config-{tag}-{}", std::process::id()))
}

#[test]
fn config_load_missing_file_gives_defaults() {
    let c = Config::load(&temp_path("missing")).unwrap();
    assert_eq!(c, Config::default());
}

#[test]
fn config_load_reads_the_file() {
    let p = temp_path("read");
    std::fs::write(&p, "[api]\nport = 9100\n").unwrap();
    let c = Config::load(&p);
    std::fs::remove_file(&p).unwrap();
    assert_eq!(c.unwrap().api.port, 9100);
}

#[test]
fn config_load_reports_bad_toml_and_unreadable_paths() {
    let p = temp_path("bad");
    std::fs::write(&p, "[api]\nport = \"x\"\n").unwrap();
    let bad = Config::load(&p);
    std::fs::remove_file(&p).unwrap();
    assert!(bad.unwrap_err().contains("wb-config-bad"));
    // A directory is not a missing file: it must not silently become defaults.
    let d = temp_path("dir");
    std::fs::create_dir_all(&d).unwrap();
    let dir = Config::load(&d);
    std::fs::remove_dir(&d).unwrap();
    assert!(dir.is_err());
}

#[test]
fn specialized_from_target_list() {
    use wb_core::status::specialized_from_targets;
    let t = vec![
        " usage=0 connected=false".to_string(),
        "CEN93200_1E_07E4_EC usage=0 connected=true".to_string(),
        "GSM779465795_0F_07DD_BC usage=2 connected=true".to_string(),
    ];
    assert!(specialized_from_targets(&t, "GSM779465795"));
    assert!(!specialized_from_targets(&t, "CEN93200"));
    assert!(!specialized_from_targets(&t, "NOPE"));
    let on_desktop = vec!["GSM779465795_0F_07DD_BC usage=1 connected=true".to_string()];
    assert!(!specialized_from_targets(&on_desktop, "GSM779465795"));
    let disconnected = vec!["GSM779465795_0F_07DD_BC usage=2 connected=false".to_string()];
    assert!(!specialized_from_targets(&disconnected, "GSM779465795"));
}

#[test]
fn wall_on_the_desktop_is_failed() {
    // The engine holds its target, but Windows shows the desktop on the wall.
    let mut d = display(true);
    d.specialized = false;
    let s = evaluate(&Inputs {
        display: &d,
        topology: &topo(true, 0),
        sender: &sender(true, Some(40)),
        pacing: &window(0),
    });
    assert_eq!(s, State::Failed(vec![Reason::DisplayOnDesktop]));
    assert_eq!(
        serde_json::to_value(Reason::DisplayOnDesktop).unwrap(),
        "display_on_desktop"
    );
}

#[test]
fn wall_target_present_needs_its_id_connected() {
    use wb_core::status::wall_target_present;
    let t = vec![
        "CEN93200_1E_07E4_EC usage=0 connected=true".to_string(),
        "GSM779465795_0F_07DD_BC usage=1 connected=true".to_string(),
    ];
    assert!(wall_target_present(&t, "GSM779465795"));
    assert!(!wall_target_present(&t, "NOPE"));
    let off = vec!["GSM779465795_0F_07DD_BC usage=1 connected=false".to_string()];
    assert!(!wall_target_present(&off, "GSM779465795"));
}

#[test]
fn foreign_span_names_a_surround_target_that_is_not_the_wall() {
    use wb_core::status::foreign_span;
    // SNV 30.10.: TVs off, the re-formed span came up as a generic 5760 wide display.
    let bad = vec![
        "CEN93200_1E_07E4_EC usage=0 connected=true".to_string(),
        "NVS10DE65795_0F_07DD_57 usage=1 connected=true".to_string(),
    ];
    assert_eq!(
        foreign_span(&bad, "GSM779465795").as_deref(),
        Some("NVS10DE65795_0F_07DD_57")
    );
    let good = vec![
        "GSM779465795_0F_07DD_BC usage=2 connected=true".to_string(),
        "NVS10DE65795_0F_07DD_57 usage=0 connected=true".to_string(),
    ];
    assert_eq!(foreign_span(&good, "GSM779465795"), None);
    let gone = vec!["NVS10DE65795_0F_07DD_57 usage=1 connected=false".to_string()];
    assert_eq!(foreign_span(&gone, "GSM779465795"), None);
}

#[test]
fn the_walls_panels_are_told_by_their_make() {
    use wb_core::status::{panels_off_desktop, same_make};
    const WALL: &str = "GSM779465795";
    assert!(same_make("GSM7794575846_01_07EA_8A", WALL));
    assert!(!same_make("GSM7795575846_01_07EA_8A", WALL));
    assert!(!same_make("LED0001", WALL));
    assert!(!same_make("GSM", WALL) && !same_make("GSM7794575846", "GSM"));

    let t = |l: &[&str]| -> Vec<String> { l.iter().map(|s| s.to_string()).collect() };
    let panel = "GSM7794575846_01_07EA_8A usage=2 connected=true";
    assert!(panels_off_desktop(&t(&[panel]), WALL));
    let wall = "GSM779465795_0F_07DD_BC usage=2 connected=true";
    for other in [
        t(&[]),
        t(&[wall]),
        // The joined wall is there: nothing to do for a remembered panel.
        t(&[panel, wall]),
        t(&["GSM7794575846_01_07EA_8A usage=1 connected=true"]),
        t(&["GSM7794575846_01_07EA_8A usage=2 connected=false"]),
        // A LED processor of another preset.
        t(&["LED0001_01 usage=2 connected=true"]),
    ] {
        assert!(!panels_off_desktop(&other, WALL), "{other:?}");
    }
}

#[test]
fn a_display_that_is_not_listed_is_not_on_the_desktop() {
    use wb_core::status::on_desktop;
    let line = |l: &str| vec![l.to_string()];
    assert!(on_desktop(&line("LED1_0 usage=1 connected=true"), "LED1"));
    for other in [
        vec![],
        line("LED1_0 usage=2 connected=true"),
        line("LED1_0 usage=1 connected=false"),
        line("LED2_0 usage=1 connected=true"),
    ] {
        assert!(!on_desktop(&other, "LED1"), "{other:?}");
    }
}
