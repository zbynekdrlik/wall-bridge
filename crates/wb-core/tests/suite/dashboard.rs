//! The dashboard's text, computed from the `/api/status` JSON (#31). The Leptos UI only
//! renders what these functions return.

use wb_core::dashboard::{headline, preset_line, preset_mark, rows, StatusView};
use wb_core::health::{Reason, State};
use wb_core::pacing::PacingWindow;
use wb_core::sender::SenderState;
use wb_core::status::{DisplayState, Status, TopologyState};

fn status(state: State) -> Status {
    Status {
        version: "0.2.24".into(),
        state,
        uptime_s: 42,
        display: DisplayState {
            specialized: true,
            target_acquired: true,
            width: 7680,
            height: 1080,
            hz: 59.978,
        },
        topology: TopologyState {
            matches: true,
            last_restore_ms: None,
            failures: 0,
            gave_up: false,
        },
        sender: SenderState {
            name: "Arena - Screen 2".into(),
            connected: true,
            listed: true,
            width: 7680,
            height: 1080,
            last_picture_age_ms: Some(33),
        },
        pacing: PacingWindow {
            vblanks: 600,
            new: 300,
            repeats: 300,
            missed_vblanks: 2,
            arrival_ms_p50: 3.26,
            arrival_ms_p90: 9.04,
            ..Default::default()
        },
        warnings: vec![],
        slow_shows: vec![],
        slow_shows_total: 0,
        preset: Default::default(),
        outputs: vec![],
    }
}

/// Through the wire, exactly as the browser receives it.
fn view(s: &Status) -> StatusView {
    serde_json::from_str(&serde_json::to_string(s).unwrap()).unwrap()
}

fn value<'a>(r: &'a [(String, String)], label: &str) -> &'a str {
    &r.iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .1
}

#[test]
fn the_view_reads_the_status_json() {
    let v = view(&status(State::Ok));
    assert_eq!(v.version, "0.2.24");
    assert_eq!(v.state, "ok");
    assert_eq!(v.uptime_s, 42);
    assert_eq!(v.sender.last_picture_age_ms, Some(33));
}

#[test]
fn headline_ok() {
    assert_eq!(
        headline(&view(&status(State::Ok))),
        ("ok".to_string(), "Stena OK".to_string())
    );
}

#[test]
fn headline_degraded_lists_reasons() {
    let v = view(&status(State::Degraded(vec![
        Reason::SenderLost,
        Reason::MissedVblanks(3),
    ])));
    assert_eq!(
        headline(&v),
        (
            "degraded".to_string(),
            "Stena beží, ale niečo nesedí — sender_lost, {\"missed_vblanks\":3}".to_string()
        )
    );
}

#[test]
fn headline_failed() {
    let v = view(&status(State::Failed(vec![Reason::DisplayNotAcquired])));
    assert_eq!(
        headline(&v),
        (
            "failed".to_string(),
            "Stena nie je na mostíku — display_not_acquired".to_string()
        )
    );
}

#[test]
fn rows_show_the_wall_and_the_sender() {
    let r = rows(&view(&status(State::Ok)));
    assert_eq!(value(&r, "Displej"), "7680×1080 @ 59.978 Hz");
    assert_eq!(value(&r, "Mimo desktopu"), "áno");
    assert_eq!(
        value(&r, "Zdroj (Spout)"),
        "Arena - Screen 2 — pripojený 7680×1080"
    );
    assert_eq!(value(&r, "Posledný nový obraz"), "33 ms");
    assert_eq!(value(&r, "Nové / opakované (10 s)"), "300 / 300");
    assert_eq!(value(&r, "Zmeškané vblanky (10 s)"), "2");
    assert_eq!(value(&r, "Príchod p50 / p90"), "3.3 / 9.0 ms");
    assert_eq!(value(&r, "Surround"), "podľa definície");
    assert_eq!(value(&r, "Beží"), "42 s");
    assert!(r.iter().all(|(l, _)| l != "Upozornenia"));
}

#[test]
fn rows_for_a_lost_wall() {
    let mut s = status(State::Ok);
    s.display.target_acquired = false;
    s.display.specialized = false;
    s.sender.connected = false;
    s.sender.last_picture_age_ms = None;
    s.topology.matches = false;
    s.warnings = vec!["prvé".into(), "druhé".into()];
    let r = rows(&view(&s));
    assert_eq!(value(&r, "Displej"), "nezískaný");
    assert_eq!(value(&r, "Mimo desktopu"), "nie");
    assert_eq!(value(&r, "Zdroj (Spout)"), "Arena - Screen 2 — chýba");
    assert_eq!(value(&r, "Posledný nový obraz"), "—");
    assert_eq!(value(&r, "Surround"), "nezhoduje sa");
    assert_eq!(value(&r, "Upozornenia"), "prvé\ndruhé");
}

#[test]
fn rows_keep_their_order() {
    let r = rows(&view(&status(State::Ok)));
    let labels: Vec<&str> = r.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Displej",
            "Mimo desktopu",
            "Zdroj (Spout)",
            "Posledný nový obraz",
            "Nové / opakované (10 s)",
            "Zmeškané vblanky (10 s)",
            "Príchod p50 / p90",
            "Surround",
            "Beží",
        ]
    );
}

#[test]
fn several_outputs_get_a_row_with_a_line_each() {
    use wb_core::status::OutputStatus;
    let mut s = status(State::Ok);
    let output = |monitor: &str, on: bool, sender: Option<SenderState>| OutputStatus {
        hopeless: false,
        frozen_since_ms: None,
        monitor: monitor.into(),
        lead: false,
        state: State::Ok,
        error: None,
        display: DisplayState {
            target_acquired: on,
            width: 1920,
            ..s.display.clone()
        },
        sender,
        pacing: PacingWindow::default(),
    };
    let mut lost = s.sender.clone();
    lost.connected = false;
    let mut outputs = vec![
        output("LED1", true, Some(s.sender.clone())),
        output("LED2", true, Some(lost)),
        output("LED3", true, None),
        output("LED4", false, None),
    ];
    outputs[3].error = Some("nie je tam".into());
    s.outputs = outputs[..1].to_vec();
    // One output is what the other rows describe.
    assert!(!rows(&view(&s)).iter().any(|(l, _)| l == "Výstupy"));
    s.outputs = outputs;
    let r = rows(&view(&s));
    assert_eq!(
        value(&r, "Výstupy"),
        "1. LED1: 1920×1080 @ 59.978 Hz, Arena - Screen 2\n\
         2. LED2: 1920×1080 @ 59.978 Hz, Arena - Screen 2 chýba\n\
         3. LED3: 1920×1080 @ 59.978 Hz, čierna\n\
         4. LED4: nezískaný (nie je tam)"
    );
}

#[test]
fn the_running_preset_is_named_with_what_it_does() {
    use wb_core::plan::config_wall;
    let mut plan = config_wall(&Default::default());
    plan.name = "Akcia".into();
    plan.outputs.push(plan.outputs[0].clone());
    let line = |s: &Status| preset_line(&view(s)).map(|(c, t, _)| (c, t));
    let mut s = status(State::Ok);
    assert_eq!(line(&s), None);

    s.begin(&plan, true);
    assert_eq!(line(&s), Some(("degraded", "Zapína sa: Akcia".into())));
    s.preset.switching = false;
    let dark = "Zapnutý preset: Akcia, žiadny výstup nesvieti";
    assert_eq!(line(&s), Some(("failed", dark.into())));
    s.outputs[1].display.target_acquired = true;
    let half = "Beží: Akcia, svieti 1 z 2 výstupov";
    assert_eq!(line(&s), Some(("degraded", half.into())));
    s.outputs[0].display.target_acquired = true;
    assert_eq!(line(&s), Some(("ok", "Beží: Akcia".into())));

    // A refused or failed switch: what runs, and why not the other one.
    s.preset.error = Some("Preset „B“ sa nezapol.".into());
    let (class, text, why) = preset_line(&view(&s)).unwrap();
    assert_eq!((class, text.as_str()), ("ok", "Beží: Akcia"));
    assert_eq!(why.as_deref(), Some("Preset „B“ sa nezapol."));
}

#[test]
fn the_list_marks_a_dark_preset_as_dark() {
    let mut s = status(State::Ok);
    let mark = |s: &Status| preset_mark(&view(s)).map(|(n, c, t)| (n, c, t.to_string()));
    assert_eq!(mark(&s), None);
    s.begin(&wb_core::plan::config_wall(&Default::default()), true);
    let of = |class, text: &str| Some(("SNV".to_string(), class, text.to_string()));
    assert_eq!(mark(&s), of("warn", "zapína sa"));
    s.preset.switching = false;
    assert_eq!(mark(&s), of("warn", "nesvieti"));
    s.outputs[0].display.target_acquired = true;
    assert_eq!(mark(&s), of("on", "beží"));
}

/// A status without the preset (an older engine behind an open page) is still read.
#[test]
fn a_status_without_a_preset_is_read() {
    let mut v = serde_json::to_value(status(State::Ok)).unwrap();
    v.as_object_mut().unwrap().remove("preset");
    let s: StatusView = serde_json::from_value(v).unwrap();
    assert_eq!(preset_line(&s), None);
}

#[test]
fn a_frozen_picture_is_named_with_its_time_and_outputs() {
    use wb_core::dashboard::frozen_line;
    let mut plan = wb_core::plan::config_wall(&Default::default());
    let mut s = status(State::Ok);
    let line = |s: &Status| frozen_line(&view(s), |ms| format!("<{ms}>"));
    assert_eq!(line(&s), None);
    s.begin(&plan, false);
    assert_eq!(line(&s), None);
    s.outputs[0].frozen_since_ms = Some(9);
    assert_eq!(line(&s).unwrap(), "Obraz je zmrazený od <9>");
    plan.outputs = vec![plan.outputs[0].clone(); 3];
    s.begin(&plan, false);
    s.outputs[2].frozen_since_ms = Some(5);
    assert_eq!(line(&s).unwrap(), "Obraz je zmrazený od <5>, výstup 3");
    s.outputs[0].frozen_since_ms = Some(6);
    assert_eq!(line(&s).unwrap(), "Obraz je zmrazený od <5>, výstup 1, 3");
    // An engine from before the freeze.
    let mut v = serde_json::to_value(&s).unwrap();
    for o in v["outputs"].as_array_mut().unwrap() {
        o.as_object_mut().unwrap().remove("frozen_since_ms");
    }
    let old: StatusView = serde_json::from_value(v).unwrap();
    assert_eq!(frozen_line(&old, |_| String::new()), None);
}
