//! `outputs[]` of the status, and the top-level fields that follow the lead output (#40).

use wb_core::config::Config;
use wb_core::health::{Reason, State};
use wb_core::pacing::PacingWindow;
use wb_core::plan::{config_wall, OutputPlan, Plan};
use wb_core::preset::Source;
use wb_core::sender::{SenderState, SenderWatch};
use wb_core::slow_show::SlowShow;
use wb_core::status::{DisplayState, PresetState, Status, TopologyState, WindowReport};

fn empty() -> Status {
    Status {
        version: "0.3.0".into(),
        state: State::Ok,
        uptime_s: 0,
        display: display(1),
        topology: TopologyState {
            matches: true,
            last_restore_ms: None,
            failures: 0,
            gave_up: false,
        },
        sender: sender("old", true),
        pacing: window(9),
        warnings: vec!["w".into()],
        slow_shows: vec![slow()],
        slow_shows_total: 1,
        preset: PresetState::default(),
        outputs: vec![],
    }
}

fn slow() -> SlowShow {
    SlowShow {
        at_ms: 1,
        us: 9_000,
        present: 1,
    }
}

fn display(width: u32) -> DisplayState {
    DisplayState {
        specialized: true,
        target_acquired: true,
        width,
        height: 1080,
        hz: 60.0,
    }
}

fn no_display() -> DisplayState {
    DisplayState {
        specialized: false,
        target_acquired: false,
        width: 0,
        height: 0,
        hz: 0.0,
    }
}

fn sender(name: &str, connected: bool) -> SenderState {
    SenderState {
        connected,
        ..SenderWatch::new(name).state(0)
    }
}

fn window(missed: u64) -> PacingWindow {
    PacingWindow {
        vblanks: 600,
        missed_vblanks: missed,
        ..Default::default()
    }
}

fn report(width: u32, name: &str, connected: bool, missed: u64) -> WindowReport {
    WindowReport {
        display: display(width),
        sender: sender(name, connected),
        pacing: window(missed),
        slow_shows: vec![slow(), slow()],
        slow_shows_total: 7,
        uptime_s: 33,
    }
}

/// Black, "A", "B".
fn three() -> Plan {
    let output = |m: &str, s: Option<&str>| OutputPlan {
        take: false,
        monitor: m.into(),
        mode: None,
        source: s.map(|s| Source {
            sender: s.into(),
            crop: None,
        }),
        scale: true,
    };
    Plan {
        name: "Akcia".into(),
        surround: false,
        outputs: vec![
            output("LED1", None),
            output("LED2", Some("A")),
            output("LED3", Some("B")),
        ],
    }
}

/// All three outputs run.
fn running() -> Status {
    let mut s = empty();
    s.begin(&three(), true);
    s.set_display(0, display(1), None, 1);
    s.set_window(1, report(2, "A", true, 0));
    s.set_display(1, display(2), None, 1);
    s.set_window(2, report(3, "B", true, 0));
    s.set_display(2, display(3), None, 1);
    s
}

#[test]
fn a_starting_preset_is_dark_and_failed_until_its_workers_report() {
    let mut s = empty();
    s.begin(&config_wall(&Config::default()), false);
    assert_eq!(s.state, State::Failed(vec![Reason::DisplayNotAcquired]));
    assert_eq!(s.display, no_display());
    assert_eq!(s.sender, sender("Arena - Screen 2", false));
    assert_eq!(s.pacing, PacingWindow::default());
    assert!(s.slow_shows.is_empty());
    assert_eq!(s.slow_shows_total, 0);
    assert_eq!(s.preset.running, "SNV");
    assert!(!s.preset.switching);
    assert_eq!(s.outputs.len(), 1);
    assert_eq!(s.outputs[0].monitor, "GSM779465795");
    assert!(s.outputs[0].lead);
}

#[test]
fn one_output_gives_the_top_level_fields_as_before_the_presets() {
    let mut s = empty();
    s.begin(&config_wall(&Config::default()), false);
    s.set_display(0, display(7680), None, 5);
    assert_eq!(s.uptime_s, 5);
    assert_eq!(s.display, display(7680));
    assert_eq!(s.state, State::Degraded(vec![Reason::SenderLost]));

    s.set_window(0, report(7680, "Arena - Screen 2", true, 0));
    assert_eq!(s.state, State::Ok);
    assert_eq!(s.sender, sender("Arena - Screen 2", true));
    assert_eq!(s.pacing, window(0));
    assert_eq!((s.slow_shows.len(), s.slow_shows_total), (2, 7));
    assert_eq!(s.uptime_s, 33);

    // The Surround counts for the whole, not for the output.
    s.topology.matches = false;
    s.set_window(0, report(7680, "Arena - Screen 2", true, 3));
    assert_eq!(
        s.state,
        State::Degraded(vec![Reason::TopologyMismatch, Reason::MissedVblanks(3)])
    );
    assert_eq!(
        s.outputs[0].state,
        State::Degraded(vec![Reason::MissedVblanks(3)])
    );
}

#[test]
fn the_keepers_view_of_the_desktop_outlives_the_windows() {
    let mut s = running();
    let targets = vec![
        "LED1 usage=2 connected=true".to_string(),
        "LED2 usage=1 connected=true".to_string(),
        "LED3 usage=2 connected=true".to_string(),
    ];
    s.set_specialized(&targets);
    assert!(!s.display.specialized);
    let seen: Vec<bool> = s.outputs.iter().map(|o| o.display.specialized).collect();
    assert_eq!(seen, [true, false, true]);
    s.set_window(1, report(2, "A", true, 0));
    assert_eq!(s.state, State::Failed(vec![Reason::DisplayOnDesktop]));
    assert!(!s.display.specialized);
}

#[test]
fn the_top_level_follows_the_first_output_with_a_picture() {
    let mut s = running();
    assert_eq!(s.state, State::Ok);
    assert_eq!(s.preset.running, "Akcia");
    assert!(s.preset.switching);
    let leads: Vec<bool> = s.outputs.iter().map(|o| o.lead).collect();
    assert_eq!(leads, [false, true, false]);
    assert_eq!(s.display, display(2));
    assert_eq!(s.sender.name, "A");
    // Another output's window leaves them alone.
    s.slow_shows_total = 1;
    s.set_window(2, report(3, "B", true, 0));
    assert_eq!(s.display, display(2));
    assert_eq!(s.sender.name, "A");
    assert_eq!(s.slow_shows_total, 1);
    // A black output never gets a sender.
    s.set_window(0, report(1, "", false, 0));
    assert_eq!(s.outputs[0].sender, None);
    assert_eq!(s.outputs[0].state, State::Ok);
    assert_eq!(s.state, State::Ok);
}

#[test]
fn an_output_that_is_not_right_is_named_by_its_number() {
    let mut s = running();
    s.set_display(2, no_display(), Some("nie je tam".into()), 2);
    assert_eq!(s.outputs[2].error.as_deref(), Some("nie je tam"));
    assert_eq!(s.state, State::Degraded(vec![Reason::OutputFailed(3)]));
    s.set_window(1, report(2, "A", false, 0));
    assert_eq!(
        s.state,
        State::Degraded(vec![Reason::SenderLost, Reason::OutputFailed(3)])
    );
    s.set_display(1, no_display(), None, 2);
    s.set_window(0, report(1, "", false, 2));
    assert_eq!(
        s.state,
        State::Failed(vec![
            Reason::DisplayNotAcquired,
            Reason::OutputDegraded(1),
            Reason::OutputFailed(3)
        ])
    );
}

#[test]
fn a_black_lead_has_an_empty_sender_and_is_ok() {
    let mut p = three();
    p.outputs.truncate(1);
    let mut s = empty();
    s.begin(&p, false);
    s.set_display(0, display(1), None, 1);
    assert_eq!(s.state, State::Ok);
    assert_eq!(s.sender, sender("", false));
}

#[test]
fn the_wire_has_the_outputs_and_the_reason_a_preset_is_not_on() {
    let mut s = running();
    s.set_display(2, no_display(), Some("nie je tam".into()), 2);
    s.preset.error = Some("Preset sa nezapol.".into());
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v["preset"],
        serde_json::json!({"running": "Akcia", "switching": true, "error": "Preset sa nezapol."})
    );
    assert_eq!(
        v["warnings"],
        serde_json::json!(["w", "Preset sa nezapol."])
    );
    assert_eq!(v["reasons"], serde_json::json!([{"output_failed": 3}]));
    let o = &v["outputs"];
    assert_eq!(o[0]["sender"], serde_json::Value::Null);
    assert_eq!(o[1]["lead"], true);
    assert_eq!(o[1]["sender"]["name"], "A");
    assert_eq!(o[1]["pacing"]["vblanks"], 600);
    assert_eq!(o[1]["display"]["width"], 2);
    assert_eq!(o[1]["error"], serde_json::Value::Null);
    assert_eq!(o[2]["monitor"], "LED3");
    assert_eq!(o[2]["state"], "failed");
    assert_eq!(o[2]["reasons"][0], "display_not_acquired");
    assert_eq!(o[2]["error"], "nie je tam");
}

#[test]
fn a_hopeless_error_lasts_until_the_display_is_reported_again() {
    let mut s = running();
    s.set_hopeless(1);
    let hopeless = |s: &Status| s.outputs.iter().map(|o| o.hopeless).collect::<Vec<_>>();
    assert_eq!(hopeless(&s), [false, true, false]);
    s.set_display(1, no_display(), Some("iná chyba".into()), 1);
    assert_eq!(hopeless(&s), [false; 3]);
}

#[test]
fn a_frozen_picture_is_on_the_wire_until_the_display_is_lost() {
    let mut s = running();
    let wire =
        |s: &Status| serde_json::to_value(s).unwrap()["outputs"][1]["frozen_since_ms"].clone();
    assert!(wire(&s).is_null());
    s.outputs[1].frozen_since_ms = Some(7);
    s.set_window(1, report(2, "B", true, 0));
    assert_eq!(wire(&s), 7);
    s.set_display(1, display(2), None, 1);
    assert!(wire(&s).is_null());
}

#[test]
fn the_same_outputs_can_get_the_name_of_another_preset() {
    let mut s = running();
    let outputs = s.preset.plan.outputs.clone();
    assert_eq!(outputs, three().outputs);
    s.preset.rename("Iný");
    assert_eq!(s.preset.running, "Iný");
    // `/api/sockets` names the preset by its plan.
    assert_eq!(s.preset.plan.name, "Iný");
    assert_eq!(s.preset.plan.outputs, outputs);
}
