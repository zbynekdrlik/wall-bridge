//! What is on the wall at a moment: scenes come, go and turn into each other.

use wall_core::{Colour, Element, Paint, Place, Scene, Source, Stage};

fn file(name: &str, file: &str) -> Element {
    Element {
        source: Source::File(file.into()),
        ..colour(name)
    }
}

fn colour(name: &str) -> Element {
    Element {
        name: name.into(),
        source: Source::Colour(Colour([1, 2, 3])),
        place: Place {
            left: 0.0,
            top: 0.0,
            width: 10.0,
            height: 10.0,
            turn: 0.0,
        },
        fit: Default::default(),
        style: None,
        paint: Paint::default(),
        prepared: false,
        gives_way: false,
        fade: None,
    }
}

fn scene(fade: f32, elements: &[Element]) -> Scene {
    Scene {
        name: "A".into(),
        fade,
        order: 0,
        elements: elements.to_vec(),
    }
}

/// What is seen: the name, the film when it is one, the share, and whether it is added.
fn seen(stage: &Stage, at: f64) -> Vec<(String, f32, bool)> {
    let name = |element: &Element| match &element.source {
        Source::File(file) => format!("{}:{file}", element.name),
        _ => element.name.clone(),
    };
    (stage.at(at).iter())
        .map(|shown| (name(shown.element), shown.share, shown.adds))
        .collect()
}

fn is(stage: &Stage, at: f64, wanted: &[(&str, f32, bool)]) {
    let found = seen(stage, at);
    let same = found.len() == wanted.len()
        && found.iter().zip(wanted).all(|(found, wanted)| {
            found.0 == wanted.0 && (found.1 - wanted.1).abs() < 1e-4 && found.2 == wanted.2
        });
    assert!(same, "at {at}: {found:?} and not {wanted:?}");
}

#[test]
fn nothing_is_there_before_the_first_scene() {
    is(&Stage::default(), 5.0, &[]);
}

#[test]
fn the_first_scene_comes_out_of_nothing() {
    let mut stage = Stage::default();
    stage.go(scene(2.0, &[file("film", "a"), colour("logo")]), 10.0);
    is(&stage, 10.0, &[]);
    is(
        &stage,
        10.5,
        &[("film:a", 0.25, false), ("logo", 0.25, false)],
    );
    is(
        &stage,
        12.0,
        &[("film:a", 1.0, false), ("logo", 1.0, false)],
    );
    is(
        &stage,
        99.0,
        &[("film:a", 1.0, false), ("logo", 1.0, false)],
    );
}

#[test]
fn a_scene_can_be_there_at_once() {
    let mut stage = Stage::default();
    stage.go(scene(0.0, &[file("film", "a")]), 10.0);
    is(&stage, 10.0, &[("film:a", 1.0, false)]);
}

#[test]
fn what_is_the_same_goes_on_and_keeps_its_time() {
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a"), colour("logo")]), 0.0);
    stage.go(scene(1.0, &[file("film", "a")]), 5.0);
    is(&stage, 5.5, &[("film:a", 1.0, false), ("logo", 0.5, false)]);
    assert_eq!(stage.at(5.5)[0].since, 0.0);
    is(&stage, 6.0, &[("film:a", 1.0, false)]);
    // In the middle of its coming too: it does not begin again.
    let mut stage = Stage::default();
    stage.go(scene(2.0, &[file("film", "a")]), 0.0);
    stage.go(scene(2.0, &[file("film", "a")]), 1.0);
    is(&stage, 1.0, &[("film:a", 0.5, false)]);
    is(&stage, 1.5, &[("film:a", 0.75, false)]);
}

#[test]
fn one_film_turns_into_another_without_a_dark_middle() {
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a")]), 0.0);
    stage.go(scene(2.0, &[file("film", "b")]), 10.0);
    is(&stage, 10.0, &[("film:a", 1.0, false)]);
    is(
        &stage,
        10.5,
        &[("film:a", 0.75, false), ("film:b", 0.25, true)],
    );
    is(
        &stage,
        11.5,
        &[("film:a", 0.25, false), ("film:b", 0.75, true)],
    );
    is(&stage, 12.0, &[("film:b", 1.0, false)]);
    assert_eq!(stage.at(12.0)[0].since, 10.0);
}

#[test]
fn another_place_or_another_look_is_something_else() {
    let (mut moved, mut dark) = (file("film", "a"), file("film", "a"));
    moved.place.left = 5.0;
    dark.paint.brightness = 0.5;
    for other in [moved, dark] {
        let mut stage = Stage::default();
        stage.go(scene(1.0, &[file("film", "a")]), 0.0);
        stage.go(scene(1.0, std::slice::from_ref(&other)), 5.0);
        is(
            &stage,
            5.25,
            &[("film:a", 0.75, false), ("film:a", 0.25, true)],
        );
        assert_eq!(stage.at(5.25)[1].element, &other);
    }
}

/// Only how long it takes, or whether people prepare it, changes nothing that is seen.
#[test]
fn what_is_not_seen_makes_no_difference() {
    let mut other = file("film", "a");
    (other.fade, other.prepared, other.gives_way) = (Some(3.0), true, true);
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a")]), 0.0);
    stage.go(scene(1.0, &[other]), 5.0);
    is(&stage, 5.25, &[("film:a", 1.0, false)]);
    stage.cover(true, 6.0);
    is(&stage, 9.0, &[]);
}

#[test]
fn a_third_scene_in_the_middle_of_a_change_begins_where_things_are() {
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a")]), 0.0);
    stage.go(scene(1.0, &[file("film", "b")]), 10.0);
    stage.go(scene(1.0, &[file("film", "c")]), 10.5);
    let now = [("film:a", 0.5, false), ("film:b", 0.5, true)];
    is(&stage, 10.5, &now);
    let later = [
        ("film:a", 0.25, false),
        ("film:b", 0.25, true),
        ("film:c", 0.5, true),
    ];
    is(&stage, 11.0, &later);
    is(&stage, 11.5, &[("film:c", 1.0, false)]);
}

/// The scene before the last one comes back while it is still going.
#[test]
fn a_change_can_be_turned_round() {
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a")]), 0.0);
    stage.go(scene(1.0, &[file("film", "b")]), 10.0);
    stage.go(scene(1.0, &[file("film", "a")]), 10.25);
    is(
        &stage,
        10.25,
        &[("film:a", 0.75, false), ("film:b", 0.25, true)],
    );
    is(
        &stage,
        10.75,
        &[("film:a", 0.875, false), ("film:b", 0.125, true)],
    );
    is(&stage, 11.25, &[("film:a", 1.0, false)]);
    assert_eq!(stage.at(11.25)[0].since, 0.0);
}

#[test]
fn each_element_takes_its_own_time() {
    let mut slow = file("film", "a");
    slow.fade = Some(4.0);
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[slow.clone(), colour("logo")]), 0.0);
    is(
        &stage,
        1.0,
        &[("film:a", 0.25, false), ("logo", 1.0, false)],
    );
    // What only goes takes the time of the scene that comes.
    stage.go(scene(2.0, &[]), 10.0);
    is(
        &stage,
        11.0,
        &[("film:a", 0.5, false), ("logo", 0.5, false)],
    );
    is(&stage, 12.0, &[]);
    // What turns into something else takes the time of what comes.
    let mut stage = Stage::default();
    stage.go(scene(0.0, &[file("film", "b")]), 0.0);
    stage.go(scene(1.0, &[slow]), 10.0);
    is(
        &stage,
        11.0,
        &[("film:b", 0.75, false), ("film:a", 0.25, true)],
    );
}

#[test]
fn what_goes_stays_between_its_neighbours() {
    let of = |names: [&str; 3]| scene(1.0, &names.map(colour));
    let mut stage = Stage::default();
    stage.go(of(["film", "dark", "logo"]), 0.0);
    stage.go(scene(1.0, &["film", "title", "logo"].map(colour)), 10.0);
    let names: Vec<_> = seen(&stage, 10.5)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(names, ["film", "dark", "title", "logo"]);
    // The new scene has another order: it counts, and what goes lies behind what followed it.
    stage.go(scene(1.0, &["logo", "title"].map(colour)), 20.0);
    let names: Vec<_> = seen(&stage, 20.5)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(names, ["film", "logo", "title"]);
}

#[test]
fn who_gives_way_goes_for_a_verse_and_comes_back() {
    let mut title = colour("title");
    title.gives_way = true;
    title.fade = Some(0.5);
    let mut stage = Stage::default();
    stage.go(scene(2.0, &[colour("film"), title]), 0.0);
    stage.cover(true, 10.0);
    is(
        &stage,
        10.25,
        &[("film", 1.0, false), ("title", 0.5, false)],
    );
    is(&stage, 10.5, &[("film", 1.0, false)]);
    // The same again changes nothing.
    stage.cover(true, 11.0);
    is(&stage, 11.1, &[("film", 1.0, false)]);
    stage.cover(false, 20.0);
    is(
        &stage,
        20.25,
        &[("film", 1.0, false), ("title", 0.5, false)],
    );
    is(&stage, 20.5, &[("film", 1.0, false), ("title", 1.0, false)]);
    // Turned round in the middle.
    stage.cover(true, 30.0);
    stage.cover(false, 30.25);
    is(
        &stage,
        30.25,
        &[("film", 1.0, false), ("title", 0.5, false)],
    );
    is(&stage, 30.5, &[("film", 1.0, false), ("title", 1.0, false)]);
}

#[test]
fn a_scene_that_comes_under_a_verse_has_given_way_already() {
    let mut title = colour("title");
    title.gives_way = true;
    let mut stage = Stage::default();
    stage.cover(true, 0.0);
    stage.go(scene(1.0, &[title]), 10.0);
    for at in [10.0, 10.5, 12.0] {
        is(&stage, at, &[]);
    }
    stage.cover(false, 20.0);
    is(&stage, 21.0, &[("title", 1.0, false)]);
}

#[test]
fn a_scene_lacks_what_is_not_there_just_like_it() {
    let mut stage = Stage::default();
    stage.go(scene(1.0, &[file("film", "a"), colour("logo")]), 0.0);
    let mut moved = colour("logo");
    moved.place.top = 1.0;
    let next = scene(1.0, &[file("film", "a"), file("other", "a"), moved]);
    let lacks: Vec<_> = stage.lacks(&next).iter().map(|one| &*one.name).collect();
    assert_eq!(lacks, ["other", "logo"]);
}
