//! Presets of Arena's Advanced Output, as Arena writes them but with less around, and the stages of them.

use wall_arena::{ArenaError, stage};
use wall_core::{Layout, Output, Place};

/// What a slice is made of: its name, and its place in the composition and in the output.
type Slice<'a> = (&'a str, [f32; 4], [f32; 4]);

fn corners([left, top, width, height]: [f32; 4]) -> String {
    let (right, bottom) = (left + width, top + height);
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
    let corners = corners.map(|(x, y)| format!(r#"<v x="{x}" y="{y}" />"#));
    corners.concat()
}

/// A slice with more in it: settings and other parts.
fn slice_with((name, from, to): Slice, settings: &str, parts: &str) -> String {
    let (from, to) = (corners(from), corners(to));
    format!(
        r#"<Slice uniqueId="1"><Params name="Common"><Param name="Name" value="{name}" />
        <Param name="Enabled" value="1" /></Params><Params name="Input">{settings}</Params>
        <InputRect orientation="0">{from}</InputRect>
        <OutputRect orientation="0">{to}</OutputRect>{parts}</Slice>"#
    )
}

fn slice(slice: Slice) -> String {
    let settings = r#"<ParamChoice name="Input Source" value="0:1" />"#;
    slice_with(slice, settings, "")
}

fn screen(name: &str, device: &str, slices: &[String]) -> String {
    let slices = slices.concat();
    format!(
        r#"<Screen name="{name}"><Params name="Params"><Param name="Name" value="{name}" />
        <ParamRange name="Opacity" value="1" /></Params><OutputDevice>{device}</OutputDevice>
        <layers>{slices}</layers></Screen>"#
    )
}

fn preset(screens: &[String]) -> String {
    let screens = screens.concat();
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><XmlState name="A"><ScreenSetup name="ScreenSetup">
        <CurrentCompositionTextureSize width="3000" height="1000" /><screens>{screens}</screens>
        </ScreenSetup></XmlState>"#
    )
}

const SDI: &str = r#"<OutputDeviceCapture name="DeckLink_SDI 8" />"#;
const NDI: &str = r#"<OutputDeviceNDI name="n" width="1280" height="720"><Params name="Params">
    <ParamRange name="Width" value="1280" /><ParamRange name="Height" value="720" /></Params>
    </OutputDeviceNDI>"#;
const NOTHING: &str = r#"<OutputDeviceVirtual name="Dummy" width="1" height="1" />"#;

/// Two wings and a stripe; the wings go to two outputs. A screen of the same shows where they hang, and
/// one has only places.
fn festival(view: &[Slice]) -> String {
    let wings = [
        slice(("LEFT", [0.0, 0.0, 800.0, 800.0], [0.0, 0.0, 800.0, 800.0])),
        slice((
            "RIGHT",
            [2200.0, 0.0, 800.0, 800.0],
            [800.0, 0.0, 800.0, 800.0],
        )),
    ];
    // It is darker, and was not laid on whole points.
    let darker = r#"<ParamRange name="Brightness" value="-0.2" />"#;
    let stripe = (
        "PAS",
        [800.0, 0.0, 128.0, 768.0],
        [1791.9, 256.3, 128.0, 768.0],
    );
    let logo = slice((
        "logo",
        [100.0, 80.0, 640.0, 640.0],
        [0.0, 0.0, 1920.0, 1080.0],
    ));
    preset(&[
        screen("SDI 1", SDI, &[slice_with(stripe, darker, "")]),
        screen("imag", NDI, &wings),
        screen(
            "pohľad",
            NDI,
            &view.iter().map(|one| slice(*one)).collect::<Vec<_>>(),
        ),
        screen("imag 2", NDI, &wings),
        screen("Dummy", NOTHING, &[logo]),
    ])
}

const VIEW: [Slice; 3] = [
    (
        "LEFT 2",
        [0.0, 0.0, 800.0, 800.0],
        [20.0, 200.0, 300.0, 300.0],
    ),
    (
        "PAS 2",
        [801.0, 0.0, 128.0, 768.0],
        [500.0, 190.0, 50.0, 300.0],
    ),
    (
        "RIGHT 2",
        [2200.0, 0.0, 800.0, 800.0],
        [1600.04, 200.0, 300.0, 300.0],
    ),
];

fn named<'a>(layout: &'a Layout, name: &str) -> &'a wall_core::Panel {
    let panel = layout.panels.iter().find(|one| one.name == name);
    panel.unwrap_or_else(|| panic!("{name}: {layout:?}"))
}

fn output(name: &str, size: [u32; 2], overview: bool) -> Output {
    Output {
        name: name.into(),
        size,
        overview,
    }
}

#[test]
fn panels_hang_where_the_view_has_them() {
    let read = stage(&festival(&VIEW)).unwrap();
    let layout = &read.layout;
    assert_eq!(layout.check(), []);
    assert_eq!(layout.size, [1880.0, 310.0]);
    assert_eq!(layout.panels.len(), 3);
    let left = named(layout, "LEFT");
    assert_eq!(left.place, Place::from([0.0, 10.0, 300.0, 300.0]));
    assert_eq!(left.map, Some(Place::from([0.0, 0.0, 800.0, 800.0])));
    let to: Vec<_> = left.to.iter().map(|to| (&*to.output, to.at)).collect();
    let at = Place::from([0.0, 0.0, 800.0, 800.0]);
    assert_eq!(to, [("imag", at), ("imag 2", at)]);
    assert_eq!(
        named(layout, "RIGHT").place,
        Place::from([1580.0, 10.0, 300.0, 300.0])
    );
    let stripe = named(layout, "PAS");
    assert_eq!(stripe.place, Place::from([480.0, 0.0, 50.0, 300.0]));
    assert_eq!(stripe.to[0].at, Place::from([1792.0, 256.0, 128.0, 768.0]));
    assert_eq!((stripe.brightness, left.brightness), (0.8, 1.0));
    // The one that showed people the stage still does, and the others are as large as they were.
    assert_eq!(
        layout.outputs,
        [
            output("SDI 1", [1920, 1080], false),
            output("imag", [1600, 800], false),
            output("imag 2", [1600, 800], false),
            output("pohľad", [1280, 720], true),
        ]
    );
    let [logo] = &layout.spots[..] else {
        panic!("{layout:?}")
    };
    assert_eq!((&*logo.name, logo.place), ("logo", None));
    assert_eq!(logo.map, Some(Place::from([100.0, 80.0, 640.0, 640.0])));
    let [card] = &read.notes[..] else {
        panic!("{:?}", read.notes)
    };
    assert!(
        card.contains("SDI 1") && card.contains("DeckLink_SDI 8"),
        "{card}"
    );
}

/// Without a view that has all of them the composition is the stage.
#[test]
fn without_a_view_they_hang_as_in_the_composition() {
    for (view, notes) in [(&VIEW[..0], 1), (&VIEW[..2], 2)] {
        let read = stage(&festival(view)).unwrap();
        assert_eq!(read.layout.size, [3000.0, 800.0]);
        let left = named(&read.layout, "LEFT");
        assert_eq!(
            (left.place, left.map),
            (Place::from([0.0, 0.0, 800.0, 800.0]), None)
        );
        assert_eq!(
            read.layout.spots[0].place,
            Some(Place::from([100.0, 80.0, 640.0, 640.0]))
        );
        assert_eq!(read.layout.spots[0].map, None);
        assert_eq!(read.layout.check(), []);
        assert_eq!(read.notes.len(), notes, "{:?}", read.notes);
    }
}

/// Panels that show the same hang beside each other as the view has them, and the last place is for what
/// it has no more of.
#[test]
fn several_that_show_the_same_get_one_place_after_the_other() {
    let from = [0.0, 0.0, 640.0, 256.0];
    let all = ["A", "B", "C"].into_iter().zip([0.0, 256.0, 512.0]);
    let all = all.map(|(name, top)| slice((name, from, [0.0, top, 640.0, 256.0])));
    let view = [100.0, 400.0].map(|left| slice(("v", from, [left, 50.0, 64.0, 26.0])));
    let file = preset(&[
        screen("LED", SDI, &all.collect::<Vec<_>>()),
        screen("monitor", NOTHING, &view),
    ]);
    let read = stage(&file).unwrap();
    let lefts = ["A", "B", "C"].map(|name| named(&read.layout, name).place.left);
    assert_eq!(lefts, [0.0, 300.0, 300.0]);
    // Nobody saw that one anywhere, so it is no output.
    assert_eq!(read.layout.outputs, [output("LED", [1920, 1080], false)]);
    assert!(read.layout.spots.is_empty());
}

#[test]
fn names_are_there_only_once() {
    let two = [
        slice(("TV", [0.0, 0.0, 100.0, 100.0], [0.0, 0.0, 100.0, 100.0])),
        slice(("TV", [200.0, 0.0, 100.0, 100.0], [100.0, 0.0, 100.0, 100.0])),
    ];
    let file = preset(&[screen("A", NDI, &two), screen("A", NDI, &two[..1])]);
    let read = stage(&file).unwrap();
    assert_eq!(read.layout.check(), []);
    let names: Vec<_> = read.layout.panels.iter().map(|one| &*one.name).collect();
    assert_eq!(names, ["TV", "TV 2"]);
    let to: Vec<_> = (named(&read.layout, "TV").to.iter())
        .map(|to| &*to.output)
        .collect();
    assert_eq!(to, ["A", "A 2"]);
    assert_eq!(read.notes.len(), 2, "{:?}", read.notes);
}

/// A panel without its lower corners.
fn mask(invert: u8, enabled: u8) -> String {
    let outline = [
        [0, 0],
        [200, 0],
        [200, 100],
        [150, 100],
        [150, 200],
        [50, 200],
        [50, 100],
        [0, 100],
    ];
    let outline = outline
        .map(|[x, y]| format!(r#"<v x="{x}" y="{y}" />"#))
        .concat();
    let rect = corners([0.0, 0.0, 200.0, 200.0]);
    format!(
        r#"<SliceMask><Params name="Input Mask"><Param name="Enabled" value="{enabled}" />
        <Param name="Invert" value="{invert}" /></Params><ShapeObject><Rect>{rect}</Rect><Shape>
        <Contour closed="1"><points>{outline}</points><segments>LLLLLLLL</segments></Contour></Shape>
        </ShapeObject></SliceMask>"#
    )
}

#[test]
fn a_mask_is_the_shape_of_a_panel() {
    let shape = |mask: &str| {
        let whole = [0.0, 0.0, 200.0, 200.0];
        let one = slice_with(("LED", whole, whole), "", mask);
        let read = stage(&preset(&[screen("A", NDI, &[one])])).unwrap();
        assert_eq!(read.layout.check(), []);
        read.layout.panels[0].shape.clone()
    };
    let seen = shape(&mask(1, 1));
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0][3..5], [[0.75, 0.5], [0.75, 1.0]]);
    let hidden = shape(&mask(0, 1));
    assert_eq!((hidden.len(), &hidden[1]), (2, &seen[0]));
    assert_eq!(hidden[0], [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    assert!(shape(&mask(1, 0)).is_empty());
}

#[test]
fn what_cannot_be_taken_over_is_told() {
    let whole = [0.0, 0.0, 200.0, 100.0];
    let good = slice(("LED", whole, whole));
    let even = (0..16).map(|one| {
        let [x, y] = [one % 4, one / 4].map(|step| step as f32 / 3.0);
        [x * 200.0, y * 100.0]
    });
    let net = |move_one: f32| {
        let even = even.clone().enumerate();
        let points = even.map(|(index, [x, y])| {
            let y = if index == 5 { y + move_one } else { y };
            format!(r#"<v x="{x}" y="{y}" />"#)
        });
        let points: String = points.collect();
        format!("<Warper><BezierWarper><vertices>{points}</vertices></BezierWarper></Warper>")
    };
    let notes = |extra: String| {
        let read = stage(&preset(&[screen("A", NDI, &[good.clone(), extra])])).unwrap();
        (read.layout.panels.len(), read.notes)
    };
    let one = ("B", [300.0, 0.0, 200.0, 100.0], whole);
    let (panels, told) = notes(slice_with(one, "", &net(0.0)));
    assert_eq!((panels, told), (2, Vec::new()));
    let turned = slice(one).replacen(r#"<v x="0" y="0" />"#, r#"<v x="20" y="0" />"#, 1);
    for (what, panels, extra) in [
        ("ohnutý", 2, slice_with(one, "", &net(9.0))),
        ("skosený", 2, turned),
        (
            "vrstvu",
            1,
            slice_with(
                one,
                r#"<ParamChoice name="Input Source" value="3:33" />"#,
                "",
            ),
        ),
        (
            "Contrast",
            2,
            slice_with(one, r#"<ParamRange name="Contrast" value="0.1" />"#, ""),
        ),
        ("obdĺžnik", 1, slice(one).replace("Slice", "Polygon")),
        ("miesto", 1, slice(one).replace("OutputRect", "Other")),
    ] {
        let (found, told) = notes(extra);
        assert_eq!(found, panels, "{what}");
        assert!(
            told.len() == 1 && told[0].contains(what),
            "{what}: {told:?}"
        );
        assert!(told[0].contains("„B“"), "{told:?}");
    }
    let dark = preset(&[screen("A", NDI, &[good])]);
    let dark = dark.replace(
        r#"name="Opacity" value="1""#,
        r#"name="Opacity" value="0.5""#,
    );
    let told = stage(&dark).unwrap().notes;
    assert!(told.len() == 1 && told[0].contains("Opacity"), "{told:?}");
}

#[test]
fn another_file_is_refused() {
    assert!(matches!(stage("<a>"), Err(ArenaError::File(_))));
    let empty = preset(&[screen("Dummy", NOTHING, &[slice(VIEW[0])])]);
    assert!(matches!(stage(&empty), Err(ArenaError::Empty)));
}
