//! When the card is asked for its displays again (#40): each read can cost the wall a refresh.

use wb_core::display_watch::{DisplayWatch, Look};

const WALL: &str = "GSM779465795";

fn there(ids: &[&str]) -> Vec<String> {
    ids.iter()
        .map(|i| format!("{i} usage=2 connected=true"))
        .collect()
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|i| i.to_string()).collect()
}

/// LED1 and LED2 were read at the engine's start.
fn started() -> DisplayWatch {
    let mut w = DisplayWatch::new(Some(WALL.into()));
    w.displays_read(ids(&["LED1", "LED2"]));
    let first = settle(&mut w, &there(&["LED1", "LED2"]));
    assert!(matches!(first, Look::Changed { read: false, .. }));
    w
}

fn settle(w: &mut DisplayWatch, targets: &[String]) -> Look {
    assert_eq!(w.look(targets), Look::Nothing);
    w.look(targets)
}

#[test]
fn what_stays_is_never_read_again() {
    let mut w = started();
    for _ in 0..100 {
        assert_eq!(w.look(&there(&["LED2", "LED1"])), Look::Nothing);
    }
}

#[test]
fn a_new_display_is_read_once_when_it_has_settled() {
    let mut w = started();
    let three = there(&["LED1", "LED2", "LED3"]);
    // A plug comes and goes a few times.
    assert_eq!(w.look(&three), Look::Nothing);
    assert_eq!(w.look(&there(&["LED1", "LED2"])), Look::Nothing);
    let now = vec![
        ("LED1".to_string(), false),
        ("LED2".to_string(), false),
        ("LED3".to_string(), false),
    ];
    assert_eq!(settle(&mut w, &three), Look::Changed { now, read: true });
    // Also when the read did not find it.
    assert_eq!(w.look(&three), Look::Nothing);
    assert_eq!(w.look(&three), Look::Nothing);
}

#[test]
fn a_display_that_goes_or_moves_to_the_desktop_needs_no_read() {
    let mut w = started();
    let desktop = vec![
        "LED1 usage=1 connected=true".to_string(),
        "LED2 usage=2 connected=false".to_string(),
    ];
    let now = vec![("LED1".to_string(), true)];
    assert_eq!(settle(&mut w, &desktop), Look::Changed { now, read: false });
    // LED2 comes back, maybe on another socket.
    match settle(&mut w, &there(&["LED1", "LED2"])) {
        Look::Changed { read: true, .. } => {}
        l => panic!("{l:?}"),
    }
}

#[test]
fn the_joined_wall_going_on_and_off_is_never_read() {
    let mut w = started();
    let wall = format!("{WALL}_0F_07DD_BC");
    let on = there(&["LED1", "LED2", &wall]);
    for t in [&on, &there(&["LED1", "LED2"]), &on] {
        match settle(&mut w, t) {
            Look::Changed { read: false, .. } => {}
            l => panic!("{l:?}"),
        }
    }
    // Where nothing is joined it is a display like any other.
    let mut w = DisplayWatch::new(None);
    assert!(matches!(
        settle(&mut w, &there(&[&wall])),
        Look::Changed { read: true, .. }
    ));
}

#[test]
fn a_display_listed_twice_counts_once() {
    let mut w = DisplayWatch::new(None);
    let twice = [there(&["LED 1"]), there(&["LED 1"]), vec!["?".into()]].concat();
    let now = vec![("LED 1".to_string(), false)];
    assert_eq!(settle(&mut w, &twice), Look::Changed { now, read: true });
}

#[test]
fn a_display_that_the_button_missed_is_found_when_it_is_back() {
    let mut w = started();
    // LED2 restarts just while the user has the displays read, and is back before two looks.
    w.displays_read(ids(&["LED1"]));
    w.look_afresh();
    let both = there(&["LED1", "LED2"]);
    match (w.look(&both), w.look(&both)) {
        (Look::Changed { read: true, .. }, Look::Nothing)
        | (Look::Nothing, Look::Changed { read: true, .. }) => {}
        l => panic!("{l:?}"),
    }
    // Not found again: not asked without end.
    assert_eq!(w.look(&both), Look::Nothing);
}
