//! Ways to lie on a stage by name, and the photo behind its panels.

use std::sync::Arc;
use wall_core::{Backdrop, Flip, Laid, Layout, Look, Place, Scene, Source, Stage, Unfit, Wrong};

/// Two wings far from the middle.
const STAGE: &str = r#"
size = [2000, 500]
output = [
    { name = "led", size = [1000, 200] },
    { name = "prehľad", size = [1000, 300], overview = true },
]

[[panel]]
name = "ľavé"
place = [0, 100, 300, 200]
to = [{ output = "led", at = [0, 0, 300, 200] }]

[[panel]]
name = "stred"
place = [800, 50, 400, 200]
to = [{ output = "led", at = [300, 0, 400, 200] }]

[[panel]]
name = "pravé"
place = [1700, 100, 300, 200]
to = [{ output = "led", at = [700, 0, 300, 200] }]

[groups]
"krídla" = ["ľavé", "pravé"]

[[arrangement]]
name = "dvakrát"
part = [{ on = ["ľavé"] }, { on = ["pravé"], place = [1600, 0, 500, 500], turn = 5 }]

[[arrangement]]
name = "okolo"
part = [{ on = ["krídla"] }]

[[arrangement]]
name = "všetko"
part = [{}]
"#;

fn layout() -> Layout {
    toml::from_str(STAGE).unwrap()
}

fn scene(element: &str) -> Scene {
    let text = format!(
        "name = \"A\"\nfade = 1\n[[element]]\nname = \"film\"\nfile = \"a.mov\"\n{element}"
    );
    toml::from_str(&text).unwrap_or_else(|why| panic!("{text}: {why}"))
}

/// The name, the place and the panels of each.
fn seen(laid: &[Laid]) -> Vec<(&str, [f32; 5], Vec<&str>)> {
    let seen = laid.iter().map(|one| {
        let Place {
            left,
            top,
            width,
            height,
            turn,
        } = one.place;
        let on = one.on.iter().map(String::as_str).collect();
        (
            one.element.name.as_str(),
            [left, top, width, height, turn],
            on,
        )
    });
    seen.collect()
}

#[test]
fn an_element_is_there_once_for_each_part_of_its_arrangement() {
    let layout = layout();
    assert_eq!(layout.check(), []);
    let lay = |name: &str| layout.lay(&scene(&format!("arranged = \"{name}\"")));
    assert_eq!(
        seen(&lay("dvakrát")),
        [
            ("film", [0.0, 100.0, 300.0, 200.0, 0.0], vec!["ľavé"]),
            ("film · 2", [1600.0, 0.0, 500.0, 500.0, 5.0], vec!["pravé"]),
        ]
    );
    // One picture over both, with the gap between them.
    assert_eq!(
        seen(&lay("okolo")),
        [(
            "film",
            [0.0, 100.0, 2000.0, 200.0, 0.0],
            vec!["ľavé", "pravé"]
        )]
    );
    // The box around all panels, and not all of the stage.
    let all = vec!["ľavé", "stred", "pravé"];
    assert_eq!(
        seen(&lay("všetko")),
        [("film", [0.0, 50.0, 2000.0, 250.0, 0.0], all)]
    );
    assert!(lay("iné").is_empty());
}

#[test]
fn what_is_written_is_read_again() {
    let mut layout = layout();
    layout.backdrop = Some(Backdrop {
        file: "podium.jpg".into(),
        place: Some(Place::from([-100.0, 0.0, 2200.0, 500.5])),
        brightness: 0.4,
    });
    let text = toml::to_string(&layout).unwrap();
    assert_eq!(toml::from_str::<Layout>(&text).unwrap(), layout, "{text}");
    assert!(text.contains("brightness = 0.4\n"), "{text}");
    // Only one part is turned, and who reads the file sees no others that are not.
    assert_eq!(text.matches("turn =").count(), 1, "{text}");
    let scene = scene("arranged = \"okolo\"");
    let text = toml::to_string(&scene).unwrap();
    assert_eq!(toml::from_str::<Scene>(&text).unwrap(), scene, "{text}");

    let lying = "place = [0, 0, 1, 1]";
    for (more, what) in [
        ("on = [\"stred\"]", "arranged"),
        (lying, "arranged"),
        ("each = true", "arranged"),
        ("mapped = true", "arranged"),
    ] {
        let text = format!(
            "name = \"A\"\n[[element]]\nname = \"x\"\ntext = \"\"\narranged = \"o\"\n{more}"
        );
        let why = toml::from_str::<Scene>(&text).unwrap_err().to_string();
        assert!(why.contains(what), "{more}: {why}");
    }
    let turned = "size = [1, 1]\n[[arrangement]]\nname = \"o\"\npart = [{ turn = 5 }]";
    let why = toml::from_str::<Layout>(turned).unwrap_err().to_string();
    assert!(why.contains("turn"), "{why}");
}

#[test]
fn what_cannot_be_right_is_named() {
    let wrong = |from: &str, to: &str| {
        assert_eq!(STAGE.matches(from).count(), 1, "{from}");
        toml::from_str::<Layout>(&STAGE.replace(from, to))
            .unwrap()
            .check()
    };
    let name = |name: &str| name.to_owned();
    assert_eq!(wrong("part = [{}]", ""), [Unfit::NoPart(name("všetko"))]);
    assert_eq!(
        wrong("{ on = [\"krídla\"] }", "{ on = [\"krídlo\", \"stred\"] }"),
        [Unfit::On(name("okolo"), name("krídlo"))]
    );
    assert_eq!(
        wrong("[1600, 0, 500, 500]", "[1600, 0, 0, 500]"),
        [Unfit::Place(name("dvakrát"))]
    );
    // It would be taken for the group.
    assert_eq!(
        wrong("name = \"okolo\"", "name = \"krídla\""),
        [Unfit::Twice(name("krídla"))]
    );

    let backdrop = |file: &str, place: Option<[f32; 4]>, brightness| {
        let mut layout = layout();
        layout.backdrop = Some(Backdrop {
            file: file.into(),
            place: place.map(Place::from),
            brightness,
        });
        layout.check()
    };
    assert_eq!(backdrop("a.jpg", None, 0.0), []);
    assert_eq!(backdrop("a.jpg", Some([0.0, 0.0, 1.0, 1.0]), 1.0), []);
    for wrong in [
        backdrop(" ", None, 1.0),
        backdrop("a.jpg", Some([0.0, 0.0, 1.0, 0.0]), 1.0),
        backdrop("a.jpg", None, 1.1),
        backdrop("a.jpg", None, f32::NAN),
    ] {
        assert_eq!(wrong, [Unfit::Backdrop]);
    }

    let look = Look::default();
    let found = scene("arranged = \"iné\"").check(&look, &layout());
    assert_eq!(found, [Wrong::Arranged(name("film"), name("iné"))]);
    assert_eq!(scene("arranged = \"okolo\"").check(&look, &layout()), []);
}

#[test]
fn a_film_goes_on_when_it_gets_another_arrangement() {
    let layout = Arc::new(layout());
    let look = Arc::default();
    let mut stage = Stage::default();
    stage.stand(&layout, 0.0);
    let next = scene("arranged = \"dvakrát\"");
    stage.go(scene("arranged = \"okolo\""), &look, 0.0);
    // It is open already, and both parts show the same moment of it.
    assert_eq!(stage.lacks(&next, &look, 7.0), []);
    stage.go(next, &look, 7.0);
    let shown = stage.at(7.5);
    let found: Vec<_> = shown
        .iter()
        .map(|one| {
            let name = one.laid.element.name.as_str();
            (name, one.laid.place.width, one.share, one.since)
        })
        .collect();
    assert_eq!(
        found,
        [
            ("film", 2000.0, 0.5, 0.0),
            ("film", 300.0, 0.5, 0.0),
            ("film · 2", 500.0, 0.5, 0.0),
        ]
    );
    // Another film begins.
    let mut other = scene("arranged = \"dvakrát\"");
    other.elements[0].source = Source::File("b.mov".into());
    assert_eq!(stage.lacks(&other, &look, 20.0).len(), 2);
    stage.go(other, &look, 20.0);
    let shown = stage.at(30.0);
    assert!(shown.iter().all(|one| one.since == 20.0), "{shown:?}");
}

#[test]
fn the_photo_is_only_where_people_look_at_the_stage() {
    let mut layout = layout();
    assert!(layout.backdrops().is_empty());
    layout.backdrop = Some(Backdrop {
        file: "podium.jpg".into(),
        place: None,
        brightness: 1.0,
    });
    // Half as large as the stage, in the middle of the second output below the first one.
    let all = Place::from([0.0, 0.0, 2000.0, 500.0]);
    let there = Place::from([0.0, 225.0, 1000.0, 250.0]);
    assert_eq!(layout.backdrops(), [(all, there)]);
    // In one that is wider than the stage it is in the middle as well.
    let mut wide = layout.clone();
    wide.outputs[1].size = [1000, 200];
    let there = Place::from([100.0, 200.0, 800.0, 200.0]);
    assert_eq!(wide.backdrops(), [(all, there)]);
    let windows = layout.windows();
    let of_people = windows.iter().filter(|window| window.is_overview);
    assert_eq!(of_people.count(), 3);
    assert_eq!(windows.len(), 6);

    // In the hall the output is the picture for the page as well, until there is a photo.
    let mut hall = Layout::default();
    assert_eq!(hall.drawn().outputs.len(), 1);
    hall.backdrop = layout.backdrop.clone();
    let drawn = hall.drawn();
    assert_eq!(drawn.outputs.len(), 2);
    assert!(drawn.outputs[1].overview && !drawn.outputs[0].overview);
    assert_eq!(drawn.backdrops().len(), 1);
    assert_eq!(hall.view().outputs, drawn.outputs[1..]);
}

#[test]
fn a_part_can_be_on_groups_panels_and_spots() {
    let mut layout = layout();
    layout.spots.push(wall_core::Spot {
        name: "pult".into(),
        place: Some(Place::from([0.0, 0.0, 1.0, 1.0])),
        map: None,
    });
    assert_eq!(layout.names(), ["krídla", "ľavé", "stred", "pravé", "pult"]);
}

#[test]
fn a_picture_alone_has_no_gaps() {
    let view = Layout::plain([300.0, 200.0]).view();
    assert_eq!(view.outputs.len(), 1);
    let windows = view.windows();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].from, Place::from([0.0, 0.0, 300.0, 200.0]));
    assert_eq!(view.points().map(|side| side as f32), [1080.0, 720.0]);
}

/// A panel gets another name while a film is whole in each panel (`each`): the wall goes on as it was.
#[test]
fn review_a_film_whole_in_each_panel_goes_on_when_a_panel_gets_another_name() {
    let mut layout = layout();
    let look = Arc::default();
    let mut stage = Stage::default();
    stage.stand(&Arc::new(layout.clone()), 0.0);
    stage.go(
        scene("on = [\"stred\", \"pravé\"]\neach = true"),
        &look,
        0.0,
    );
    let of = |stage: &Stage, at: f64| {
        let shown = stage.at(at);
        let all = shown
            .iter()
            .map(|one| (one.laid.on[0].clone(), one.share, one.since));
        all.collect::<Vec<_>>()
    };
    assert_eq!(
        of(&stage, 99.0),
        [("stred".into(), 1.0, 0.0), ("pravé".into(), 1.0, 0.0)]
    );
    // As `draw` does it for `Order::Stand`.
    layout.panels[1].name = "hlavný".into();
    stage.rename_places(&[("hlavný".to_owned(), "stred".to_owned())].into());
    stage.stand(&Arc::new(layout), 100.0);
    let now = of(&stage, 100.01);
    assert_eq!(
        now,
        [("hlavný".into(), 1.0, 0.0), ("pravé".into(), 1.0, 0.0)]
    );
}

/// The same film was once on the stage and is there twice in the next scene: people see one film on both
/// sides, and not the first picture of it on one side while it is in its middle on the other.
#[test]
fn review_both_parts_of_an_arrangement_show_the_same_moment_of_the_film() {
    let layout = Arc::new(layout());
    let look = Arc::default();
    for before in ["place = [0, 0, 2000, 500]", "arranged = \"okolo\""] {
        let mut stage = Stage::default();
        stage.stand(&layout, 0.0);
        stage.go(scene(before), &look, 0.0);
        stage.go(scene("arranged = \"dvakrát\""), &look, 7.0);
        let shown = stage.at(60.0);
        let since: Vec<_> = shown
            .iter()
            .map(|one| (one.laid.element.name.as_str(), one.since))
            .collect();
        assert_eq!(since.len(), 2);
        assert_eq!(since[0].1, since[1].1, "{before}: {since:?}");
    }
}

/// Before #74 all of them began anew together when one more panel showed the film.
#[test]
fn review_a_film_whole_in_one_more_panel_is_at_the_same_moment_in_all_of_them() {
    let layout = Arc::new(layout());
    let look = Arc::default();
    let mut stage = Stage::default();
    stage.stand(&layout, 0.0);
    stage.go(scene("on = [\"ľavé\"]\neach = true"), &look, 0.0);
    stage.go(scene("on = [\"ľavé\", \"pravé\"]\neach = true"), &look, 7.0);
    let shown = stage.at(60.0);
    let since: Vec<_> = shown
        .iter()
        .map(|one| (one.laid.on.clone(), one.since))
        .collect();
    assert_eq!(since[0].1, since[1].1, "{since:?}");
}

/// What goes away in a change does so where it was, also when its panel gets another name meanwhile.
#[test]
fn review_what_leaves_is_seen_until_it_is_gone_when_its_panel_gets_another_name() {
    let mut layout = layout();
    let look = Arc::default();
    let mut stage = Stage::default();
    stage.stand(&Arc::new(layout.clone()), 0.0);
    stage.go(scene("on = [\"stred\"]"), &look, 0.0);
    let mut other = scene("on = [\"stred\"]");
    (other.fade, other.elements[0].source) = (4.0, Source::File("b.mov".into()));
    stage.go(other, &look, 10.0);
    layout.panels[1].name = "hlavný".into();
    stage.rename_places(&[("hlavný".to_owned(), "stred".to_owned())].into());
    stage.stand(&Arc::new(layout.clone()), 11.0);
    let shown = stage.at(11.0);
    let leaves = shown
        .iter()
        .find(|one| one.laid.element.source == Source::File("a.mov".into()));
    let on = &leaves.expect("it is at three quarters").laid.on;
    assert!(
        on.iter().all(|on| layout.has(on)),
        "no panel shows it any more: {on:?}"
    );
}

/// Two wings that look at each other have one film, and one of them as in a mirror.
#[test]
fn a_part_can_be_a_mirror() {
    let text = STAGE.replace(
        "{ on = [\"pravé\"],",
        "{ on = [\"pravé\"], flip = \"across\",",
    );
    let layout: Layout = toml::from_str(&text).unwrap();
    let flips = |element: &str| {
        let laid = layout.lay(&scene(element));
        laid.iter().map(|one| one.element.flip).collect::<Vec<_>>()
    };
    assert_eq!(flips("arranged = \"dvakrát\""), [Flip::None, Flip::Across]);
    let both = flips("arranged = \"dvakrát\"\nflip = \"across\"");
    assert_eq!(both, [Flip::Across, Flip::None]);
    let down = flips("arranged = \"dvakrát\"\nflip = \"down\"");
    assert_eq!(down, [Flip::Down, Flip::Both]);
    let written = toml::to_string(&layout).unwrap();
    assert_eq!(written.matches("flip = \"across\"").count(), 1, "{written}");
    assert_eq!(toml::from_str::<Layout>(&written).unwrap(), layout);
}
