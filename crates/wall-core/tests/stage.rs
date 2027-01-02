//! What is on the wall at a moment: scenes come, go and turn into each other.

use std::sync::Arc;
use wall_core::{
    Blend, Colour, Element, Fit, Flip, How, Look, Mask, MaskBy, Move, Of, Place, Said, Scene,
    Shown, Source, Stage, Style, Words, is_alike,
};

fn file(name: &str, file: &str) -> Element {
    Element {
        source: Source::File(file.into()),
        ..colour(name)
    }
}

fn colour(name: &str) -> Element {
    let colour = Source::Colour(Colour([1, 2, 3]));
    Element::new(name, colour, Place::from([0.0, 0.0, 10.0, 10.0]))
}

fn scene(fade: f32, elements: &[Element]) -> Scene {
    Scene {
        name: "A".into(),
        fade,
        order: 0,
        layer: String::new(),
        elements: elements.to_vec(),
    }
}

fn go(stage: &mut Stage, scene: Scene, at: f64) {
    stage.go(scene, &Arc::default(), at);
}

/// Only this is said now.
fn hear(stage: &mut Stage, which: Words, text: &str, at: f64) {
    let mut said = Said::default();
    said.set(which, text);
    stage.hear(&said, at);
}

fn words(name: &str, which: Words) -> Element {
    Element {
        source: Source::Words(which),
        ..colour(name)
    }
}

/// What is seen: the name, the film or the text when it has one, the share, and whether it is added.
fn seen(stage: &Stage, at: f64) -> Vec<(String, f32, bool)> {
    let name = |shown: &Shown| match &shown.laid.element.source {
        Source::File(file) => format!("{}:{file}", shown.laid.element.name),
        Source::Words(_) => format!("{}:{}", shown.laid.element.name, shown.text),
        _ => shown.laid.element.name.clone(),
    };
    (stage.at(at).iter().filter(is_seen))
        .map(|shown| (name(shown), shown.share, shown.adds))
        .collect()
}

/// Of what is there. The rest waits to come, or for the end of a verse.
fn is_seen(shown: &&Shown) -> bool {
    shown.share > 0.0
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
    go(
        &mut stage,
        scene(2.0, &[file("film", "a"), colour("logo")]),
        10.0,
    );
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
    go(&mut stage, scene(0.0, &[file("film", "a")]), 10.0);
    is(&stage, 10.0, &[("film:a", 1.0, false)]);
}

#[test]
fn what_is_the_same_goes_on_and_keeps_its_time() {
    let mut stage = Stage::default();
    go(
        &mut stage,
        scene(1.0, &[file("film", "a"), colour("logo")]),
        0.0,
    );
    go(&mut stage, scene(1.0, &[file("film", "a")]), 5.0);
    is(&stage, 5.5, &[("film:a", 1.0, false), ("logo", 0.5, false)]);
    assert_eq!(stage.at(5.5)[0].since, 0.0);
    is(&stage, 6.0, &[("film:a", 1.0, false)]);
    // In the middle of its coming too: it does not begin again.
    let mut stage = Stage::default();
    go(&mut stage, scene(2.0, &[file("film", "a")]), 0.0);
    go(&mut stage, scene(2.0, &[file("film", "a")]), 1.0);
    is(&stage, 1.0, &[("film:a", 0.5, false)]);
    is(&stage, 1.5, &[("film:a", 0.75, false)]);
}

#[test]
fn one_film_turns_into_another_without_a_dark_middle() {
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[file("film", "a")]), 0.0);
    go(&mut stage, scene(2.0, &[file("film", "b")]), 10.0);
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
    moved.place.as_mut().unwrap().left = 5.0;
    dark.paint.brightness = 0.5;
    for other in [moved, dark] {
        let mut stage = Stage::default();
        go(&mut stage, scene(1.0, &[file("film", "a")]), 0.0);
        go(&mut stage, scene(1.0, std::slice::from_ref(&other)), 5.0);
        is(
            &stage,
            5.25,
            &[("film:a", 0.75, false), ("film:a", 0.25, true)],
        );
        assert_eq!(stage.at(5.25)[1].laid.element, other);
    }
}

/// Only how long it takes, or whether people prepare it, changes nothing that is seen.
#[test]
fn what_is_not_seen_makes_no_difference() {
    let mut other = file("film", "a");
    (other.fade, other.prepared, other.gives_way) = (Some(3.0), true, true);
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[file("film", "a")]), 0.0);
    go(&mut stage, scene(1.0, &[other]), 5.0);
    is(&stage, 5.25, &[("film:a", 1.0, false)]);
    hear(&mut stage, Words::Verse, "Pokoj", 6.0);
    is(&stage, 9.0, &[]);
}

#[test]
fn a_third_scene_in_the_middle_of_a_change_begins_where_things_are() {
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[file("film", "a")]), 0.0);
    go(&mut stage, scene(1.0, &[file("film", "b")]), 10.0);
    go(&mut stage, scene(1.0, &[file("film", "c")]), 10.5);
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
    go(&mut stage, scene(1.0, &[file("film", "a")]), 0.0);
    go(&mut stage, scene(1.0, &[file("film", "b")]), 10.0);
    go(&mut stage, scene(1.0, &[file("film", "a")]), 10.25);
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
    go(&mut stage, scene(1.0, &[slow.clone(), colour("logo")]), 0.0);
    is(
        &stage,
        1.0,
        &[("film:a", 0.25, false), ("logo", 1.0, false)],
    );
    // What only goes takes the time of the scene that comes, when it has none of its own.
    go(&mut stage, scene(2.0, &[]), 10.0);
    is(
        &stage,
        11.0,
        &[("film:a", 0.75, false), ("logo", 0.5, false)],
    );
    is(&stage, 12.0, &[("film:a", 0.5, false)]);
    // What turns into something else takes the time of what comes.
    let mut stage = Stage::default();
    go(&mut stage, scene(0.0, &[file("film", "b")]), 0.0);
    go(&mut stage, scene(1.0, &[slow]), 10.0);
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
    go(&mut stage, of(["film", "dark", "logo"]), 0.0);
    go(
        &mut stage,
        scene(1.0, &["film", "title", "logo"].map(colour)),
        10.0,
    );
    let names: Vec<_> = seen(&stage, 10.5)
        .into_iter()
        .map(|(name, ..)| name)
        .collect();
    assert_eq!(names, ["film", "dark", "title", "logo"]);
    // The new scene has another order: it counts, and what goes lies behind what followed it.
    go(&mut stage, scene(1.0, &["logo", "title"].map(colour)), 20.0);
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
    go(&mut stage, scene(2.0, &[colour("film"), title]), 0.0);
    hear(&mut stage, Words::Verse, "Pokoj", 10.0);
    is(
        &stage,
        10.25,
        &[("film", 1.0, false), ("title", 0.5, false)],
    );
    is(&stage, 10.5, &[("film", 1.0, false)]);
    // The same again changes nothing.
    hear(&mut stage, Words::Verse, "Pokoj", 11.0);
    is(&stage, 11.1, &[("film", 1.0, false)]);
    // The verse needs half a second to go, and the title is not seen through it: so does Presenter.
    hear(&mut stage, Words::Verse, "", 20.0);
    is(&stage, 20.5, &[("film", 1.0, false)]);
    is(
        &stage,
        20.75,
        &[("film", 1.0, false), ("title", 0.5, false)],
    );
    is(&stage, 21.0, &[("film", 1.0, false), ("title", 1.0, false)]);
    // Turned round in the middle.
    hear(&mut stage, Words::Verse, "Pokoj", 30.0);
    hear(&mut stage, Words::Verse, "", 30.25);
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
    hear(&mut stage, Words::Verse, "Pokoj", 0.0);
    go(&mut stage, scene(1.0, &[title]), 10.0);
    for at in [10.0, 10.5, 12.0] {
        is(&stage, at, &[]);
    }
    hear(&mut stage, Words::Verse, "", 20.0);
    is(&stage, 21.5, &[("title", 1.0, false)]);
}

#[test]
fn a_scene_lacks_what_is_not_there_just_like_it() {
    let mut stage = Stage::default();
    go(
        &mut stage,
        scene(1.0, &[file("film", "a"), colour("logo")]),
        0.0,
    );
    let mut moved = colour("logo");
    moved.place.as_mut().unwrap().top = 1.0;
    let next = scene(1.0, &[file("film", "a"), file("other", "a"), moved]);
    let lacks: Vec<_> = stage
        .lacks(&next, &Look::default(), 0.5)
        .iter()
        .map(|one| one.element.name.clone())
        .collect();
    assert_eq!(lacks, ["other", "logo"]);
}

#[test]
fn a_changed_look_waits_for_the_next_scene_and_then_fades_in() {
    let style = |size: f32| Style {
        font: "a.ttf".into(),
        size,
        colour: Colour([255; 3]),
        outline: None,
        shadow: None,
        across: Default::default(),
        down: Default::default(),
        line: 1.2,
        spacing: 0.0,
        capitals: false,
        firm: false,
    };
    let look = |seam, size, other| {
        let styles = [
            ("nadpis".into(), style(size)),
            ("verš".into(), style(other)),
        ];
        Arc::new(Look {
            seam,
            styles: styles.into(),
        })
    };
    let title = Element {
        source: Source::Text("Pokoj".into()),
        style: Some("nadpis".into()),
        ..colour("title")
    };
    let under = Element {
        style: title.style.clone(),
        ..colour("under")
    };
    let both = scene(1.0, &[under, title]);
    let mut stage = Stage::default();
    stage.go(both.clone(), &look(0.0, 90.0, 50.0), 0.0);
    // A change of a style that is not here is none, and a colour has no letters.
    let same = look(0.0, 90.0, 60.0);
    assert!(stage.lacks(&both, &same, 5.0).is_empty());
    stage.go(both.clone(), &same, 5.0);
    is(&stage, 5.5, &[("under", 1.0, false), ("title", 1.0, false)]);
    for (at, new) in [
        (10.0, look(0.0, 80.0, 60.0)),
        (20.0, look(12.0, 80.0, 60.0)),
    ] {
        let names: Vec<_> = (stage.lacks(&both, &new, at).iter())
            .map(|one| one.element.name.clone())
            .collect();
        assert_eq!(names, ["title"]);
        let before = stage.at(at)[1].look.clone();
        stage.go(both.clone(), &new, at);
        let shown = stage.at(at + 0.25);
        let shares: Vec<_> = shown.iter().map(|one| (one.share, one.adds)).collect();
        assert_eq!(shares, [(1.0, false), (0.75, false), (0.25, true)]);
        assert_eq!((shown[1].look, shown[2].look), (&before, &*new));
    }
}

#[test]
fn words_come_with_their_scene_and_turn_into_the_next_ones() {
    let mut stage = Stage::default();
    hear(&mut stage, Words::Line, " Prvý\n", 0.0);
    let mut line = words("line", Words::Line);
    line.change = Some(2.0);
    go(&mut stage, scene(2.0, &[line]), 10.0);
    is(&stage, 11.0, &[("line:Prvý", 0.5, false)]);
    // Also while the scene is still coming.
    hear(&mut stage, Words::Line, "Druhý", 11.0);
    is(
        &stage,
        11.5,
        &[
            ("line:Prvý", 0.75 * 0.75, false),
            ("line:Druhý", 0.75 * 0.25, true),
        ],
    );
    is(&stage, 13.0, &[("line:Druhý", 1.0, false)]);
    // The same again is no change.
    hear(&mut stage, Words::Line, "Druhý", 20.0);
    is(&stage, 20.5, &[("line:Druhý", 1.0, false)]);
    // What another program does not say any more only goes.
    hear(&mut stage, Words::Line, "", 30.0);
    is(&stage, 30.5, &[("line:Druhý", 0.75, false)]);
    is(&stage, 32.0, &[]);
    hear(&mut stage, Words::Line, "Tretí", 40.0);
    is(&stage, 40.5, &[("line:Tretí", 0.25, false)]);
}

#[test]
fn words_that_change_in_the_middle_of_a_change_begin_where_they_are() {
    let mut line = words("line", Words::Line);
    line.change = Some(1.0);
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[line]), 0.0);
    is(&stage, 5.0, &[]);
    hear(&mut stage, Words::Line, "a", 10.0);
    hear(&mut stage, Words::Line, "b", 10.5);
    hear(&mut stage, Words::Line, "c", 11.0);
    let now = [("line:a", 0.25, false), ("line:b", 0.5, true)];
    is(&stage, 11.0, &now);
    // The one before comes back while it is still going: there is only one of it.
    hear(&mut stage, Words::Line, "b", 11.5);
    is(
        &stage,
        11.5,
        &[("line:b", 0.25, false), ("line:c", 0.5, true)],
    );
    is(&stage, 12.5, &[("line:b", 1.0, false)]);
}

/// As a layer of Arena: it has its time for what comes into it and for what leaves it.
#[test]
fn what_has_a_time_of_its_own_goes_in_it_too() {
    let mut quick = colour("quick");
    quick.fade = Some(0.5);
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[quick, colour("slow")]), 0.0);
    go(&mut stage, scene(4.0, &[]), 10.0);
    let both = [("quick", 0.5, false), ("slow", 0.9375, false)];
    is(&stage, 10.25, &both);
    is(&stage, 10.5, &[("slow", 0.875, false)]);
    is(&stage, 14.0, &[]);
}

/// As SongPlayer writes them in Arena: a line stands there at once, however slowly its scene came.
#[test]
fn a_line_of_a_song_changes_at_once_and_its_title_in_a_second() {
    let mut stage = Stage::default();
    let both = [words("line", Words::LineSk), words("title", Words::Title)];
    go(&mut stage, scene(3.0, &both), 0.0);
    hear(&mut stage, Words::LineSk, "Prvý", 10.0);
    is(&stage, 10.0, &[("line:Prvý", 1.0, false)]);
    hear(&mut stage, Words::LineSk, "Druhý", 11.0);
    is(&stage, 11.0, &[("line:Druhý", 1.0, false)]);
    hear(&mut stage, Words::LineSk, "", 12.0);
    is(&stage, 12.0, &[]);
    hear(&mut stage, Words::Title, "Pieseň", 20.0);
    is(&stage, 20.5, &[("title:Pieseň", 0.5, false)]);
    is(&stage, 21.0, &[("title:Pieseň", 1.0, false)]);
    hear(&mut stage, Words::Title, "", 30.0);
    is(&stage, 30.5, &[("title:Pieseň", 0.5, false)]);
    is(&stage, 31.0, &[]);
}

#[test]
fn a_clock_changes_at_once() {
    let mut stage = Stage::default();
    go(
        &mut stage,
        scene(2.0, &[words("clock", Words::Countdown)]),
        0.0,
    );
    hear(&mut stage, Words::Countdown, "01:00", 10.0);
    is(&stage, 10.0, &[("clock:01:00", 1.0, false)]);
    hear(&mut stage, Words::Countdown, "59", 11.0);
    is(&stage, 11.0, &[("clock:59", 1.0, false)]);
    hear(&mut stage, Words::Countdown, "", 12.0);
    is(&stage, 12.0, &[]);
}

#[test]
fn the_same_words_go_on_through_a_change_of_the_scene() {
    let line = words("line", Words::Line);
    let mut stage = Stage::default();
    hear(&mut stage, Words::Line, "a", 0.0);
    go(&mut stage, scene(1.0, std::slice::from_ref(&line)), 0.0);
    go(&mut stage, scene(1.0, std::slice::from_ref(&line)), 10.0);
    is(&stage, 10.5, &[("line:a", 1.0, false)]);
    // In another place they are something else, and both follow what is said.
    let mut moved = line.clone();
    moved.place.as_mut().unwrap().top = 5.0;
    go(&mut stage, scene(1.0, std::slice::from_ref(&moved)), 20.0);
    let names: Vec<_> = stage.listeners().map(|(one, _)| one.place.top).collect();
    assert_eq!(names, [5.0]);
    is(
        &stage,
        20.25,
        &[("line:a", 0.75, false), ("line:a", 0.25, true)],
    );
}

fn swelling(mut element: Element, fade: f32) -> Element {
    (element.fade, element.swells) = (Some(fade), true);
    element
}

/// The name, the share and the size of what is seen.
fn sizes(stage: &Stage, at: f64) -> Vec<(String, f32, f32)> {
    let round = |number: f32| (number * 1000.0).round() / 1000.0;
    let shown = stage.at(at);
    let shown = shown.iter().filter(is_seen).zip(seen(stage, at));
    shown
        .map(|(one, (name, share, _))| (name, round(share), round(one.size)))
        .collect()
}

/// As the logo and the texts do in Arena: the old one goes and grows, then the new one comes and shrinks
/// to its size. Two texts are never mixed.
#[test]
fn what_swells_waits_until_the_one_before_it_has_gone() {
    let mut stage = Stage::default();
    go(
        &mut stage,
        scene(0.0, &[swelling(file("text", "a"), 0.0)]),
        0.0,
    );
    assert_eq!(sizes(&stage, 1.0), [("text:a".into(), 1.0, 1.0)]);
    go(
        &mut stage,
        scene(1.0, &[swelling(file("text", "b"), 10.0)]),
        10.0,
    );
    for (at, wanted) in [
        (10.0, vec![("text:a".into(), 1.0, 1.0)]),
        (12.0, vec![("text:a".into(), 0.5, 1.05)]),
        (14.0, vec![]),
        (15.0, vec![]),
        (17.5, vec![("text:b".into(), 0.5, 1.05)]),
        (20.0, vec![("text:b".into(), 1.0, 1.0)]),
    ] {
        assert_eq!(sizes(&stage, at), wanted, "{at}");
    }
    // A scene without it: it goes in its own time, not in that of the scene.
    go(&mut stage, scene(1.0, &[]), 30.0);
    assert_eq!(sizes(&stage, 32.0), [("text:b".into(), 0.5, 1.05)]);
    assert_eq!(sizes(&stage, 34.0), []);
}

#[test]
fn what_swells_and_is_wanted_again_comes_back_at_once() {
    let logo = || scene(1.0, &[swelling(colour("logo"), 10.0)]);
    let mut stage = Stage::default();
    go(&mut stage, logo(), 0.0);
    go(&mut stage, scene(1.0, &[]), 20.0);
    go(&mut stage, logo(), 22.0);
    assert_eq!(sizes(&stage, 22.0), [("logo".into(), 0.5, 1.05)]);
    assert_eq!(sizes(&stage, 24.5), [("logo".into(), 0.75, 1.013)]);
    assert_eq!(sizes(&stage, 27.0), [("logo".into(), 1.0, 1.0)]);
    // It is the same one: it goes on, and does not swell.
    go(&mut stage, logo(), 40.0);
    assert_eq!(sizes(&stage, 41.0), [("logo".into(), 1.0, 1.0)]);
}

/// A verse hides it, and the name of the sermon does not swell for that.
#[test]
fn who_gives_way_stays_as_large_as_it_is() {
    let mut title = swelling(colour("title"), 1.0);
    title.gives_way = true;
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[title]), 0.0);
    hear(&mut stage, Words::Verse, "Ján", 10.0);
    assert_eq!(sizes(&stage, 10.5), [("title".into(), 0.5, 1.0)]);
}

/// A key that is pressed again in the middle of the change does not make the wall brighter.
#[test]
fn a_scene_that_is_asked_for_again_while_it_comes_goes_on_coming() {
    let plain = |file_name| scene(1.0, &[file("film", file_name)]);
    let mut stage = Stage::default();
    go(&mut stage, plain("a"), 0.0);
    go(&mut stage, plain("b"), 10.0);
    go(&mut stage, plain("b"), 10.25);
    let half = [("film:a", 0.5, false), ("film:b", 0.5, true)];
    is(&stage, 10.5, &half);
    is(&stage, 11.0, &[("film:b", 1.0, false)]);
    // A third one in the middle: both that are there make room for it evenly.
    go(&mut stage, plain("c"), 20.0);
    go(&mut stage, plain("d"), 20.5);
    let three = [
        ("film:b", 0.25, false),
        ("film:c", 0.25, true),
        ("film:d", 0.5, true),
    ];
    is(&stage, 21.0, &three);

    let swells = |file_name| scene(1.0, &[swelling(file("text", file_name), 10.0)]);
    let mut stage = Stage::default();
    go(&mut stage, swells("a"), 0.0);
    go(&mut stage, swells("b"), 20.0);
    go(&mut stage, swells("b"), 22.0);
    assert_eq!(sizes(&stage, 23.0), [("text:a".into(), 0.25, 1.113)]);
    assert_eq!(sizes(&stage, 24.5), []);
    assert_eq!(sizes(&stage, 27.5), [("text:b".into(), 0.5, 1.05)]);
}

/// By a mistake in a file. It is told, and shown all the same.
#[test]
fn two_of_one_name_do_not_grow_with_every_press() {
    let twins = || scene(1.0, &[file("film", "a"), file("film", "b")]);
    let mut stage = Stage::default();
    for press in 0..4 {
        let at = f64::from(press) * 10.0;
        go(&mut stage, twins(), at);
        let both = [("film:a", 1.0, false), ("film:b", 1.0, true)];
        is(&stage, at + 5.0, &both);
    }
}

/// Half a text through half of another one cannot be read, so it is enough that one of them swells.
#[test]
fn one_that_swells_and_one_that_does_not_are_never_mixed() {
    let plain = || scene(1.0, &[file("text", "plain")]);
    let swells = || scene(1.0, &[swelling(file("text", "swells"), 1.0)]);
    let mut stage = Stage::default();
    go(&mut stage, plain(), 0.0);
    go(&mut stage, swells(), 10.0);
    assert_eq!(sizes(&stage, 10.2), [("text:plain".into(), 0.5, 1.0)]);
    assert_eq!(sizes(&stage, 10.45), []);
    assert_eq!(sizes(&stage, 10.75), [("text:swells".into(), 0.5, 1.05)]);
    go(&mut stage, plain(), 20.0);
    assert_eq!(sizes(&stage, 20.2), [("text:swells".into(), 0.5, 1.05)]);
    assert_eq!(sizes(&stage, 20.45), []);
    assert_eq!(sizes(&stage, 20.75), [("text:plain".into(), 0.5, 1.0)]);
}

/// A layer of Arena whose opacity follows the phase of its change, with nothing in the middle of it.
#[test]
fn what_comes_by_turns_waits_until_the_one_before_it_has_gone() {
    let by_turns = |name| {
        let mut text = file("text", name);
        (text.fade, text.by_turns) = (Some(1.0), true);
        scene(3.0, &[text])
    };
    let mut stage = Stage::default();
    go(&mut stage, by_turns("a"), 0.0);
    is(&stage, 0.5, &[]);
    is(&stage, 0.75, &[("text:a", 0.5, false)]);
    go(&mut stage, by_turns("b"), 10.0);
    assert_eq!(sizes(&stage, 10.25), [("text:a".into(), 0.5, 1.0)]);
    is(&stage, 10.5, &[]);
    assert_eq!(sizes(&stage, 10.75), [("text:b".into(), 0.5, 1.0)]);
    is(&stage, 11.0, &[("text:b", 1.0, false)]);
    // Nothing comes, and it goes as fast all the same.
    go(&mut stage, scene(3.0, &[]), 20.0);
    is(&stage, 20.25, &[("text:b", 0.5, false)]);
    is(&stage, 20.5, &[]);
}

/// Measured in Arena (#77): two verses are never seen through each other.
#[test]
fn a_verse_goes_before_the_next_one_comes() {
    let mut verse = words("verse", Words::Verse);
    (verse.fade, verse.by_turns) = (Some(0.5), true);
    let mut stage = Stage::default();
    go(&mut stage, scene(0.5, &[verse]), 0.0);
    hear(&mut stage, Words::Verse, "Prvý", 10.0);
    is(&stage, 10.25, &[]);
    is(&stage, 10.375, &[("verse:Prvý", 0.5, false)]);
    hear(&mut stage, Words::Verse, "Druhý", 20.0);
    is(&stage, 20.125, &[("verse:Prvý", 0.5, false)]);
    is(&stage, 20.25, &[]);
    is(&stage, 20.375, &[("verse:Druhý", 0.5, false)]);
    is(&stage, 20.5, &[("verse:Druhý", 1.0, false)]);
    // Who is still seen has nobody to wait for.
    hear(&mut stage, Words::Verse, "Tretí", 30.0);
    hear(&mut stage, Words::Verse, "Druhý", 30.125);
    is(&stage, 30.25, &[("verse:Druhý", 0.75, false)]);
    // Nobody comes after it, so it has the whole time.
    hear(&mut stage, Words::Verse, "", 40.0);
    is(&stage, 40.25, &[("verse:Druhý", 0.5, false)]);
    is(&stage, 40.5, &[]);
}

/// Who draws has to keep its film and its letters, or they are not there when it comes.
#[test]
fn what_waits_is_there_with_no_share() {
    let shares = |stage: &Stage, at| -> Vec<_> {
        let shown = stage.at(at);
        let shares = shown
            .iter()
            .map(|one| (one.laid.element.name.clone(), one.share));
        shares.collect()
    };
    let mut title = swelling(colour("title"), 1.0);
    title.gives_way = true;
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[title]), 0.0);
    assert_eq!(shares(&stage, 0.25), [("title".into(), 0.0)]);
    assert_eq!(shares(&stage, 2.0), [("title".into(), 1.0)]);
    hear(&mut stage, Words::Verse, "Ján", 10.0);
    assert_eq!(shares(&stage, 15.0), [("title".into(), 0.0)]);
    // What goes waits for nothing.
    go(&mut stage, scene(1.0, &[]), 20.0);
    assert_eq!(shares(&stage, 25.0), []);
}

/// Nobody has kept its film.
#[test]
fn a_scene_lacks_what_has_gone() {
    let first = scene(1.0, &[file("film", "a")]);
    let mut stage = Stage::default();
    go(&mut stage, first.clone(), 0.0);
    go(&mut stage, scene(1.0, &[]), 10.0);
    let lacks = |at| stage.lacks(&first, &Look::default(), at).len();
    assert_eq!((lacks(10.5), lacks(11.0)), (0, 1));
}

/// What lies otherwise on what is under it, is mirrored or has another mask is no longer the same.
#[test]
fn another_way_to_mix_comes_as_a_change_and_the_film_goes_on() {
    let plain = file("film", "a.mov");
    let mask = |file: &str| Mask {
        file: file.into(),
        fit: Fit::Cover,
        by: MaskBy::Light,
        inverted: false,
    };
    let of = |how: &dyn Fn(&mut Element)| {
        let mut one = plain.clone();
        how(&mut one);
        one
    };
    for next in [
        of(&|one| one.blend = Blend::Add),
        of(&|one| one.flip = Flip::Down),
        of(&|one| one.mask = Some(mask("m.png"))),
    ] {
        assert!(
            !is_alike(&plain, &Look::default(), &next, &Look::default()),
            "{next:?}"
        );
        assert!(is_alike(&next, &Look::default(), &next, &Look::default()));
        let mut stage = Stage::default();
        go(&mut stage, scene(1.0, std::slice::from_ref(&plain)), 5.0);
        go(&mut stage, scene(1.0, &[next]), 10.0);
        let seen = stage.at(10.5);
        assert_eq!(seen.len(), 2);
        assert!(seen.iter().all(|one| one.since == 5.0), "{seen:?}");
    }
}

/// At another speed it would jump to another place of it.
#[test]
fn a_film_that_plays_in_another_way_begins_anew() {
    let plain = file("film", "a.mov");
    let mut slow = plain.clone();
    slow.play.speed = 0.5;
    let look = Look::default();
    assert!(!is_alike(&plain, &look, &slow, &look));
    let mut stage = Stage::default();
    go(&mut stage, scene(1.0, &[plain]), 5.0);
    go(&mut stage, scene(1.0, std::slice::from_ref(&slow)), 10.0);
    let since = |stage: &Stage, at| -> Vec<f64> {
        let all = stage.at(at);
        all.iter().map(|one| one.since).collect()
    };
    assert_eq!(since(&stage, 10.5), [5.0, 10.0]);
    // And goes on when it plays the same way, in another place.
    slow.flip = Flip::Down;
    go(&mut stage, scene(1.0, &[slow]), 20.0);
    assert_eq!(since(&stage, 20.5), [10.0, 10.0]);
}

fn moving(of: Of, [from, to]: [f32; 2]) -> Move {
    Move {
        of,
        from,
        to,
        time: 10.0,
        how: How::Once,
        smooth: false,
        path: Vec::new(),
    }
}

#[test]
fn what_moves_does_it_since_it_came() {
    let mut stage = Stage::default();
    let mut logo = colour("logo");
    logo.swells = true;
    logo.moves = vec![
        moving(Of::Share, [0.0, 1.0]),
        moving(Of::Size, [1.0, 2.0]),
        moving(Of::Right, [0.0, 100.0]),
    ];
    go(&mut stage, scene(0.0, &[logo.clone()]), 20.0);
    let is = |stage: &Stage, at: f64, share: f32, size: f32, right: f32| {
        let all = stage.at(at);
        let place = Place::from([0.0, 0.0, 1.0, 1.0]);
        let left = all[0].moved.place(&place).left;
        assert_eq!(
            (all.len(), all[0].share, all[0].size, left),
            (1, share, size, right)
        );
    };
    is(&stage, 20.0, 0.0, 1.0, 0.0);
    is(&stage, 25.0, 0.5, 1.5, 50.0);
    // The same one in the next scene goes on.
    go(&mut stage, scene(0.0, &[logo.clone(), colour("b")]), 26.0);
    assert_eq!(stage.at(27.0)[0].share, 0.7);
    // Its own fader and its share in a change come to it.
    stage.fade("logo", 0.5, 0.0, 28.0);
    assert_eq!(stage.at(30.0)[0].share, 0.5);
    // One that moves in another way is another one, and begins anew.
    logo.moves.remove(0);
    go(&mut stage, scene(0.0, &[logo]), 40.0);
    is(&stage, 45.0, 1.0, 1.5, 50.0);
}
