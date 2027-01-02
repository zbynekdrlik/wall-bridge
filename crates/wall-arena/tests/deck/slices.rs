//! Pictures that Arena puts into the slices of its output, and the panels that show them here.

use crate::arena::*;
use wall_arena::Slices;
use wall_core::{Element, Fit, Layout, OfLayer, Place, Source};

/// The names of them, with the number by which an effect knows each, and where they are in the composition.
fn slices(size: [u32; 2]) -> Slices {
    let all = [
        ("1", "ĽAVÝ", [0, 0, 200, 400]),
        ("2", "PRAVÝ", [800, 0, 200, 400]),
        ("3", "logo", [300, 100, 200, 100]),
        ("4", "STRED", [500, 0, 200, 400]),
        ("5", "nikde", [0, 100, 100, 100]),
    ];
    let slice = |(id, name, [left, top, width, height]): (&str, &str, [u32; 4])| {
        let (right, bottom) = (left + width, top + height);
        let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
        let corners = corners.map(|(x, y)| format!(r#"<v x="{x}" y="{y}"/>"#));
        let (name, corners) = (params(&[set("Name", name)]), corners.concat());
        format!(
            r#"<Slice uniqueId="{id}">{name}<InputRect orientation="0">{corners}</InputRect></Slice>"#
        )
    };
    let all = all.map(slice).concat();
    let [width, height] = size;
    Slices::read(&format!(
        r#"<XmlState><CurrentCompositionTextureSize width="{width}" height="{height}"/>{all}</XmlState>"#
    ))
    .unwrap()
}

/// Panels that hang elsewhere than they are in the composition.
const MAPPED: &str = r#"
size = [500, 100]
output = [{ name = "von", size = [500, 400] }]

[[panel]]
name = "ľavý"
place = [0, 0, 50, 100]
map = [0, 0, 200, 400]

[[panel]]
name = "pravý"
place = [450, 0, 50, 100]
map = [801, 0, 199, 400]

[[panel]]
name = "stred"
place = [200, 0, 50, 100]
map = [500, 0, 200, 400]

[[panel]]
name = "časť stredu"
place = [300, 0, 50, 50]
map = [650, 200, 100, 100]

[[spot]]
name = "logo"
map = [300, 100, 200, 100]
"#;

fn mapped() -> Layout {
    toml::from_str(MAPPED).unwrap()
}

/// A picture of 200 x 100 points with these effects, on panels.
fn film(effects: &[String]) -> (Element, Vec<String>) {
    let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
    clip.effects = effects.to_vec();
    let (element, deck) = on_stage(clip, &slices([1000, 400]), Some(&mapped()));
    (element, deck.notes)
}

fn on(names: &[&str]) -> Element {
    let mut element = Element::new("a", Source::File("a.mov".into()), Place::from([0.0; 4]));
    element.place = None;
    element.on = names.iter().map(|one| (*one).to_owned()).collect();
    element.mapped = true;
    element
}

fn at(place: [f32; 4]) -> Element {
    Element {
        place: Some(Place::from(place)),
        ..on(&[])
    }
}

#[test]
fn a_picture_that_fills_a_slice_is_on_its_panel() {
    let (filled, notes) = film(&[onto(&["1"], 2)]);
    assert!(notes.is_empty());
    assert_eq!(filled, on(&["ľavý"]));
    let (stretched, _) = film(&[onto(&["1"], 3)]);
    assert_eq!(stretched.fit, Fit::Stretch);
    assert_eq!(stretched.on, ["ľavý"]);
    // All of it in the middle, with nothing above and below it.
    assert_eq!(film(&[onto(&["1"], 1)]).0, at([0.0, 150.0, 200.0, 100.0]));
    // The place of a panel does not have to be exact, and a spot has a name too.
    assert_eq!(film(&[onto(&["2"], 2)]).0, on(&["pravý"]));
    assert_eq!(film(&[onto(&["3"], 2)]).0, on(&["logo"]));
    // Another panel shows a part of the same, so the place has to be said, and that no stage has too.
    let (both, _) = film(&[onto(&["4"], 2)]);
    assert_eq!(both, at([500.0, 0.0, 200.0, 400.0]));
    let (none, _) = film(&[onto(&["5"], 2)]);
    assert_eq!(none, at([0.0, 100.0, 100.0, 100.0]));
    // An effect that names none of them does nothing.
    let (same, _) = film(&[onto(&["9"], 2)]);
    assert_eq!(same, at([400.0, 150.0, 200.0, 100.0]));
}

#[test]
fn a_panel_beside_others_is_called_by_its_name() {
    let on_three = |[left, top, width, height]: [i32; 4]| {
        let stage = format!(
            r#"
size = [500, 100]
output = [{{ name = "von", size = [500, 400] }}]
[[panel]]
name = "tretí"
place = [0, 0, 50, 50]
map = [300, 100, 200, 100]
[[panel]]
name = "druhý"
place = [100, 0, 50, 50]
map = [{left}, {top}, {width}, {height}]
"#
        );
        let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
        clip.effects = vec![onto(&["3"], 2)];
        let stage = toml::from_str(&stage).unwrap();
        on_stage(clip, &slices([1000, 400]), Some(&stage)).0
    };
    // On each side there is one that ends where this begins, or a point further.
    for beside in [
        [100, 100, 200, 100],
        [100, 100, 201, 100],
        [500, 100, 200, 100],
        [499, 100, 200, 100],
        [300, 0, 200, 100],
        [300, 0, 200, 101],
        [300, 200, 200, 100],
        [300, 199, 200, 100],
    ] {
        assert_eq!(on_three(beside), on(&["tretí"]), "{beside:?}");
    }
    // A picture on the one would be seen on the other too.
    for over in [
        [100, 100, 220, 100],
        [480, 100, 200, 100],
        [300, 0, 200, 120],
        [300, 180, 200, 100],
        [350, 120, 50, 50],
    ] {
        let place = at([300.0, 100.0, 200.0, 100.0]);
        assert_eq!(on_three(over), place, "{over:?}");
    }
}

#[test]
fn a_panel_a_little_beside_the_slice_is_another_place() {
    let on_one = |[left, top, width, height]: [i32; 4]| {
        let stage = format!(
            r#"
size = [500, 100]
output = [{{ name = "von", size = [500, 400] }}]
[[panel]]
name = "jediný"
place = [0, 0, 50, 50]
map = [{left}, {top}, {width}, {height}]
"#
        );
        let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
        clip.effects = vec![onto(&["3"], 2)];
        let stage = toml::from_str(&stage).unwrap();
        on_stage(clip, &slices([1000, 400]), Some(&stage)).0
    };
    assert_eq!(on_one([301, 99, 199, 101]), on(&["jediný"]));
    for beside in [
        [290, 100, 200, 100],
        [310, 100, 200, 100],
        [300, 90, 200, 100],
        [300, 110, 200, 100],
        [300, 100, 190, 100],
        [300, 100, 200, 90],
    ] {
        let place = at([300.0, 100.0, 200.0, 100.0]);
        assert_eq!(on_one(beside), place, "{beside:?}");
    }
}

#[test]
fn a_picture_in_several_slices_is_whole_on_each_of_their_panels() {
    let (both, notes) = film(&[onto(&["1", "2"], 2)]);
    assert!(notes.is_empty());
    let wanted = Element {
        each: true,
        ..on(&["ľavý", "pravý"])
    };
    assert_eq!(both, wanted);
    let (all, _) = film(&[onto(&["1", "2", "3"], 2)]);
    let wanted = Element {
        each: true,
        ..on(&["ľavý", "pravý", "logo"])
    };
    assert_eq!(all, wanted);
    // Where a place has to be said, each has its own.
    let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
    clip.effects = vec![onto(&["5", "1", "4"], 2)];
    let text = composition(&[], &[Layer::new("Vrstva", None)], &[], &[clip]);
    let read = wall_arena::deck(&text, 0, &slices([1000, 400]), Some(&mapped())).unwrap();
    let named = |name: &str, one| Element {
        name: name.into(),
        ..one
    };
    let scene = read.show.scenes.into_values().next().unwrap();
    assert_eq!(
        scene.elements,
        [
            at([0.0, 100.0, 100.0, 100.0]),
            named("a 2", on(&["ľavý"])),
            named("a 3", at([500.0, 0.0, 200.0, 400.0]))
        ]
    );
}

#[test]
fn what_moves_in_a_slice_has_a_place_there_and_ends_at_its_panel() {
    let turns = pass(
        "TransformEffect",
        &[moving("Rotation Z", [0.0, 360.0], 9.0)],
    );
    let (turning, notes) = film(&[turns.clone(), onto(&["1"], 2)]);
    assert!(notes.is_empty());
    assert_eq!(turning.on, ["ľavý"]);
    assert_eq!(turning.moves.len(), 1);
    // The frame was the whole composition by then, which is as high as the slice.
    assert_eq!(turning.place, Some(Place::from([0.0, 150.0, 200.0, 100.0])));
    // A spot has no edge, so one that goes beyond it is seen there.
    let large = pass(
        "TransformEffect",
        &[set("Scale", 400), set("Rotation Z", 30)],
    );
    let (beyond, notes) = film(&[large, onto(&["3"], 2)]);
    assert!(beyond.on.is_empty());
    let over = "presahuje svoj výrez, vidno ho aj vedľa neho: „a“ v scéne „a“";
    assert!(notes.iter().any(|one| one == over), "{notes:?}");
    // One that stays in it stays where it is.
    let small = pass("TransformEffect", &[moving("Position X", [0.0, 9.0], 9.0)]);
    let (within, notes) = film(&[small, onto(&["4"], 1)]);
    assert!(within.on.is_empty() && notes.is_empty(), "{notes:?}");
    // And one that fills it has a place of its own as soon as it moves, by a point too.
    let hardly = pass("TransformEffect", &[moving("Position X", [0.0, 5.0], 9.0)]);
    let mut large = Clip::new([0, 0], "a", file("a.mov", [1000, 400]));
    large.size = [1000.0, 400.0];
    large.effects = vec![hardly, onto(&["3"], 3)];
    let (filling, _) = on_stage(large, &slices([1000, 400]), Some(&mapped()));
    assert!(filling.place.is_some(), "{filling:?}");
    assert_eq!(filling.moves.len(), 1);
}

#[test]
fn a_hole_in_the_shape_of_a_slice_is_told() {
    let (element, notes) = film(&[onto(&["1"], 5)]);
    assert_eq!(element, at([400.0, 150.0, 200.0, 100.0]));
    assert_eq!(
        notes,
        ["má v obraze dieru v tvare výrezu, je bez nej: „a“ v scéne „a“"]
    );
}

/// The preset says how large the composition was that the deck was made for.
#[test]
fn a_deck_is_read_for_the_composition_of_its_preset() {
    let clip = || Clip::new([0, 0], "a", file("a.mov", [200, 100]));
    let (element, deck) = on_stage(clip(), &slices([2000, 1000]), None);
    assert_eq!(deck.size, [2000.0, 1000.0]);
    assert_eq!(
        element.place,
        Some(Place::from([900.0, 450.0, 200.0, 100.0]))
    );
    assert!(!element.mapped);
}

/// What no panel shows lies on a stage of the usual size, as small as it has to be for that.
#[test]
fn what_is_only_there_for_others_is_as_large_as_the_stage() {
    let layers = [
        Layer {
            share: 0.0,
            ..Layer::new("zdroj", None)
        },
        Layer::new("hore", None),
        Layer::new("kópia", None),
    ];
    let mut text = Clip::new(
        [0, 0],
        "text",
        draws(
            "TextGenerator",
            &[set("Text", "A"), set("Outline Width", 1)],
        ),
    );
    text.size = SIZE;
    // There and back, so that it begins on one side of where it is.
    let way = moving("Position X", [0.0, 100.0], 3.0);
    let way = way.replacen("<Params>", &format!("<Params>{}", set("PlayMode", 1)), 1);
    let moved = [effect("Blur", 1.0, &[]), pass("TransformEffect", &[way])];
    text.effects = moved.to_vec();
    let mut boxed = Clip::new([0, 1], "obraz", file("a.mov", [200, 100]));
    boxed.effects = vec![onto(&["1"], 2)];
    let mut low = Clip::new([0, 2], "dole", file("a.mov", [200, 100]));
    low.effects = vec![pass("TransformEffect", &[set("Position Y", 100)])];
    let clips = [
        text,
        boxed,
        low,
        Clip::new([0, 3], "tvar", draws("ShaperGenerator", &[])),
        Clip::new([1, 0], "film", file("a.mov", [200, 100])),
        Clip::new([2, 0], "z bokom", router("3:1")),
        Clip::new([2, 1], "z panelov", router("3:2")),
    ];
    let composition = composition(&[], &layers, &[], &clips);
    let read = wall_arena::deck(&composition, 0, &slices([1000, 400]), Some(&mapped())).unwrap();
    let of = |name: &str| {
        let mut scenes = read.show.scenes.values();
        let scene = scenes.find(|one| one.name == name).unwrap();
        scene.elements[0].clone()
    };
    // The stage is a quarter as high as the composition.
    let text = of("text");
    assert!(!text.mapped);
    assert_eq!(text.place, Some(Place::from([12.5, 0.0, 250.0, 100.0])));
    assert_eq!((text.moves[0].from, text.moves[0].to), (-12.5, 12.5));
    let blur = 2.5 * 0.0485 * 0.05 * (1000.0_f32 * 400.0).sqrt() / 4.0;
    assert!((text.paint.blur - blur).abs() < 1e-3, "{}", text.paint.blur);
    let letters = &read.letters[text.style.as_ref().unwrap()];
    assert_eq!((letters.size, letters.outline.unwrap().width), (32.0, 1.5));
    let Source::Shape(shape) = of("tvar").source else {
        panic!("{:?}", of("tvar").source)
    };
    assert_eq!(shape.outline.unwrap().width, 1.3);
    let boxed = of("obraz");
    assert_eq!((boxed.on.len(), boxed.mapped), (0, false));
    assert_eq!(boxed.place, Some(Place::from([0.0, 0.0, 50.0, 100.0])));
    assert_eq!(
        of("dole").place,
        Some(Place::from([100.0, 62.5, 50.0, 25.0]))
    );
    let of_layer = |key: &str, part| {
        Source::Layer(OfLayer {
            key: key.into(),
            part: Some(part),
        })
    };
    let (aside, seen) = (of("z bokom"), of("z panelov"));
    assert_eq!(aside.source, of_layer("zdroj", [0.0, 0.0, 250.0, 100.0]));
    assert_eq!(seen.source, of_layer("hore", [0.0, 0.0, 1000.0, 400.0]));
    assert_eq!(aside.place, Some(Place::from([400.0, 150.0, 200.0, 100.0])));
    assert!(aside.mapped && seen.mapped);
    assert_eq!(
        read.notes,
        [
            "ukazuje vrstvu, ktorá je aj na paneloch, prevzatá je tak, ako na nich visí: \
          „z panelov“ v scéne „z panelov“"
        ]
    );
}
