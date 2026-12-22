//! When a new preset takes over, when it is confirmed and when the previous one returns (#40).

use wb_core::plan::{OutputPlan, Plan};
use wb_core::preset::Source;
use wb_core::switcher::{
    not_on, Action, Answer, OutputFact, Switcher, COME_UP_MS, JOIN_MS, SETTLE_MS,
};

fn preset(name: &str, surround: bool, monitors: &[&str]) -> Plan {
    Plan {
        name: name.into(),
        surround,
        outputs: monitors
            .iter()
            .map(|m| OutputPlan {
                monitor: m.to_string(),
                mode: None,
                source: Some(Source {
                    sender: "Arena".into(),
                    crop: None,
                }),
                scale: true,
                take: !surround,
            })
            .collect(),
    }
}

fn wall() -> Plan {
    preset("SNV", true, &["WALL"])
}

fn event() -> Plan {
    preset("Akcia", false, &["LED1", "LED2"])
}

fn other() -> Plan {
    preset("Iný", false, &["WALL"])
}

fn there() -> Vec<String> {
    ["WALL", "LED1", "LED2"]
        .iter()
        .map(|i| format!("{i} usage=2 connected=true"))
        .collect()
}

/// One look while every display is there.
fn tick(s: &mut Switcher, now_ms: u64, outputs: &[OutputFact]) -> Action {
    s.tick(now_ms, outputs, there)
}

fn up() -> OutputFact {
    OutputFact {
        acquired: true,
        ..Default::default()
    }
}

fn dark() -> OutputFact {
    OutputFact::default()
}

fn gone() -> OutputFact {
    OutputFact {
        ended: true,
        ..up()
    }
}

/// "Iný" runs and "Akcia" was started at 1000 ms.
fn trying() -> Switcher {
    let mut s = Switcher::new(other());
    assert_eq!(s.request(Ok(event()), &there()), Answer::Switch);
    s.started(1_000);
    s
}

#[test]
fn at_the_start_the_wall_waits_for_its_display_as_long_as_it_takes() {
    let mut s = Switcher::new(wall());
    assert!(!s.on_trial());
    s.started(0);
    assert_eq!(tick(&mut s, 10 * JOIN_MS, &[dark()]), Action::None);
    assert_eq!(s.running(), &wall());
    assert_eq!(tick(&mut s, 10 * JOIN_MS, &[gone()]), Action::Quit);
}

#[test]
fn a_preset_is_confirmed_once_every_output_held_its_display_for_a_while() {
    let mut s = trying();
    assert!(s.on_trial());
    assert_eq!(s.running(), &event());
    assert_eq!(tick(&mut s, 2_000, &[up(), dark()]), Action::None);
    assert_eq!(tick(&mut s, 3_000, &[up(), up()]), Action::None);
    assert_eq!(
        tick(&mut s, 3_000 + SETTLE_MS - 1, &[up(), up()]),
        Action::None
    );
    assert_eq!(
        tick(&mut s, 3_000 + SETTLE_MS, &[up(), up()]),
        Action::Confirm
    );
    assert!(!s.on_trial());
    assert_eq!(s.running(), &event());
    // From now on a lost display is the worker's to get back.
    assert_eq!(tick(&mut s, 900_000, &[dark(), dark()]), Action::None);
    assert_eq!(tick(&mut s, 900_000, &[up(), gone()]), Action::Quit);
}

#[test]
fn an_output_that_drops_out_starts_the_wait_again() {
    let mut s = trying();
    assert_eq!(tick(&mut s, 3_000, &[up(), up()]), Action::None);
    assert_eq!(tick(&mut s, 4_000, &[up(), dark()]), Action::None);
    assert_eq!(tick(&mut s, 5_000, &[up(), up()]), Action::None);
    assert_eq!(tick(&mut s, 3_000 + SETTLE_MS, &[up(), up()]), Action::None);
    assert_eq!(
        tick(&mut s, 5_000 + SETTLE_MS, &[up(), up()]),
        Action::Confirm
    );
}

#[test]
fn the_previous_preset_returns_when_an_output_stays_dark() {
    let mut s = trying();
    let mut second = dark();
    second.error = Some("displej neponúka 1920 × 1080, 50 Hz".into());
    let now = [up(), second];
    assert_eq!(tick(&mut s, 1_000 + COME_UP_MS - 1, &now), Action::None);
    assert_eq!(
        tick(&mut s, 1_000 + COME_UP_MS, &now),
        Action::RollBack("Výstup 2 (LED2): displej neponúka 1920 × 1080, 50 Hz.".into())
    );
    assert!(!s.on_trial());
    assert_eq!(s.running(), &other());
    // It is not tried in turn: it waits for its display as before.
    s.started(40_000);
    assert_eq!(tick(&mut s, 40_000 + 10 * JOIN_MS, &[dark()]), Action::None);
}

#[test]
fn outputs_that_come_up_just_in_time_still_get_their_wait() {
    let mut s = trying();
    let at = 1_000 + COME_UP_MS;
    assert_eq!(tick(&mut s, at - 1, &[up(), up()]), Action::None);
    assert_eq!(tick(&mut s, at, &[up(), up()]), Action::None);
    assert_eq!(tick(&mut s, at + SETTLE_MS, &[up(), up()]), Action::Confirm);
}

#[test]
fn an_output_with_a_fault_is_not_up_though_it_holds_its_display() {
    let mut s = trying();
    let mut faulty = up();
    faulty.error = Some("obraz sa nedá prispôsobiť".into());
    let now = [faulty, up()];
    assert_eq!(tick(&mut s, 1_000 + SETTLE_MS * 2, &now), Action::None);
    assert_eq!(
        tick(&mut s, 1_000 + COME_UP_MS, &now),
        Action::RollBack("Výstup 1 (LED1): obraz sa nedá prispôsobiť.".into())
    );
}

#[test]
fn a_worker_that_ends_brings_the_previous_preset_back_at_once() {
    let mut s = trying();
    assert_eq!(
        tick(&mut s, 1_100, &[gone(), dark()]),
        Action::RollBack(
            "Výstup 1 (LED1): jeho vlákno skončilo. \
             Výstup 2 (LED2): displej sa nepodarilo získať."
                .into()
        )
    );
    assert_eq!(s.running(), &other());
}

#[test]
fn joining_or_parting_the_wall_first_gets_more_time() {
    let mut s = Switcher::new(event());
    // Its display is not there before the keeper joins it.
    assert_eq!(s.request(Ok(wall()), &[]), Answer::Switch);
    s.started(0);
    assert_eq!(tick(&mut s, JOIN_MS - 1, &[dark()]), Action::None);
    assert!(matches!(
        tick(&mut s, JOIN_MS, &[dark()]),
        Action::RollBack(_)
    ));
    assert_eq!(s.running(), &event());

    let mut s = Switcher::new(wall());
    assert_eq!(s.request(Ok(event()), &there()), Answer::Switch);
    s.started(0);
    let now = [dark(), dark()];
    assert_eq!(tick(&mut s, JOIN_MS - 1, &now), Action::None);
    assert!(matches!(tick(&mut s, JOIN_MS, &now), Action::RollBack(_)));
    assert_eq!(s.running(), &wall());
}

#[test]
fn an_error_that_no_retry_mends_ends_the_trial_at_once() {
    let mut s = trying();
    let mut second = dark();
    second.error = Some("displej neponúka 1280 × 720, 50 Hz".into());
    assert_eq!(tick(&mut s, 1_100, &[up(), second.clone()]), Action::None);
    second.hopeless = true;
    assert_eq!(
        tick(&mut s, 1_200, &[up(), second.clone()]),
        Action::RollBack("Výstup 2 (LED2): displej neponúka 1280 × 720, 50 Hz.".into())
    );
    assert_eq!(s.running(), &other());
    // A running preset is not given up: the display may be changed for another one.
    assert_eq!(tick(&mut s, 1_300, &[second]), Action::None);
}

#[test]
fn a_refused_preset_leaves_the_running_one_alone() {
    let mut s = Switcher::new(wall());
    assert_eq!(
        s.request(Err("zle".into()), &there()),
        Answer::Refuse("zle".into())
    );
    match s.request(Ok(event()), &[]) {
        Answer::Refuse(why) => assert!(why.contains("LED1") && why.contains("LED2"), "{why}"),
        a => panic!("{a:?}"),
    }
    assert!(!s.on_trial());
    assert_eq!(s.running(), &wall());
}

#[test]
fn one_switch_at_a_time() {
    let mut s = trying();
    // The page of the first one must not read that its preset was refused.
    assert!(matches!(s.request(Ok(other()), &there()), Answer::Busy(_)));
    assert!(matches!(s.request(Err("zle".into()), &[]), Answer::Busy(_)));
    assert_eq!(s.running(), &event());
    assert!(s.on_trial());
}

#[test]
fn the_same_outputs_under_another_name_are_not_restarted() {
    let mut s = Switcher::new(wall());
    let mut copy = wall();
    copy.name = "SNV 2".into();
    assert_eq!(s.request(Ok(copy.clone()), &[]), Answer::AlreadyOn);
    assert!(!s.on_trial());
    assert_eq!(s.running(), &copy);
    // An edited preset of the same name is another one.
    let mut edited = copy;
    edited.outputs[0].source = None;
    assert_eq!(s.request(Ok(edited), &there()), Answer::Switch);
}

#[test]
fn a_previous_preset_without_its_displays_is_named_as_dark() {
    let mut s = Switcher::new(event());
    assert_eq!(s.request(Ok(other()), &there()), Answer::Switch);
    s.started(0);
    match s.tick(COME_UP_MS, &[dark()], Vec::new) {
        Action::RollBack(why) => {
            assert!(
                why.contains("Predošlý preset teraz tiež nesvieti: Displej LED1 nie je pripojený."),
                "{why}"
            )
        }
        a => panic!("{a:?}"),
    }
    assert_eq!(s.running(), &event());
    assert!(!s.on_trial());
}

#[test]
fn the_page_reads_what_is_on_and_why() {
    // "zapnutý", not "beží": right after a way back its outputs are still dark.
    assert_eq!(
        not_on("Akcia", "SNV", "Dôvod."),
        "Preset „Akcia“ sa nezapol, zapnutý ostáva „SNV“. Dôvod."
    );
    assert_eq!(
        not_on("SNV", "SNV", "Dôvod."),
        "Zmenený preset „SNV“ sa nezapol, ostáva jeho predošlá podoba. Dôvod."
    );
}
