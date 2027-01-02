//! Presets of Arena's Advanced Output, as Arena writes them but with less around, and the stages of them.

use wall_arena::{ArenaError, stage};
use wall_core::{Layout, Output, Place, Tone};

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
        tone: Tone::USUAL,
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
    assert_eq!((stripe.tone.brightness, left.tone.brightness), (0.8, 1.0));
    // The one that showed people the stage still does. The others are as large as they were, also where a
    // slice goes over the edge: there Arena cut it too.
    assert_eq!(
        layout.outputs,
        [
            output("SDI 1", [1920, 1080], false),
            output("imag", [1280, 720], false),
            output("imag 2", [1280, 720], false),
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
    // The card has no size, and then either there is nothing on the view or not all of it.
    for (view, note) in [
        (&VIEW[..0], "nič z pódia neukazuje"),
        (&VIEW[..2], "nie sú všetky panely"),
    ] {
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
        assert_eq!(read.notes.len(), 2, "{:?}", read.notes);
        assert!(
            read.notes.iter().any(|one| one.contains(note)),
            "{:?}",
            read.notes
        );
    }
}

/// A picture of the stage need not be smaller both ways.
#[test]
fn a_view_shows_each_panel_narrower_or_lower() {
    let (wide, high) = ([0.0, 0.0, 800.0, 100.0], [0.0, 100.0, 100.0, 800.0]);
    let all = [
        slice(("pás", wide, [0.0, 0.0, 800.0, 100.0])),
        slice(("stĺp", high, [0.0, 200.0, 100.0, 800.0])),
    ];
    let view = [
        slice(("pás", wide, [0.0, 0.0, 500.0, 100.0])),
        slice(("stĺp", high, [600.0, 0.0, 100.0, 500.0])),
    ];
    let read = stage(&preset(&[
        screen("LED", NDI, &all),
        screen("pohľad", NDI, &view),
    ]));
    let layout = read.unwrap().layout;
    assert_eq!(
        layout.outputs,
        [
            output("LED", [1280, 720], false),
            output("pohľad", [1280, 720], true),
        ]
    );
    for (name, place) in [
        ("pás", [0.0, 0.0, 500.0, 100.0]),
        ("stĺp", [600.0, 0.0, 100.0, 500.0]),
    ] {
        assert_eq!(named(&layout, name).place, Place::from(place));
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
fn an_outline_is_in_parts_of_the_box_of_its_mask() {
    let shape = |[left, top, width, height]: [f32; 4]| {
        let outline = [[100, 50], [300, 50], [200, 150]]
            .map(|[x, y]| format!(r#"<v x="{x}" y="{y}" />"#))
            .concat();
        let rect = corners([left, top, width, height]);
        let mask = format!(
            "<SliceMask><ShapeObject><Rect>{rect}</Rect><Shape><Contour><points>{outline}</points>\
             </Contour></Shape></ShapeObject></SliceMask>"
        );
        let whole = [0.0, 0.0, 400.0, 400.0];
        let one = slice_with(("LED", whole, whole), "", &mask);
        let read = stage(&preset(&[screen("A", NDI, &[one])])).unwrap();
        read.layout.panels[0].shape.clone()
    };
    let triangle = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    assert_eq!(shape([100.0, 50.0, 200.0, 100.0]), [triangle]);
    // Of a box without a side nothing has parts.
    assert!(shape([100.0, 50.0, 0.0, 100.0]).is_empty());
    assert!(shape([100.0, 50.0, 200.0, 0.0]).is_empty());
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

/// Arena keeps what was set back to nothing with a little beside it.
#[test]
fn the_colours_of_a_slice_and_of_a_screen_are_taken_as_they_were() {
    let read = |value: &str| {
        let set = |name: &str| format!(r#"<ParamRange name="{name}" value="{value}" />"#);
        let all = ["Brightness", "Contrast", "Red", "Green", "Blue"]
            .map(set)
            .concat();
        let whole = [0.0, 0.0, 200.0, 100.0];
        let file = preset(&[screen(
            "A",
            NDI,
            &[slice_with(("LED", whole, whole), &all, "")],
        )]);
        let usual = r#"<ParamRange name="Opacity" value="1" />"#;
        let read = stage(&file.replacen(usual, &format!("{usual}{all}"), 1)).unwrap();
        assert_eq!((read.notes, read.layout.check()), (vec![], vec![]));
        let panel = named(&read.layout, "LED").tone;
        assert_eq!(read.layout.outputs[0].tone, panel);
        panel
    };
    let of = |by: f32, more: f32| Tone {
        brightness: by,
        contrast: by,
        colour: [more; 3],
    };
    assert_eq!(read("0.001"), Tone::USUAL);
    assert_eq!(read("-0.001"), Tone::USUAL);
    assert_eq!(read("0.2"), of(1.2, 0.2));
    assert_eq!(read("-0.0596"), of(0.94, -0.06));
    assert_eq!(read("-1"), of(0.0, -1.0));
    // It cannot be, but the stage has to be one that can.
    assert_eq!(read("1.5"), of(2.0, 1.0));
}

/// A wall and a television beside it that look alike only when each gets its own colours.
#[test]
fn the_same_slice_with_other_colours_is_a_panel_of_its_own() {
    let whole = [0.0, 0.0, 200.0, 100.0];
    let blue = r#"<ParamRange name="Blue" value="0.1" />"#;
    let on = |name: &str, settings: &str| {
        screen(
            name,
            NDI,
            &[slice_with(("LED", whole, whole), settings, "")],
        )
    };
    let read = stage(&preset(&[on("A", ""), on("B", blue), on("C", "")])).unwrap();
    let panels = read.layout.panels.iter();
    let panels = panels.map(|panel| {
        let to: Vec<_> = panel.to.iter().map(|to| &*to.output).collect();
        (&*panel.name, to.concat(), panel.tone.colour[2])
    });
    let panels: Vec<_> = panels.collect();
    assert_eq!(
        panels,
        [("LED", "AC".into(), 0.0), ("LED 2", "B".into(), 0.1)]
    );
    assert!(read.notes.len() == 1 && read.notes[0].contains("„LED 2“"));
}

#[test]
fn another_file_is_refused() {
    assert!(matches!(stage("<a>"), Err(ArenaError::File(_))));
    let layer = r#"<ParamChoice name="Input Source" value="3:33" />"#;
    let empty = preset(&[screen("VJ", NDI, &[slice_with(VIEW[0], layer, "")])]);
    assert!(matches!(stage(&empty), Err(ArenaError::Empty)));
}

/// The corners of a box that was turned so many quarters with the clock.
fn turned(place: [f32; 4], quarters: usize) -> String {
    let upright = corners(place);
    let mut corners: Vec<&str> = upright.split_inclusive("/>").collect();
    corners.rotate_left(quarters);
    corners.concat()
}

/// Televisions that hang on their side and upside down, and a picture of all of them that is upright.
#[test]
fn a_panel_hangs_as_its_slice_was_turned() {
    let from = [[0.0, 0.0, 160.0, 90.0], [200.0, 0.0, 90.0, 160.0]];
    let whole = [0.0, 0.0, 1280.0, 720.0];
    let television = |name: &str, number: usize, quarters: usize| {
        let one = slice((name, from[number], whole));
        one.replace(&corners(from[number]), &turned(from[number], quarters))
    };
    let all = [("A", 0, 2), ("B", 1, 1), ("C", 1, 3), ("D", 0, 0)];
    let mut screens: Vec<String> = all
        .iter()
        .map(|(name, number, quarters)| {
            screen(
                &format!("TV {name}"),
                NDI,
                &[television(name, *number, *quarters)],
            )
        })
        .collect();
    // The slice of it was turned, and its place in the output as well.
    let same = television("A", 0, 2).replace(&corners(whole), &turned(from[0], 2));
    screens.push(screen("všetky", NDI, &[same]));
    let read = stage(&preset(&screens)).unwrap();
    assert_eq!(read.notes, [""; 0]);
    assert_eq!(read.layout.check(), []);
    for (name, number, quarters) in all {
        let panel = named(&read.layout, name);
        assert_eq!(panel.place, Place::from(from[number]), "{name}");
        assert_eq!(panel.to[0].turn.degrees(), quarters as f32 * 90.0, "{name}");
        assert_eq!(panel.to[0].at, Place::from(whole), "{name}");
    }
    let to = &named(&read.layout, "A").to[1];
    assert_eq!((to.turn.degrees(), to.at), (0.0, Place::from(from[0])));
    // One hung a little askew, and its picture was laid so that nobody sees it: of the stage it has what is
    // behind it, or its points were turned the other way.
    let near = |found: [f32; 2], wanted: [f32; 2]| {
        let is_near = found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.11);
        assert!(is_near, "{found:?} {wanted:?}");
    };
    let askew = [[969.4, 546.7], [17.4, 563.3], [8.0, 28.3], [960.0, 11.7]];
    let askew = askew
        .map(|[x, y]| format!(r#"<v x="{x}" y="{y}" />"#))
        .concat();
    let one = slice(("E", whole, whole)).replacen(&corners(whole), &askew, 1);
    let read = stage(&preset(&[screen("TV", NDI, &[one])])).unwrap();
    assert_eq!(read.notes, [""; 0]);
    let panel = named(&read.layout, "E");
    near([panel.place.width, panel.place.height], [952.1, 535.1]);
    near([panel.place.left, panel.place.top], [12.7, 20.0]);
    near([panel.to[0].turn.degrees(), 0.0], [179.0, 0.0]);
    let [first, right, down, last] = [
        [-10.0, 10.0],
        [1920.0, -10.0],
        [0.0, 1090.0],
        [1930.0, 1070.0],
    ];
    let net = (0..16).map(|one| {
        let [x, y] = [one % 4, one / 4].map(|step| step as f32 / 3.0);
        let [x, y] = [0, 1].map(|side| {
            let upper = first[side] + (right[side] - first[side]) * x;
            let lower = down[side] + (last[side] - down[side]) * x;
            upper + (lower - upper) * y
        });
        format!(r#"<v x="{x}" y="{y}" />"#)
    });
    let net = net.collect::<String>();
    let net = format!("<Warper><BezierWarper><vertices>{net}</vertices></BezierWarper></Warper>");
    let one = slice_with(("E", from[0], [-10.0, -10.0, 1940.0, 1100.0]), "", &net);
    let read = stage(&preset(&[screen("TV", SDI, &[one])])).unwrap();
    assert_eq!(read.notes.len(), 1, "{:?}", read.notes);
    let to = &named(&read.layout, "E").to[0];
    assert_eq!(to.at, Place::from([-5.0, 0.0, 1930.0, 1080.0]));
    near([to.turn.degrees(), 0.0], [0.6, 0.0]);
    // Left and right the other way round is no turn.
    let [one, two, three, four] = [[1280, 0], [0, 0], [0, 720], [1280, 720]]
        .map(|[x, y]| format!(r#"<v x="{x}" y="{y}" />"#));
    let mirrored = [one, two, three, four].concat();
    let one = slice(("F", whole, whole)).replacen(&corners(whole), &mirrored, 1);
    for file in [
        one,
        slice_with(
            ("F", whole, whole),
            r#"<Param name="Flip" value="1" />"#,
            "",
        ),
    ] {
        let read = stage(&preset(&[screen("TV", NDI, &[file])])).unwrap();
        assert!(named(&read.layout, "F").to[0].turn.is_none());
        let [note] = &read.notes[..] else {
            panic!("{:?}", read.notes)
        };
        assert!(note.contains("zrkadlovo"), "{note}");
    }
}

#[test]
fn what_is_switched_off_shows_nothing() {
    let off = |one: String| {
        one.replacen(
            r#"name="Enabled" value="1""#,
            r#"name="Enabled" value="0""#,
            1,
        )
    };
    let whole = [0.0, 0.0, 200.0, 100.0];
    let [led, place] = ["LED", "Left Dummy"].map(|name| slice((name, whole, whole)));
    let gone = screen("starý", NDI, std::slice::from_ref(&led)).replacen(
        r#"<Param name="Name" value="starý" />"#,
        r#"<Param name="Name" value="starý" /><Param name="Enabled" value="0" />"#,
        1,
    );
    let file = preset(&[
        screen("A", NDI, &[led.clone(), off(place)]),
        screen("B", NDI, &[off(led)]),
        gone,
    ]);
    let read = stage(&file).unwrap();
    assert_eq!(read.layout.outputs, [output("A", [1280, 720], false)]);
    let to: Vec<_> = (named(&read.layout, "LED").to.iter())
        .map(|to| &*to.output)
        .collect();
    assert_eq!(to, ["A"]);
    // Names of places for logos are kept there.
    let spots: Vec<_> = read.layout.spots.iter().map(|one| &*one.name).collect();
    assert_eq!(spots, ["Left Dummy"]);
    let [empty, gone] = &read.notes[..] else {
        panic!("{:?}", read.notes)
    };
    assert!(empty.contains("„B“ nič z pódia neukazuje"), "{empty}");
    assert!(gone.contains("„starý“ bol v Arene vypnutý"), "{gone}");
}

/// On another computer Arena forgets the card, and the file is kept so.
#[test]
fn outputs_without_their_card_are_still_outputs() {
    let monitor = |number: usize| {
        let left = number as f32 * 860.0;
        let one = slice((
            &format!("časť {number}"),
            [left, 0.0, 860.0, 360.0],
            [0.0, 0.0, 2560.0, 1080.0],
        ));
        screen(&format!("M {number}"), NOTHING, &[one])
    };
    let read = stage(&preset(&[0, 1, 2].map(monitor))).unwrap();
    assert_eq!(read.layout.size, [2580.0, 360.0]);
    let outputs = ["M 0", "M 1", "M 2"].map(|name| output(name, [2560, 1080], false));
    assert_eq!(read.layout.outputs, outputs);
    assert!(read.layout.spots.is_empty());
    assert!(read.notes.len() == 1 && read.notes[0].contains("nemajú v súbore kartu"));
}

/// A television cuts some points from every edge, so its picture was made larger on purpose. And one that
/// is on a second output a little beside is still the same one, and no view of the stage.
#[test]
fn an_output_does_not_grow_with_what_goes_over_both_edges() {
    let over = slice((
        "TV",
        [0.0, 0.0, 952.0, 535.0],
        [-10.0, -10.0, 1940.0, 1100.0],
    ));
    let other = slice((
        "LED",
        [1000.0, 0.0, 952.0, 535.0],
        [0.0, 0.0, 1920.0, 1152.0],
    ));
    let again = slice(("TV", [4.0, 5.0, 952.0, 535.0], [0.0, 0.0, 952.0, 535.0]));
    let file = preset(&[
        screen("TV", SDI, &[over]),
        screen("LED", SDI, std::slice::from_ref(&other)),
        screen("LED 2", NDI, &[other]),
        screen("obe", NDI, &[again]),
    ]);
    let read = stage(&file).unwrap();
    assert_eq!(
        read.layout.outputs,
        [
            output("TV", [1920, 1080], false),
            output("LED", [1920, 1152], false),
            output("LED 2", [1280, 720], false),
            output("obe", [1280, 720], false),
        ]
    );
    assert_eq!(read.layout.panels.len(), 2);
    assert_eq!(read.layout.cut()[0], ("TV", "TV"));
    assert_eq!(read.notes.len(), 2, "{:?}", read.notes);
}

/// Twice as dark: the output and the panel on it.
#[test]
fn an_output_and_a_panel_on_it_are_darker_each_by_itself() {
    let whole = [0.0, 0.0, 200.0, 100.0];
    let darker = r#"<ParamRange name="Brightness" value="-0.2" />"#;
    let file = preset(&[screen(
        "A",
        NDI,
        &[slice_with(("LED", whole, whole), darker, "")],
    )]);
    let file = file.replacen(
        r#"<ParamRange name="Opacity" value="1" />"#,
        r#"<ParamRange name="Opacity" value="1" /><ParamRange name="Brightness" value="-0.5" />"#,
        1,
    );
    let read = stage(&file).unwrap();
    let tones = [named(&read.layout, "LED").tone, read.layout.outputs[0].tone];
    assert_eq!(tones.map(|tone| tone.brightness), [0.8, 0.5]);
    assert_eq!(read.notes, [""; 0]);
}
