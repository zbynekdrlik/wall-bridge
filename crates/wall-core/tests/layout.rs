//! A stage with panels that hang apart: what of a scene is on which of them, and where.

use std::sync::Arc;
use wall_core::{LARGEST, Laid, Layout, Look, Place, Scene, Stage, Unfit, Wrong};

/// A part of a stage that there was: two wings far from the middle, and a stripe above it. The films for it
/// were made for a map without gaps.
const STAGE: &str = r#"
size = [1900, 500]

[[output]]
name = "krídla"
size = [1920, 1080]

[[output]]
name = "stred"
size = [1920, 640]

[[output]]
name = "prehľad"
size = [950, 300]
overview = true

[[panel]]
name = "ľavé"
place = [0, 30, 300, 300]
map = [0, 0, 840, 840]
to = [
    { output = "krídla", at = [0, 0, 840, 840] },
    { output = "stred", at = [1792, 0, 128, 128] },
]

[[panel]]
name = "pás"
place = [600, 120, 700, 50]
map = [1289, 0, 1792, 128]
to = [{ output = "stred", at = [0, 512, 1792, 128] }]
brightness = 0.8

[[panel]]
name = "stred"
place = [650, 250, 600, 200]
map = [1289, 320, 1792, 512]
to = [{ output = "stred", at = [0, 0, 1792, 512] }]
shape = [[[0, 0], [1, 0], [1, 1], [0, 1]], [[0.4, 0.4], [0.6, 0.4], [0.5, 0.6]]]

[[panel]]
name = "pravé"
place = [1600, 30, 300, 300]
map = [3529, 0, 840, 840]
to = [{ output = "krídla", at = [840, 0, 840, 840] }]

[[spot]]
name = "verš"
place = [700, 260, 500, 180]

[[spot]]
name = "logo"
map = [3629, 146, 640, 640]

[groups]
"krídla" = ["ľavé", "pravé"]
"#;

fn layout() -> Layout {
    toml::from_str(STAGE).unwrap()
}

/// A scene with one element, of which this is written.
fn scene(element: &str) -> Scene {
    let text = format!("name = \"A\"\n[[element]]\nname = \"film\"\nfile = \"a.mov\"\n{element}");
    toml::from_str(&text).unwrap_or_else(|why| panic!("{text}: {why}"))
}

fn lay(element: &str) -> Vec<Laid> {
    layout().lay(&scene(element))
}

fn only(element: &str) -> Laid {
    let mut laid = lay(element);
    assert_eq!(laid.len(), 1, "{laid:?}");
    laid.remove(0)
}

fn place(four: [f32; 4]) -> Place {
    Place::from(four)
}

#[test]
fn a_stage_is_read_as_it_is_written() {
    let layout = layout();
    assert_eq!(layout.check(), []);
    assert_eq!(layout.size, [1900.0, 500.0]);
    let middle = &layout.panels[2];
    assert_eq!(middle.place, place([650.0, 250.0, 600.0, 200.0]));
    assert_eq!(middle.map, Some(place([1289.0, 320.0, 1792.0, 512.0])));
    assert_eq!((middle.brightness, layout.panels[1].brightness), (1.0, 0.8));
    assert_eq!(middle.shape[1], [[0.4, 0.4], [0.6, 0.4], [0.5, 0.6]]);
    let text = toml::to_string(&layout).unwrap();
    assert_eq!(toml::from_str::<Layout>(&text).unwrap(), layout, "{text}");
    assert!(
        text.contains("brightness = 0.8\n") && text.contains("[0.6, 0.4]"),
        "{text}"
    );
    // The page gets it so.
    let text = serde_json::to_string(&layout).unwrap();
    assert_eq!(serde_json::from_str::<Layout>(&text).unwrap(), layout);
    let wrong = toml::from_str::<Layout>("size = [1, 1]\ncolour = 3").unwrap_err();
    assert!(wrong.to_string().contains("colour"), "{wrong}");
}

/// Nothing changes for who never heard of stages.
#[test]
fn without_a_file_it_is_the_wall_of_the_hall() {
    let hall = Layout::default();
    assert_eq!(hall.check(), []);
    assert_eq!((hall.size, hall.points()), ([2580.0, 360.0], [2580, 360]));
    for (window, left) in hall.windows().iter().zip([0.0, 860.0, 1720.0]) {
        let is = place([left, 0.0, 860.0, 360.0]);
        assert_eq!((window.from, window.map, window.to), (is, is, is));
    }
    let scene = scene("place = [-630, -900, 3840, 2160]\nturn = 3");
    let laid = &hall.lay(&scene)[0];
    assert_eq!(
        (Some(laid.place), &laid.on, laid.is_mapped),
        (scene.elements[0].place, &Vec::new(), false)
    );
    assert_eq!(hall.grain(laid), 1.0);
    assert_eq!(hall.bounds(laid), Some(place([0.0, 0.0, 2580.0, 360.0])));
    assert_eq!(hall.gaps(laid), [[860.0, 860.0], [1720.0, 1720.0]]);
}

#[test]
fn outputs_lie_below_each_other_and_an_overview_shows_every_panel() {
    let layout = layout();
    assert_eq!(layout.points(), [1920, 2020]);
    let rows: Vec<_> = layout.rows().map(|(top, one)| (top, &*one.name)).collect();
    assert_eq!(rows, [(0, "krídla"), (1080, "stred"), (1720, "prehľad")]);
    let windows = layout.windows();
    let to = |index: usize| (&*windows[index].panel.name, windows[index].to);
    assert_eq!(windows.len(), 9);
    assert_eq!(to(0), ("ľavé", place([0.0, 0.0, 840.0, 840.0])));
    assert_eq!(to(1), ("pravé", place([840.0, 0.0, 840.0, 840.0])));
    // It is in two outputs.
    assert_eq!(to(2), ("ľavé", place([1792.0, 1080.0, 128.0, 128.0])));
    assert_eq!(to(3), ("pás", place([0.0, 1592.0, 1792.0, 128.0])));
    // Half as large, and in the middle of what is too high.
    assert_eq!(to(7), ("stred", place([325.0, 1870.0, 300.0, 100.0])));
    assert_eq!(windows[7].from, place([650.0, 250.0, 600.0, 200.0]));
    assert_eq!(windows[7].map, place([1289.0, 320.0, 1792.0, 512.0]));
}

#[test]
fn an_element_fills_the_box_around_what_it_is_on() {
    let over = only("on = [\"stred\", \"pás\"]");
    assert_eq!(over.place, place([600.0, 120.0, 700.0, 330.0]));
    assert_eq!(
        (over.is_mapped, &*over.on),
        (false, &["stred", "pás"].map(String::from)[..])
    );
    // A group is all that is in it, and nothing is there twice.
    let wings = only("on = [\"krídla\", \"ľavé\"]");
    assert_eq!(wings.place, place([0.0, 30.0, 1900.0, 300.0]));
    assert_eq!(wings.on, ["ľavé", "pravé"]);
    let mapped = only("on = [\"krídla\"]\nmapped = true");
    assert_eq!(
        (mapped.place, mapped.is_mapped),
        (place([0.0, 0.0, 4369.0, 840.0]), true)
    );
    // With a place it is there, and only these panels show it.
    let there = only("on = [\"pás\"]\nplace = [1, 2, 3, 4]\nturn = 5");
    assert_eq!(
        there.place,
        Place {
            turn: 5.0,
            ..place([1.0, 2.0, 3.0, 4.0])
        }
    );
    assert_eq!(there.on, ["pás"]);
}

#[test]
fn on_a_spot_it_is_seen_by_every_panel_behind_it() {
    let verse = only("on = [\"verš\"]");
    assert_eq!(
        (verse.place, verse.is_mapped),
        (place([700.0, 260.0, 500.0, 180.0]), false)
    );
    assert!(verse.on.is_empty());
    // This one is only in the map, so the other goes there too.
    let logo = only("on = [\"logo\", \"pravé\"]");
    assert_eq!(
        (logo.place, logo.is_mapped),
        (place([3529.0, 0.0, 840.0, 840.0]), true)
    );
    assert!(logo.on.is_empty());
}

#[test]
fn whole_in_each_of_them_it_is_several_with_names_of_their_own() {
    let each = lay("on = [\"krídla\", \"verš\", \"logo\"]\neach = true");
    let each: Vec<_> = (each.iter())
        .map(|one| (&*one.element.name, one.place, one.is_mapped, one.on.len()))
        .collect();
    assert_eq!(
        each,
        [
            ("film · ľavé", place([0.0, 30.0, 300.0, 300.0]), false, 1),
            (
                "film · pravé",
                place([1600.0, 30.0, 300.0, 300.0]),
                false,
                1
            ),
            ("film · verš", place([700.0, 260.0, 500.0, 180.0]), false, 0),
            ("film · logo", place([3629.0, 146.0, 640.0, 640.0]), true, 0),
        ]
    );
}

#[test]
fn letters_are_as_fine_as_the_finest_panel_and_keep_off_the_gaps() {
    let layout = layout();
    let both = only("on = [\"stred\", \"ľavé\"]");
    assert!((layout.grain(&both) - 1792.0 / 600.0).abs() < 1e-4);
    assert_eq!(layout.gaps(&both), [[300.0, 650.0]]);
    assert_eq!(
        layout.bounds(&both),
        Some(place([0.0, 30.0, 1250.0, 420.0]))
    );
    // In the map it is as large as in the output.
    let mapped = only("on = [\"stred\", \"ľavé\"]\nmapped = true");
    assert_eq!(layout.grain(&mapped), 1.0);
    assert_eq!(layout.gaps(&mapped), [[840.0, 1289.0]]);
    // What is above or below of it is no neighbour, and one above the other is no gap.
    let low = only("place = [0, 400, 1900, 100]");
    assert_eq!(layout.gaps(&low), [] as [[f32; 2]; 0]);
    let high = only("place = [0, 100, 1900, 300]");
    assert_eq!(layout.gaps(&high), [[300.0, 600.0], [1300.0, 1600.0]]);
}

#[test]
fn what_cannot_be_right_with_a_stage_is_named() {
    let wrong = |change: fn(&mut Layout)| {
        let mut layout = layout();
        change(&mut layout);
        layout.check()
    };
    let at = String::from;
    assert_eq!(wrong(|l| l.size[1] = 0.0), [Unfit::Size]);
    assert_eq!(wrong(|l| l.size[0] = f32::NAN), [Unfit::Size]);
    assert_eq!(wrong(|l| l.outputs.clear())[0], Unfit::NoOutputs);
    assert_eq!(
        wrong(|l| l.outputs[2].name = String::new()),
        [Unfit::NoName]
    );
    for two in [
        wrong(|l| l.panels[0].name = "verš".into()),
        wrong(|l| l.spots[1].name = "verš".into()),
        wrong(|l| _ = l.groups.insert("verš".into(), Vec::new())),
    ] {
        assert_eq!(two[0], Unfit::Twice(at("verš")));
    }
    assert_eq!(
        wrong(|l| l.outputs[2].name = "stred".into()),
        [Unfit::OutputTwice(at("stred"))]
    );
    assert_eq!(
        wrong(|l| l.outputs[2].size[0] = 0),
        [Unfit::OutputSize(at("prehľad"))]
    );
    // All of them fit, with the 339 of the view for the page, and one point more does not.
    assert_eq!(wrong(|l| l.outputs[2].size[1] = LARGEST - 2059), []);
    assert_eq!(
        wrong(|l| l.outputs[2].size[1] = LARGEST - 2058),
        [Unfit::Large([1920, LARGEST + 1])]
    );
    // One that is this view needs no other.
    assert_eq!(wrong(|l| l.outputs[2].size = [1900, 500]), []);
    assert_eq!(
        wrong(|l| l.panels[0].place.width = 0.0),
        [Unfit::Place(at("ľavé"))]
    );
    assert_eq!(
        wrong(|l| l.panels[0].map = Some(place([0.0; 4]))),
        [Unfit::Place(at("ľavé"))]
    );
    assert_eq!(
        wrong(|l| l.spots[0].place = None),
        [Unfit::Place(at("verš"))]
    );
    assert_eq!(
        wrong(|l| l.spots[0].map = l.spots[1].map),
        [Unfit::Place(at("verš"))]
    );
    assert_eq!(
        wrong(|l| l.panels[1].to[0].output = "iný".into()),
        [Unfit::NoOutput(at("pás"), at("iný"))]
    );
    // What was measured by hand may be half a point beside it.
    assert_eq!(wrong(|l| l.panels[1].to[0].at.top = 512.4), []);
    for beside in [
        wrong(|l| l.panels[1].to[0].at.top = 513.0),
        wrong(|l| l.panels[1].to[0].at.top = -1.0),
        wrong(|l| l.panels[1].to[0].at.left = -1.0),
        wrong(|l| l.panels[1].to[0].at.left = 129.0),
    ] {
        assert_eq!(beside, [Unfit::Beside(at("pás"), at("stred"))]);
    }
    assert_eq!(
        wrong(|l| l.panels[1].brightness = -0.1),
        [Unfit::Brightness(at("pás"))]
    );
    assert_eq!(
        wrong(|l| l.panels[1].brightness = f32::NAN),
        [Unfit::Brightness(at("pás"))]
    );
    for shape in [
        wrong(|l| _ = l.panels[2].shape[0].drain(2..)),
        wrong(|l| l.panels[2].shape[1][0][0] = 1.1),
        wrong(|l| l.panels[2].shape[1][0][1] = -0.1),
    ] {
        assert_eq!(shape, [Unfit::Shape(at("stred"))]);
    }
    assert_eq!(
        wrong(|l| l.groups.get_mut("krídla").unwrap().push("nič".into())),
        [Unfit::Member(at("krídla"), at("nič"))]
    );
    for one in [
        Unfit::Size,
        Unfit::Member(at("krídla"), at("nič")),
        Unfit::Large([1, 9000]),
    ] {
        assert!(!one.to_string().is_empty());
    }
}

#[test]
fn an_element_on_what_the_stage_has_not_is_named() {
    let wrong = |element: &str| scene(element).check(&Look::default(), &layout());
    let film = || String::from("film");
    assert_eq!(wrong("on = [\"stred\", \"krídla\", \"logo\"]"), []);
    assert_eq!(
        wrong("on = [\"stred\", \"nič\"]"),
        [Wrong::On(film(), "nič".into())]
    );
    // What is there of it is still drawn.
    assert_eq!(only("on = [\"stred\", \"nič\"]").on, ["stred"]);
    assert_eq!(lay("on = [\"nič\"]"), []);
    assert_eq!(lay("on = [\"nič\"]\nplace = [0, 0, 9, 9]"), []);
    let two = wrong("on = [\"stred\"]\neach = true\nplace = [0, 0, 9, 9]");
    assert_eq!(two, [Wrong::Each(film())]);
    // This one has no place in the map.
    assert_eq!(
        wrong("on = [\"verš\"]\nmapped = true"),
        [Wrong::Place(film())]
    );
    for (without, what) in [("", "on"), ("on = [\"stred\"]\nturn = 3", "turn")] {
        let text = format!("name = \"A\"\n[[element]]\nname = \"film\"\nfile = \"a\"\n{without}");
        let refused = toml::from_str::<Scene>(&text).unwrap_err().to_string();
        assert!(refused.contains(what), "{refused}");
    }
}

#[test]
fn a_scene_goes_on_when_the_stage_is_changed_under_it() {
    let look = Arc::new(Look::default());
    let mut stage = Stage::default();
    stage.stand(&Arc::new(layout()), 0.0);
    assert!(stage.at(0.0).is_empty());
    let all = scene("on = [\"krídla\"]\neach = true");
    stage.go(all.clone(), &look, 1.0);
    let mut new = layout();
    new.panels[0].place.left = 40.0;
    new.groups
        .insert("krídla".into(), ["ľavé", "stred"].map(String::from).into());
    stage.stand(&Arc::new(new.clone()), 10.0);
    let is = |at: f64| {
        let shown = stage.at(at);
        let is = shown.iter().map(|one| {
            let laid = one.laid;
            (
                laid.element.name.clone(),
                laid.place.left,
                one.share,
                one.since,
            )
        });
        is.collect::<Vec<_>>()
    };
    // The film on the left runs on where its panel is now, the one on the right has none any more, and the
    // new one comes.
    assert_eq!(
        is(10.0),
        [
            ("film · ľavé".into(), 40.0, 1.0, 1.0),
            ("film · stred".into(), 650.0, 0.0, 10.0),
        ]
    );
    assert_eq!(is(20.0)[1].2, 1.0);
    assert!(stage.lacks(&all, &look, 20.0).is_empty());
    // What was already leaving leaves where it was.
    stage.go(scene("on = [\"pás\"]\nfade = 2"), &look, 20.0);
    stage.stand(&Arc::new(Layout::default()), 20.5);
    let names: Vec<_> = (stage.at(20.6).iter())
        .map(|one| (one.laid.element.name.clone(), one.laid.place.left))
        .collect();
    assert_eq!(
        names,
        [("film · ľavé".into(), 40.0), ("film · stred".into(), 650.0)]
    );
}

#[test]
fn the_page_has_a_picture_of_every_stage() {
    // The hall is its own picture.
    let hall = Layout::default();
    assert_eq!(hall.whole().unwrap().1.name, "stena");
    assert_eq!(hall.drawn(), hall);
    assert_eq!(hall.view(), hall);
    // Here an output is for that.
    let mut stage = layout();
    stage.outputs[2].size = [950, 250];
    let (top, whole) = stage.whole().unwrap();
    assert_eq!((top, whole.name.as_str()), (1720, "prehľad"));
    assert_eq!(stage.drawn(), stage);
    assert_eq!(stage.view().outputs, std::slice::from_ref(whole));
    // And here none: a small one comes behind the others, and no panel has to go there.
    let mut stage = layout();
    stage.outputs.pop();
    assert_eq!(stage.whole(), None);
    let drawn = stage.drawn();
    assert_eq!(drawn.outputs[..2], stage.outputs);
    let (top, whole) = drawn.whole().unwrap();
    // 1900 x 500 as it fits into 1290 x 720.
    assert_eq!((top, whole.size, whole.overview), (1720, [1290, 339], true));
    assert_eq!(drawn.windows().len(), stage.windows().len() + 4);
    assert_eq!(stage.view().points(), [1290, 339]);
    // One of another shape has something beside the stage, which would be taken for a part of it.
    let mut stage = layout();
    stage.outputs[2].size = [1920, 1080];
    assert_eq!(stage.whole(), None);
    assert_eq!(stage.drawn().outputs[3].size, [1290, 339]);
    assert_eq!(stage.view().points(), [1290, 339]);
    // A panel that lies elsewhere in the output than it hangs is not as people see it.
    let mut turned = Layout::default();
    let (first, others) = turned.panels.split_at_mut(1);
    std::mem::swap(&mut first[0].to, &mut others[0].to);
    assert_eq!(turned.whole(), None);
}
