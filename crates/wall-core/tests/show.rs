//! Scenes and styles that people change together.

use std::collections::BTreeMap;
use wall_core::{
    Bloom, Change, Clear, Coarse, Colour, Days, Element, Gradient, Grain, Layer, Layout, Look,
    OfLayer, Outline, Paint, Prepared, Scene, Shadow, Shape, Show, Source, Style, Swap, Sweep,
    Vignette, Words, Wrong, behind, in_order, is_key, key_for,
};

const LOOK: &str = "[style.nadpis]\nfont = \"a.ttf\"\nsize = 90\n";

fn style(size: f32) -> Style {
    let look: Look = toml::from_str(LOOK).unwrap();
    Style {
        size,
        ..look.styles["nadpis"].clone()
    }
}

fn element(name: &str, source: Source) -> Element {
    let has_letters = matches!(source, Source::Text(_) | Source::Words(_));
    let place = [0.0, 0.0, 860.0, 360.0].into();
    Element {
        style: has_letters.then(|| "nadpis".into()),
        ..Element::new(name, source, place)
    }
}

fn text(name: &str) -> Element {
    element(name, Source::Text(name.into()))
}

fn scene(name: &str, elements: Vec<Element>) -> Scene {
    Scene {
        name: name.into(),
        fade: 1.5,
        order: 0,
        layer: String::new(),
        elements,
    }
}

fn show() -> Show {
    let scenes = ["kazen", "krst"].map(|key| (key.to_string(), scene(key, vec![text("nazov")])));
    Show {
        scenes: scenes.into(),
        look: toml::from_str(LOOK).unwrap(),
        layers: Vec::new(),
    }
}

fn names<const N: usize>(all: [(&str, &str); N]) -> BTreeMap<String, String> {
    all.map(|(new, old)| (new.into(), old.into())).into()
}

#[test]
fn what_is_different_makes_the_other_show_again() {
    let was = show();
    assert!(was.since(&was).is_empty());
    let mut now = was.clone();
    now.scenes.remove("krst");
    now.scenes.insert("svadba".into(), scene("Svadba", vec![]));
    now.scenes.get_mut("kazen").unwrap().fade = 3.0;
    now.look.styles.insert("malé".into(), style(40.0));
    let change = now.since(&was);
    let keys: Vec<_> = change.scenes.keys().collect();
    assert_eq!(keys, ["kazen", "krst", "svadba"]);
    assert_eq!(change.scenes["krst"].to, None);
    assert_eq!(change.scenes["svadba"].was, None);
    assert_eq!(change.styles.len(), 1);
    assert_eq!(was.with(&change), Ok(now.clone()));
    // Who asks for it twice has it.
    assert_eq!(now.with(&change), Ok(now.clone()));
    let text = serde_json::to_string(&change).unwrap();
    assert_eq!(serde_json::from_str::<Change>(&text).unwrap(), change);
    assert!(!change.is_empty());
    assert_eq!(
        serde_json::from_str::<Change>("{}").unwrap(),
        Change::default()
    );
}

#[test]
fn scenes_come_in_their_order_and_then_by_their_keys() {
    let of = |order| Scene {
        order,
        ..scene("x", vec![])
    };
    let scenes = [("b", 5), ("c", 1), ("a", 5)].map(|(key, order)| (key.into(), of(order)));
    let scenes = BTreeMap::from(scenes);
    let keys = in_order(&scenes).into_iter().map(|(key, _)| key);
    assert_eq!(keys.collect::<Vec<_>>(), ["c", "a", "b"]);
}

#[test]
fn nobody_takes_away_what_somebody_else_has_made() {
    let was = show();
    let mut mine = was.clone();
    mine.scenes.get_mut("kazen").unwrap().fade = 3.0;
    let mine = mine.since(&was);
    let mut theirs = was.clone();
    theirs.scenes.get_mut("krst").unwrap().fade = 2.0;
    let both = theirs.with(&mine).unwrap();
    assert_eq!(
        (both.scenes["kazen"].fade, both.scenes["krst"].fade),
        (3.0, 2.0)
    );
    theirs.scenes.get_mut("kazen").unwrap().fade = 2.0;
    assert_eq!(theirs.with(&mine), Err("kazen".into()));
    theirs.scenes.remove("kazen");
    assert_eq!(theirs.with(&mine), Err("kazen".into()));
    let new = Swap {
        to: Some(style(40.0)),
        was: None,
    };
    let new = Change {
        styles: [("nadpis".into(), new)].into(),
        ..Change::default()
    };
    assert_eq!(was.with(&new), Err("nadpis".into()));
}

#[test]
fn only_what_was_not_wrong_before_is_worse() {
    let hall = Layout::default();
    let mut was = show();
    was.scenes.get_mut("krst").unwrap().elements[0].style = Some("nie je".into());
    let mut now = was.clone();
    now.scenes.get_mut("krst").unwrap().name = "Krst".into();
    assert_eq!(now.worse(&was, &hall), []);
    now.look.styles.clear();
    let style = Wrong::Style("nazov".into(), "nadpis".into());
    assert_eq!(now.worse(&was, &hall), [("kazen", style)]);
    now = was.clone();
    now.scenes
        .insert("nova".into(), scene(" ", vec![text(""), text("")]));
    assert_eq!(
        now.worse(&was, &hall),
        [
            ("nova", Wrong::NoName),
            ("nova", Wrong::Nameless),
            ("nova", Wrong::Nameless)
        ]
    );
}

/// What a number without an end does to the picture nobody has to find out on the wall.
#[test]
fn a_number_that_nobody_can_draw_with_is_wrong() {
    let plain = Paint::default();
    let shadow = Shadow {
        right: -4.0,
        down: 5.0,
        blur: 6.0,
        colour: Colour([0; 3]),
        share: 0.5,
    };
    let dark = Vignette {
        from: 0.4,
        to: 1.0,
        share: 0.5,
        clears: true,
        corners: 0.0,
        at: Vignette::SIDES,
    };
    let is_wrong = |paint: Paint| {
        let element = Element {
            paint,
            ..text("nazov")
        };
        let look: Look = toml::from_str(LOOK).unwrap();
        scene("x", vec![element]).check(&look, &Layout::default()) == [Wrong::Paint("nazov".into())]
    };
    let paints = |number: f32| {
        [
            Paint {
                brightness: number,
                ..plain.clone()
            },
            Paint {
                contrast: number,
                ..plain.clone()
            },
            Paint {
                saturation: number,
                ..plain.clone()
            },
            Paint {
                blur: number,
                ..plain.clone()
            },
            Paint {
                soft: [0.0, 0.0, number, 0.0],
                ..plain.clone()
            },
            Paint {
                shadow: Some(Shadow {
                    blur: number,
                    ..shadow
                }),
                ..plain.clone()
            },
            Paint {
                shadow: Some(Shadow {
                    share: number,
                    ..shadow
                }),
                ..plain.clone()
            },
            Paint {
                second_shadow: Some(Shadow {
                    blur: number,
                    ..shadow
                }),
                ..plain.clone()
            },
            Paint {
                vignette: Some(Vignette {
                    from: number,
                    ..dark
                }),
                ..plain.clone()
            },
            Paint {
                vignette: Some(Vignette { to: number, ..dark }),
                ..plain.clone()
            },
            Paint {
                vignette: Some(Vignette {
                    share: number,
                    ..dark
                }),
                ..plain.clone()
            },
        ]
    };
    assert!(paints(2.0).into_iter().all(|paint| !is_wrong(paint)));
    for bad in [-0.1, f32::NAN, f32::INFINITY, 20_000.0] {
        assert!(paints(bad).into_iter().all(is_wrong), "{bad}");
    }
    // Along the sides it can begin before the middle.
    let along = |corners: f32, from: f32, left: f32| Paint {
        vignette: Some(Vignette {
            from,
            corners,
            at: [left, 0.0, 1.0, 1.0],
            ..dark
        }),
        ..plain.clone()
    };
    assert!(!is_wrong(along(0.6, -3.0, -2.0)));
    assert!(is_wrong(along(0.0, -3.0, -2.0)));
    for (corners, from, left) in [
        (-0.6, 0.0, 0.0),
        (f32::NAN, 0.0, 0.0),
        (0.6, -2_000.0, 0.0),
        (0.6, 0.0, f32::NAN),
        (0.6, 0.0, -2_000.0),
    ] {
        assert!(
            is_wrong(along(corners, from, left)),
            "{corners} {from} {left}"
        );
    }
    let light = |at: f32, [trail, least]: [f32; 2], left: f32| Paint {
        sweep: Some(Sweep {
            at,
            trail,
            least,
            around: [left, 0.5],
        }),
        ..plain.clone()
    };
    assert!(!is_wrong(light(-720.0, [0.0, 1.0], -3.0)));
    for paint in [
        light(f32::INFINITY, [0.5, 0.5], 0.5),
        light(0.0, [1.1, 0.5], 0.5),
        light(0.0, [0.5, -0.1], 0.5),
        light(0.0, [0.5, 0.5], f32::NAN),
        light(0.0, [0.5, 0.5], 2_000.0),
    ] {
        assert!(is_wrong(paint.clone()), "{paint:?}");
    }
    for bad in [-20_000.0, f32::NAN, 20_000.0] {
        for (right, down) in [(bad, 0.0), (0.0, bad)] {
            let shadow = Some(Shadow {
                right,
                down,
                ..shadow
            });
            assert!(
                is_wrong(Paint {
                    shadow,
                    ..plain.clone()
                }),
                "{bad}"
            );
        }
    }
    assert!(!is_wrong(Paint {
        shadow: Some(shadow),
        ..plain.clone()
    }));
    let of = |hue, invert| Paint {
        hue,
        invert,
        ..plain.clone()
    };
    assert!(!is_wrong(of(-720.0, [0.0, 1.0, 0.5])));
    for paint in [
        of(f32::NAN, [0.0; 3]),
        of(0.0, [0.0, 1.1, 0.0]),
        of(0.0, [0.0, 0.0, -0.1]),
    ] {
        assert!(is_wrong(paint.clone()), "{paint:?}");
    }
}

#[test]
fn an_effect_has_numbers_that_can_be_drawn() {
    let is_right = |change: &dyn Fn(&mut Paint)| {
        let mut element = text("nazov");
        change(&mut element.paint);
        let look: Look = toml::from_str(LOOK).unwrap();
        let wrong = scene("x", vec![element]).check(&look, &Layout::default());
        assert!(wrong.is_empty() || wrong == [Wrong::Paint("nazov".into())]);
        wrong.is_empty()
    };
    let bloom = Bloom {
        from: 0.5,
        blur: 20.0,
        share: 500.0,
    };
    let coarse = Coarse {
        across: 20.0,
        down: 300.0,
        step: 2.0,
        width: 0.2,
    };
    let grain = Grain {
        across: 20.0,
        down: 300.0,
        grey: 1.0,
        light: 3.0,
    };
    type To = fn(&mut Paint, f32);
    // How each is set, the least and the most of it.
    let all: [(To, f32, f32); 16] = [
        (|paint, to| paint.vivid = to, 0.0, 10.0),
        (|paint, to| paint.vibrance = to, -1.0, 1.0),
        (
            |paint, from| paint.clear = Some(Clear { from, to: 1.0 }),
            -1_000.0,
            1_000.0,
        ),
        (
            |paint, to| paint.clear = Some(Clear { from: 0.0, to }),
            -1_000.0,
            1_000.0,
        ),
        (
            |paint, to| paint.bloom.as_mut().unwrap().from = to,
            0.0,
            1.0,
        ),
        (
            |paint, to| paint.bloom.as_mut().unwrap().blur = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.bloom.as_mut().unwrap().share = to,
            0.0,
            1_000.0,
        ),
        (
            |paint, to| paint.coarse.as_mut().unwrap().across = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.coarse.as_mut().unwrap().down = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.coarse.as_mut().unwrap().step = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.coarse.as_mut().unwrap().width = to,
            0.0,
            1.0,
        ),
        (
            |paint, to| paint.grain.as_mut().unwrap().across = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.grain.as_mut().unwrap().down = to,
            0.0,
            10_000.0,
        ),
        (
            |paint, to| paint.grain.as_mut().unwrap().grey = to,
            0.0,
            1.0,
        ),
        (
            |paint, to| paint.grain.as_mut().unwrap().light = to,
            0.0,
            10.0,
        ),
        (|paint, to| paint.brightness = to, 0.0, 10.0),
    ];
    for (at, (set, least, most)) in all.into_iter().enumerate() {
        let with = |to: f32| {
            is_right(&|paint| {
                (paint.bloom, paint.coarse) = (Some(bloom), Some(coarse));
                paint.grain = Some(grain);
                set(paint, to);
            })
        };
        assert!(with(least) && with(most), "{at}");
        for bad in [least - 0.1, most + 0.1, f32::NAN] {
            assert!(!with(bad), "{at}: {bad}");
        }
    }
    for (count, is) in [(0, true), (1, false), (2, true), (9, true), (10, false)] {
        let palette = vec![Colour([1, 2, 3]); count];
        assert_eq!(is_right(&|paint| paint.palette = palette.clone()), is);
    }
}

#[test]
fn a_gradient_that_goes_nowhere_is_named() {
    let is_right = |turn: f32| {
        let gradient = Gradient {
            from: Colour([0; 3]),
            to: Colour([255; 3]),
            turn,
            round: false,
        };
        let element = element("prechod", Source::Gradient(gradient));
        let look: Look = toml::from_str(LOOK).unwrap();
        scene("x", vec![element]).check(&look, &Layout::default())
    };
    assert_eq!(is_right(-500.0), []);
    assert_eq!(is_right(f32::INFINITY), [Wrong::Paint("prechod".into())]);
}

#[test]
fn a_shape_that_nobody_would_see_is_named() {
    let is_right = |shape: Shape| {
        let element = element("tvar", Source::Shape(shape));
        let look: Look = toml::from_str(LOOK).unwrap();
        let wrong = scene("x", vec![element]).check(&look, &Layout::default());
        assert!(wrong.is_empty() || wrong == [Wrong::Paint("tvar".into())]);
        wrong.is_empty()
    };
    let colour = Colour([1, 2, 3]);
    let full = Shape {
        colour: Some(colour),
        ..Shape::default()
    };
    let edge = |width| Shape {
        outline: Some(Outline { width, colour }),
        ..Shape::default()
    };
    assert!(is_right(full) && is_right(edge(0.5)));
    assert!(!is_right(Shape::default()) && !is_right(edge(0.0)));
    for odd in [-1.0, f32::NAN, 10_001.0] {
        assert!(!is_right(Shape { round: odd, ..full }), "{odd}");
        assert!(!is_right(Shape { rough: odd, ..full }), "{odd}");
        let outline = edge(odd).outline;
        assert!(!is_right(Shape { outline, ..full }), "{odd}");
    }
    let (round, rough) = (10_000.0, 10_000.0);
    assert!(is_right(Shape {
        round,
        rough,
        ..full
    }));
}

#[test]
fn something_of_a_cropped_picture_has_to_stay() {
    let is_right = |crop: [f32; 4]| {
        let element = Element {
            crop,
            ..element("film", Source::File("a.mov".into()))
        };
        let look: Look = toml::from_str(LOOK).unwrap();
        let wrong = scene("x", vec![element]).check(&look, &Layout::default());
        assert!(wrong.is_empty() || wrong == [Wrong::Paint("film".into())]);
        wrong.is_empty()
    };
    assert!(is_right([0.25, 0.9, 0.5, 0.0]) && is_right([0.99, 0.0, 0.0, 0.99]));
    for wrong in [
        [0.5, 0.0, 0.5, 0.0],
        [0.0, 0.995, 0.0, 0.0],
        [-0.1, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, -0.1],
        [f32::NAN, 0.0, 0.0, 0.0],
    ] {
        assert!(!is_right(wrong), "{wrong:?}");
    }
}

#[test]
fn a_new_scene_has_a_key_that_is_a_good_name_for_a_file() {
    let free = |_: &str| false;
    for (name, key) in [
        ("Kázeň", "kazen"),
        (
            "  Ľúbezný ŠŤASTNÝ deň — 24.12. ",
            "lubezny-stastny-den-24-12",
        ),
        ("YT (fast)", "yt-fast"),
        ("áäčďéěíĺľňóôöőŕřšťúůüűýž", "aacdeeillnoooorrstuuuuyz"),
        ("", "scena"),
        ("你好", "scena"),
        ("CON", "scena-con"),
        ("lpt1", "scena-lpt1"),
        ("lpt10", "lpt10"),
    ] {
        assert_eq!(key_for(name, free), key, "{name}");
    }
    let long = key_for(&"a b".repeat(100), free);
    assert!(is_key(&long) && long.len() > 40, "{long}");
    let taken = ["kazen", "kazen-2"];
    let key = key_for("Kázeň", |key| taken.contains(&key));
    assert_eq!(key, "kazen-3");
    let long = "x".repeat(200);
    let key = key_for(&long, |key| !key.ends_with("-12"));
    assert!(is_key(&key), "{key}");
}

#[test]
fn what_is_no_name_for_a_file_is_no_key() {
    for key in ["kazen", "yt-fast", "5min", "com", "com0", "com10", "null"] {
        assert!(is_key(key), "{key}");
    }
    let long = "x".repeat(61);
    for key in [
        "", "-a", "Kazen", "kázeň", "a b", "a/b", "..", "a.b", "con", "nul", "aux", "prn", "com1",
        "lpt9", &long,
    ] {
        assert!(!is_key(key), "{key}");
    }
    assert!(is_key(&long[..60]));
}

#[test]
fn a_picture_while_somebody_changes_it_has_what_is_there_at_the_same_time() {
    let words = |name: &str, words| element(name, Source::Words(words));
    let live = |name: &str| element(name, Source::Live(name.into()));
    let hides = Element {
        gives_way: true,
        ..text("nazov")
    };
    let all = scene(
        "x",
        vec![
            live("klip"),
            element("kamera", Source::Ndi("CAM1 (usb)".into())),
            hides,
            text("adresa"),
            words("verš", Words::Verse),
            words("miesto", Words::VersePlace),
            words("pieseň", Words::Title),
            words("riadok", Words::LineSk),
            words("čas", Words::Countdown),
        ],
    );
    let seen = |chosen: Option<&str>| {
        let sample = all.sample(chosen);
        assert_eq!(sample.name, all.name);
        let names = sample.elements.iter().map(|one| one.name.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(seen(None), ["nazov", "adresa"]);
    assert_eq!(seen(Some("adresa")), ["nazov", "adresa"]);
    assert_eq!(seen(Some("klip")), ["klip", "nazov", "adresa"]);
    assert_eq!(seen(Some("miesto")), ["adresa", "verš", "miesto"]);
    assert_eq!(
        seen(Some("riadok")),
        ["nazov", "adresa", "pieseň", "riadok"]
    );
    assert_eq!(seen(Some("čas")), ["nazov", "adresa", "čas"]);
    let sample = all.sample(Some("čas"));
    assert_eq!(sample.elements[2].source, Source::Text("05:00".into()));
    assert_eq!(sample.elements[2].style.as_deref(), Some("nadpis"));
    let mut empty = all.clone();
    empty.elements[2].source = Source::Text(" ".into());
    empty.elements[3].source = Source::Text(String::new());
    let shown = empty.sample(Some("nazov")).elements;
    assert_eq!(shown[0].source, Source::Text("nazov".into()));
    assert_eq!(shown[1].source, Source::Text(String::new()));
    let field = &all.sample(Some("klip")).elements[0];
    assert!(matches!(field.source, Source::Colour(_)), "{field:?}");
    let samples: std::collections::BTreeSet<_> =
        Words::ALL.iter().map(|one| one.sample()).collect();
    assert_eq!(samples.len(), Words::ALL.len());
    assert!(!samples.contains(""));
}

#[test]
fn what_was_chosen_goes_with_the_new_name() {
    let chosen = |all: [(&str, &str); 3]| Prepared([("kazen".into(), names(all))].into());
    let [one, other, third] = ["2027-01-03", "2027-01-10", "2027-01-17"].map(|day| day.parse());
    let (one, other, third) = (one.unwrap(), other.unwrap(), third.unwrap());
    let krst = Prepared([("krst".into(), names([("nazov", "KRST")]))].into());
    let mut days: Days = [
        (one, chosen([("nazov", "A"), ("film", "a.mov"), ("x", "1")])),
        (other, krst.clone()),
        (third, chosen([("y", "2"), ("z", "3"), ("x", "1")])),
    ]
    .into_iter()
    .collect();
    // Two that change their names with each other, and one that had a name that is free now.
    let new = names([("film", "nazov"), ("nazov", "film"), ("nadpis", "x")]);
    assert_eq!(days.rename("kazen", &new), [one, third]);
    let now = chosen([("nazov", "a.mov"), ("film", "A"), ("nadpis", "1")]);
    assert_eq!(days.0[&one], now);
    assert_eq!(days.0[&other], krst);
    let now = chosen([("y", "2"), ("z", "3"), ("nadpis", "1")]);
    assert_eq!(days.0[&third], now);
    assert_eq!(days.rename("nie je", &new), []);
    // Whose choice has gone with its name already keeps it, also when somebody says so once more.
    let once = names([("nadpis", "x")]);
    assert_eq!(days.rename("kazen", &once), []);
    assert_eq!(days.0[&third], now);
}

#[test]
fn a_scene_knows_the_new_names_of_the_stage() {
    let on = |all: [&str; 2]| all.map(String::from).to_vec();
    let mut one = text("a");
    one.on = on(["stred", "krídla"]);
    let mut other = text("b");
    other.arranged = Some("dva razy".into());
    let mut is = scene("Kázeň", vec![one, other, text("stred")]);
    let new = names([
        ("stred", "krídla"),
        ("krídla", "stred"),
        ("raz", "dva razy"),
    ]);
    is.rename_places(&new);
    assert_eq!(is.elements[0].on, on(["krídla", "stred"]));
    assert_eq!(is.elements[1].arranged.as_deref(), Some("raz"));
    // Elements are no places.
    assert_eq!(is.elements[2], text("stred"));
}

/// So a copy of a scene is what people see of it, and not what it was when it was made.
#[test]
fn the_choice_of_a_day_can_become_the_usual_one() {
    let day = "2027-01-03".parse().unwrap();
    let chosen = Prepared([("kazen".into(), names([("nazov", "MIER"), ("iny", "X")]))].into());
    let days: Days = [(day, chosen)].into_iter().collect();
    let prepared = Element {
        prepared: true,
        ..text("nazov")
    };
    let of = element("tieň", Source::FilmOf("nazov".into()));
    let kazen = scene("Kázeň", vec![prepared, text("iny"), of.clone()]);
    let now = days.usual(day, "kazen", &kazen);
    assert_eq!(now.elements[0].source, Source::Text("MIER".into()));
    assert!(now.elements[0].prepared);
    assert_eq!(now.elements[1], kazen.elements[1]);
    assert_eq!(now.elements[2], of);
}

fn layer(key: &str, name: &str) -> Layer {
    Layer {
        key: key.into(),
        name: name.into(),
        ..Layer::default()
    }
}

/// An element with the picture of this layer.
fn of_layer(name: &str, key: &str) -> Element {
    let of = OfLayer {
        key: key.into(),
        part: None,
    };
    element(name, Source::Layer(of))
}

#[test]
fn a_scene_can_show_all_layers_but_those_that_show_its_own() {
    let mut is = show();
    let layout = Layout::default();
    is.layers = vec![layer("dole", "Dole"), layer("hore", "Hore")];
    let shows = |own: &str, shown: &str| Scene {
        layer: own.into(),
        ..scene("Mená", vec![of_layer("kópia", shown)])
    };
    let wrong = |is: &Show, own: &str, shown: &str| is.check(&shows(own, shown), &layout);
    let round = |layer: &str| vec![Wrong::Round("kópia".into(), layer.into())];
    for (own, shown) in [
        ("hore", "dole"),
        ("hore", ""),
        ("dole", "hore"),
        ("", "hore"),
    ] {
        assert_eq!(wrong(&is, own, shown), [], "{own} {shown}");
    }
    assert_eq!(wrong(&is, "hore", "hore"), round("Hore"));
    assert_eq!(wrong(&is, "", ""), round(""));
    let unknown = [Wrong::Unknown("kópia".into(), "iná".into())];
    assert_eq!(wrong(&is, "hore", "iná"), unknown);
    // Another scene shows it, and now it would go round, also over one between them.
    is.scenes.insert("a".into(), shows("hore", ""));
    assert_eq!(wrong(&is, "", "hore"), round("Hore"));
    assert_eq!(wrong(&is, "dole", "hore"), []);
    is.scenes.insert("b".into(), shows("dole", "hore"));
    assert_eq!(wrong(&is, "", "dole"), round("Dole"));
    assert_eq!(wrong(&is, "hore", "dole"), round("Dole"));
    // A scene whose layer is gone is in none.
    is.scenes.insert("b".into(), shows("niet", "dole"));
    assert_eq!(wrong(&is, "dole", "hore"), round("Hore"));
    assert!(is.shows("hore", "dole") && is.shows("dole", "dole"));
    assert!(!is.shows("dole", "hore") && !is.shows("hore", "iná") && !is.shows("iná", "iná"));
}

#[test]
fn for_its_picture_a_scene_needs_the_first_scene_of_each_layer_that_it_shows() {
    let in_layer = |layer: &str, elements| Scene {
        layer: layer.into(),
        ..scene("A", elements)
    };
    let layers = ["a", "b", "c"].map(|key| layer(key, key));
    let plain = || vec![element("film", Source::File("a.mov".into()))];
    let ground = in_layer("", plain());
    let lost = in_layer("niet", plain());
    let first = in_layer("a", vec![of_layer("dno", "")]);
    let second = in_layer("a", plain());
    let other = in_layer("b", plain());
    let scenes = [
        ("other", &other),
        ("first", &first),
        ("second", &second),
        ("lost", &lost),
        ("ground", &ground),
    ];
    let needs = |own: &str, shown: &[&str]| {
        let elements = shown.iter().map(|key| of_layer(key, key)).collect();
        let found = behind(&in_layer(own, elements), &layers, &scenes);
        let keys: Vec<&str> = found.iter().map(|(key, _)| *key).collect();
        keys.join(" ")
    };
    assert_eq!(needs("c", &[]), "");
    assert_eq!(needs("c", &["b"]), "other");
    // Also what is shown in those, from back to front. A scene whose layer is gone is in none.
    assert_eq!(needs("c", &["b", "a", "b"]), "lost first other");
    assert_eq!(needs("b", &["a"]), "lost first");
    // Also of one that lies in front.
    assert_eq!(needs("", &["b"]), "other");
    assert_eq!(needs("a", &["b", ""]), "lost other");
    // What it cannot show is not needed, and where it has no scene there is nothing.
    assert_eq!(needs("b", &["b", "c", "niet"]), "");
    assert_eq!(needs("", &["a"]), "first");
    assert_eq!(needs("", &[""]), "");
}

#[test]
fn layers_are_changed_together_with_the_scenes_in_them() {
    let was = show();
    let mut now = was.clone();
    now.layers = vec![layer("mena", "Mená")];
    now.scenes.get_mut("krst").unwrap().layer = "mena".into();
    let change = now.since(&was);
    assert_eq!(change.layers.as_ref().unwrap().was, None);
    assert_eq!(was.with(&change), Ok(now.clone()));
    assert_eq!(now.with(&change), Ok(now.clone()));
    let text = serde_json::to_string(&change).unwrap();
    assert_eq!(serde_json::from_str::<Change>(&text).unwrap(), change);
    // And back again.
    assert_eq!(now.with(&was.since(&now)), Ok(was.clone()));
    let mut theirs = was.clone();
    theirs.layers = vec![layer("iné", "Iné")];
    assert_eq!(theirs.with(&change), Err("vrstvy".into()));
    // Who changes only scenes does not ask for the layers.
    now.scenes.get_mut("kazen").unwrap().fade = 3.0;
    let mut before = was.clone();
    before.layers = now.layers.clone();
    assert_eq!(now.since(&before).layers, None);
}

#[test]
fn a_scene_in_a_layer_that_is_not_there_is_wrong_and_comes_under_all() {
    let mut is = show();
    let layout = Layout::default();
    is.scenes.get_mut("krst").unwrap().layer = "mena".into();
    let krst = is.scenes["krst"].clone();
    assert_eq!(is.check(&krst, &layout), [Wrong::Layer("mena".into())]);
    assert_eq!(Layer::of(&is.layers, &krst), "");
    assert_eq!(
        is.worse(&show(), &layout),
        [("krst", Wrong::Layer("mena".into()))]
    );
    let mut with = is.clone();
    with.layers = vec![layer("mena", "Mená")];
    assert_eq!(with.check(&krst, &layout), []);
    assert_eq!(Layer::of(&with.layers, &krst), "mena");
    // The layer goes, and the scene that is in it stays.
    assert_eq!(is.worse(&with, &layout).len(), 1);
    assert_eq!(is.check(&is.scenes["kazen"], &layout), []);
}

#[test]
fn layers_have_keys_and_names_of_their_own() {
    let wrong = |layers: &[Layer]| Layer::wrong(layers);
    assert_eq!(wrong(&[]), None);
    assert_eq!(wrong(&[layer("a", "A"), layer("b", "B")]), None);
    for (layers, what) in [
        ([layer("a", "A"), layer("", "B")], "kľúč „“"),
        ([layer("a", "A"), layer("b", " ")], "nemá meno"),
        ([layer("a", "A"), layer("a", "B")], "majú kľúč „a“"),
        ([layer("a", "A"), layer("b", "A")], "volajú „A“"),
    ] {
        let found = wrong(&layers).unwrap();
        assert!(found.contains(what), "{found}");
    }
    let every = |seconds| Layer {
        every: Some(seconds),
        ..layer("a", "A")
    };
    assert_eq!(wrong(&[every(1)]), None);
    assert!(wrong(&[every(0)]).unwrap().contains("po 0 sekundách"));
}
