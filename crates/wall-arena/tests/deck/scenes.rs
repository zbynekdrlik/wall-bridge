//! Decks of Arena, and the shows that they become.

use crate::arena::*;
use wall_arena::{ArenaError, Slices, deck, decks};
use wall_core::{
    Blend, Colour, Element, End, Fit, Flip, Form, How, Move, Of, OfLayer, Outline, Place, Play,
    Scene, Shape, Source, Way, Words,
};

const RED: u32 = 0xff00_00ff;

fn film(at: [usize; 2], name: &'static str) -> Clip {
    Clip::new(at, name, file("a.mov", [200, 100]))
}

fn at(name: &str, file: &str, place: [f32; 4]) -> Element {
    Element::new(name, Source::File(file.into()), Place::from(place))
}

/// In the middle of the composition.
const MIDDLE: [f32; 4] = [400.0, 150.0, 200.0, 100.0];

#[test]
fn a_group_is_a_layer_and_what_starts_together_is_a_scene() {
    let mut slow = Layer::new("Tieň", Some(0));
    slow.fade = 0.5;
    let layers = [
        Layer::new("L# Film", Some(0)),
        slow,
        Layer::new("Text", Some(0)),
        Layer::new("L# Logo", None),
    ];
    let columns = [
        column(0, Some(0), "Úvod #"),
        column(0, None, "Column #"),
        column(1, None, "Záver"),
        column(1, Some(1), "Nikde"),
        // Nobody gave these a name.
        column(4, None, "Column #"),
        column(6, None, " #"),
    ];
    let clips = [
        film([2, 0], "navrchu"),
        film([0, 0], "a"),
        film([1, 0], "a"),
        film([0, 1], "b"),
        film([3, 1], "logo"),
        film([3, 4], "Naše\n logo #timer"),
        film([3, 6], ""),
    ];
    let text = composition(&[group("G# Pozadie", 1.0, &[])], &layers, &columns, &clips);
    let (scenes, read) = sorted(read(&text));
    assert_eq!((read.name.as_str(), read.size), ("Koncert", SIZE));
    let layers = read.show.layers.iter();
    let layers = layers.map(|one| (one.key.as_str(), one.name.as_str(), one.apart));
    assert_eq!(
        layers.collect::<Vec<_>>(),
        [("pozadie", "Pozadie", false), ("logo", "Logo", false)]
    );
    let found = scenes.iter().map(|one| {
        let names = one.elements.iter().map(|one| one.name.as_str());
        let names = names.collect::<Vec<_>>().join(", ");
        (one.name.as_str(), one.layer.as_str(), one.order, names)
    });
    let found: Vec<_> = found.collect();
    let of = |name, layer, order, names: &str| (name, layer, order, names.to_owned());
    assert_eq!(found.len(), 5);
    // What lies behind comes first, and nothing has the name of another thing.
    assert!(found.contains(&of("Úvod", "pozadie", 1, "a, a 2, navrchu")));
    assert!(found.contains(&of("Záver", "pozadie", 2, "b")));
    assert!(found.contains(&of("Záver 2", "logo", 2, "logo")));
    assert!(found.contains(&of("Naše logo", "logo", 5, "Naše logo")));
    assert!(found.contains(&of("Logo 7", "logo", 7, "obraz")));
    // Most of them need a second for the change.
    let first = &read.show.scenes["uvod"];
    let fades = first.elements.iter().map(|one| one.fade);
    assert_eq!(first.fade, 1.0);
    assert_eq!(fades.collect::<Vec<_>>(), [None, Some(0.5), None]);
    assert_eq!(first.elements[0], at("a", "a.mov", MIDDLE));
    assert_eq!(read.films, [("a.mov".into(), "a.mov".into())].into());
    assert!(read.notes.is_empty(), "{:?}", read.notes);
}

#[test]
fn a_list_of_decks_says_which_slices_each_one_names() {
    let mut clip = film([0, 0], "a");
    clip.effects = vec![onto(&["7", "8"], 2)];
    let mut layer = Layer::new("Vrstva", None);
    // What is done for all decks says nothing about one of them.
    layer.effects = vec![onto(&["9"], 2)];
    let text = composition(&[], &[layer], &[], &[clip]);
    let found = decks(&text).unwrap();
    let names: Vec<_> = found.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["Koncert", "Druhý"]);
    assert_eq!(found[0].slices, ["7".to_owned(), "8".into()].into());
    assert!(found[1].slices.is_empty());
    let slices = Slices::default();
    assert!(
        deck(&text, 1, &slices, None)
            .unwrap()
            .show
            .scenes
            .is_empty()
    );
    let none = deck(&text, 2, &slices, None);
    assert!(matches!(none, Err(ArenaError::NoDecks)), "{none:?}");
    let none = decks("<Composition/>");
    assert!(matches!(none, Err(ArenaError::NoDecks)), "{none:?}");
    assert!(matches!(decks("nič"), Err(ArenaError::File(_))));
}

#[test]
fn a_layer_says_how_its_clips_come() {
    let begins = params(&[set("Trigger first clip on load", 1)]);
    let every = |seconds: f32| {
        format!(
            r#"<Params name="AutoPilot"><Param name="Target"/>
            <ParamRange name="Seconds" value="{seconds}"/></Params>"#
        )
    };
    let link = |name: &str| {
        format!(
            r#"<ParamRange name="{name}" value="1"><Link linkId="/transitionphase"/></ParamRange>"#
        )
    };
    let with = |name, more: &str, track: &[String]| Layer {
        more: more.into(),
        track: track.to_vec(),
        ..Layer::new(name, None)
    };
    let layers = [
        with("hneď", &begins, &[]),
        with("samo", &every(12.4), &[]),
        with("rastie", "", &[link("Opacity"), link("Scale")]),
        with("bledne", "", &[link("Opacity"), set("Scale", 100)]),
        with("plné", "", &[set("Auto Size", 1)]),
        with("stojí", &every(5.0).replace("Target", "Iný"), &[]),
    ];
    let clips: Vec<Clip> = (0..6).map(|layer| film([layer, 0], "a")).collect();
    let read = read(&composition(&[], &layers, &[], &clips));
    let found = read.show.layers.iter().map(|one| (one.begins, one.every));
    let usual = (false, None);
    assert_eq!(
        found.collect::<Vec<_>>(),
        [(true, None), (false, Some(12)), usual, usual, usual, usual]
    );
    let of = |key: &str| {
        let mut scenes = read.show.scenes.values();
        let scene = scenes.find(|one| one.layer == key).unwrap();
        scene.elements[0].clone()
    };
    assert_eq!(
        of("rastie"),
        Element {
            swells: true,
            ..at("a", "a.mov", MIDDLE)
        }
    );
    // Without growing it goes before the next one comes all the same.
    let pale = of("bledne");
    assert!(!pale.swells && pale.by_turns);
    assert!(!of("stoji").by_turns);
    // A group begins when one of its layers does.
    for which in [0, 1] {
        let layers = [0, 1].map(|at| Layer {
            more: if at == which {
                begins.clone()
            } else {
                String::new()
            },
            ..Layer::new("v skupine", Some(0))
        });
        let clips = [film([0, 0], "a"), film([1, 0], "b")];
        let text = composition(&[group("Spolu", 1.0, &[])], &layers, &[], &clips);
        let all = self::read(&text).show.layers;
        assert_eq!((all.len(), all[0].begins), (1, true));
    }
    // So large that nothing is beside it, and nothing of it is cut.
    assert_eq!(of("plne"), at("a", "a.mov", [0.0, -50.0, 1000.0, 500.0]),);
    let mut low = film([0, 0], "a");
    low.size = [1000.0, 200.0];
    let layers = [with("plné", "", &[set("Auto Size", 1)])];
    let low = sorted(self::read(&composition(&[], &layers, &[], &[low]))).0;
    let place = low[0].elements[0].place;
    assert_eq!(place, Some(Place::from([-500.0, 0.0, 2000.0, 400.0])));
}

#[test]
fn a_clip_without_a_size_is_nothing() {
    for size in [[0.0, 100.0], [200.0, 0.0]] {
        let mut clip = film([0, 0], "a");
        clip.size = size;
        let (scenes, _) = scenes(&[clip]);
        assert!(scenes.iter().all(|one| one.elements.is_empty()));
    }
    let shape = draws("ShaperGenerator", &[set("Size", 0)]);
    let (scenes, _) = scenes(&[Clip::new([0, 0], "a", shape)]);
    assert!(scenes.iter().all(|one| one.elements.is_empty()));
}

#[test]
fn a_scene_comes_in_the_time_that_most_of_its_layers_have() {
    let layers = [3.0, 2.0, 2.0].map(|fade| Layer {
        fade,
        ..Layer::new("a", Some(0))
    });
    let clips: Vec<Clip> = (0..3).map(|layer| film([layer, 0], "a")).collect();
    let groups = [group("Skupina", 1.0, &[])];
    let (scenes, _) = sorted(read(&composition(&groups, &layers, &[], &clips)));
    assert_eq!(scenes[0].fade, 2.0);
    let own: Vec<_> = scenes[0].elements.iter().map(|one| one.fade).collect();
    assert_eq!(own, [Some(3.0), None, None]);
}

/// Presenter starts the clips of its verses in Arena by itself. Here nobody would: without that a verse is never
/// seen (#77).
#[test]
fn a_layer_with_nothing_but_verses_begins_by_itself() {
    let text = |at, name| {
        Clip::new(
            at,
            name,
            draws("BlockTextGenerator", &[set("Text", "text")]),
        )
    };
    let begins = |clips: &[Clip]| {
        let layers = [0, 1].map(|_| Layer::new("v skupine", Some(0)));
        let read = read(&composition(
            &[group("Spolu", 1.0, &[])],
            &layers,
            &[],
            clips,
        ));
        read.show
            .layers
            .iter()
            .map(|one| one.begins)
            .collect::<Vec<_>>()
    };
    let (verse, place) = (text([0, 1], "#bible-a"), text([1, 1], "#bible-reference-a"));
    let other = [text([0, 2], "#bible-b"), text([1, 2], "#bible-reference-b")];
    let verses = [vec![verse.clone(), place], other.to_vec()].concat();
    assert_eq!(begins(&verses), [true]);
    // Something else that lies there comes later, when somebody wants it.
    let later = [verses.clone(), vec![film([0, 5], "a")]].concat();
    assert_eq!(begins(&later), [true]);
    // These are in the scenes that people start.
    assert_eq!(begins(&[verse, film([1, 1], "a")]), [false]);
    assert_eq!(begins(&[text([0, 1], "#timer")]), [false]);
    assert_eq!(begins(&[vec![film([0, 0], "a")], verses].concat()), [false]);
}

/// In a group all that begins or goes on by itself is a layer of its own.
#[test]
fn what_others_show_or_what_goes_on_alone_is_a_layer_of_its_own() {
    let every = r#"<Params name="AutoPilot"><Param name="Target"/>
        <ParamRange name="Seconds" value="0.2"/></Params>"#;
    let hidden = |name, group| Layer {
        share: 0.0,
        ..Layer::new(name, group)
    };
    let layers = [
        Layer::new("a", Some(0)),
        Layer {
            more: every.into(),
            ..Layer::new("b", Some(0))
        },
        Layer::new("c", Some(0)),
        Layer::new("d", Some(0)),
        hidden("e", None),
        hidden("f", None),
        Layer::new("g", Some(1)),
        Layer::new("h", Some(9)),
    ];
    let mut clips: Vec<Clip> = (0..8).map(|layer| film([layer, 0], "film")).collect();
    // One shows the layer `c`, which is the third one, one the layer `e`, and one the group that is hidden.
    for (column, input) in [(1, "3:3"), (2, "3:5"), (3, "1:2")] {
        clips.push(Clip::new([7, column], "kópia", router(input)));
    }
    let groups = [group("Skupina", 1.0, &[]), group("Bokom", 0.0, &[])];
    let read = read(&composition(&groups, &layers, &[], &clips));
    let found = read.show.layers.iter();
    let found = found.map(|one| (one.name.as_str(), one.aside, one.every));
    assert_eq!(
        found.collect::<Vec<_>>(),
        [
            ("Skupina", false, None),
            ("b", false, Some(1)),
            ("c", false, None),
            ("e", true, None),
            ("Bokom", true, None),
            ("h", false, None),
        ]
    );
    let of_group = |key: &str| {
        let mut scenes = read.show.scenes.values();
        scenes.find(|one| one.layer == key).unwrap().elements.len()
    };
    assert_eq!(of_group("skupina"), 2);
    let copies = read.show.scenes.values().flat_map(|one| &one.elements);
    let copies = copies.filter_map(|one| match &one.source {
        Source::Layer(OfLayer { key, part }) => Some((one.name.as_str(), key.as_str(), *part)),
        _ => None,
    });
    let all = Some([0.0, 0.0, 1000.0, 400.0]);
    let mut copies: Vec<_> = copies.collect();
    copies.sort_by_key(|(name, ..)| *name);
    assert_eq!(
        copies,
        [
            ("vrstva Bokom", "bokom", all),
            ("vrstva c", "c", all),
            ("vrstva e", "e", all)
        ]
    );
    let lost = "v Arene má stiahnutý fader a žiadna iná vrstva ju neukazuje, nie je prevzatá";
    assert_eq!(read.notes, [format!("{lost}: vrstva „f“")]);
}

/// The hall has one for all of its decks, and who sees a deck here sees it as light as it was there.
#[test]
fn the_light_over_all_of_the_composition_comes_with_every_deck() {
    let text = composition(&[], &[Layer::new("a", None)], &[], &[film([0, 0], "film")]);
    let over = |effects: &[String]| {
        let track = format!(
            "<VideoTrack><RenderPass>{}</RenderPass></VideoTrack>",
            effects.concat()
        );
        let read = read(&text.replace("</Composition>", &format!("{track}</Composition>")));
        (read.light, read.notes)
    };
    let off = params(&[set("Bypassed", 1)]);
    let off = effect("Vignette", 1.0, &[]).replacen("<Params>", &format!("{off}<Params>"), 1);
    // What only says where it goes changes nothing of how it looks.
    let plain = [pass("TransformEffect", &[]), onto(&["5"], 4), off];
    assert_eq!(over(&plain), ([1.0, 0.0], vec![]));
    let darker = |share| effect("BrightnessContrast", share, &[set("Contrast", -0.25)]);
    assert_eq!(over(&[plain.concat(), darker(1.0)]), ([0.75, 0.0], vec![]));
    assert_eq!(over(&[darker(0.5)]), ([0.875, 0.0], vec![]));
    let numbers = [set("Contrast", -0.5), set("Brightness", 0.25)];
    let lighter = effect("BrightnessContrast", 0.5, &numbers);
    assert_eq!(over(&[lighter, darker(1.0)]), ([0.5625, 0.046875], vec![]));
    let told = "v Arene má celý obraz ešte efekt, je bez neho: Vignette";
    let round = effect("Vignette", 1.0, &[]);
    assert_eq!(
        over(&[round, darker(1.0)]),
        ([0.75, 0.0], vec![told.into()])
    );
}

#[test]
fn what_shows_itself_or_has_nothing_in_it_cannot_be_shown() {
    let names = ["a", "b", "c", "d", "e"];
    let layers = names.map(|name| Layer::new(name, None));
    let clips = [
        // It lies in front.
        Clip::new([0, 0], "dopredu", router("3:3")),
        Clip::new([0, 1], "do seba", router("3:1")),
        Clip::new([1, 2], "sama", router("3:2")),
        Clip::new([1, 3], "prázdna", router("3:9")),
        film([2, 0], "film"),
        // Two that show each other.
        Clip::new([3, 4], "tam", router("3:5")),
        Clip::new([4, 5], "späť", router("3:4")),
        film([4, 6], "druhý"),
    ];
    let read = read(&composition(&[], &layers, &[], &clips));
    // A layer in which nothing is left is none.
    let names = read.show.layers.iter().map(|one| one.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["a", "c", "e"]);
    let front = read.show.scenes.values().find(|one| one.layer == "a");
    let front = &front.unwrap().elements[0].source;
    assert!(
        matches!(front, Source::Layer(of) if of.key == "c"),
        "{front:?}"
    );
    assert_eq!(
        read.notes,
        [
            "ukazuje vrstvu, v ktorej je vidno aj tú jeho, nie je prevzatý: „do seba“ v scéne \
             „do seba“, „sama“ v scéne „sama“, „späť“ v scéne „späť“, „tam“ v scéne „tam“",
            "ukazuje vrstvu, v ktorej v tomto decku nič nie je: „prázdna“ v scéne „prázdna“",
        ]
    );
}

/// One that goes on by itself is a layer of its own, and mixes with the first one of its group.
#[test]
fn only_the_first_layer_of_a_group_is_put_together_apart() {
    let every = r#"<Params name="AutoPilot"><Param name="Target"/>
        <ParamRange name="Seconds" value="5"/></Params>"#;
    let add = Layer {
        blend: Some("Add50"),
        more: every.into(),
        ..Layer::new("svetlo", Some(0))
    };
    let layers = [Layer::new("film", Some(0)), add];
    let groups = [group("Skupina", 1.0, &[])];
    let clips = [film([0, 0], "a"), film([1, 0], "b")];
    let read = read(&composition(&groups, &layers, &[], &clips));
    let found = read.show.layers.iter().map(|one| one.apart);
    assert_eq!(found.collect::<Vec<_>>(), [false, false]);
}

/// What is mixed in a group does nothing with what lies under the group.
#[test]
fn a_group_in_which_something_is_mixed_is_put_together_first() {
    let layers = || {
        let add = Layer {
            blend: Some("Add50"),
            ..Layer::new("svetlo", Some(1))
        };
        [
            Layer::new("dole", Some(0)),
            Layer::new("film", Some(1)),
            add,
            Layer::new("vedľa", None),
        ]
    };
    let apart = |clips: &[Clip]| {
        let groups = ["Prvá", "Druhá"].map(|name| group(name, 1.0, &[]));
        let read = read(&composition(&groups, &layers(), &[], clips));
        let found = read
            .show
            .layers
            .into_iter()
            .map(|one| (one.name, one.apart));
        let blends = read.show.scenes.values().flat_map(|one| &one.elements);
        let blends: Vec<Blend> = blends.map(|one| one.blend).collect();
        (found.collect::<Vec<_>>(), blends)
    };
    let of = |name: &str, is| (name.to_owned(), is);
    let (layers, blends) = apart(&[film([0, 0], "a"), film([1, 0], "b"), film([2, 0], "c")]);
    assert_eq!(layers, [of("Prvá", false), of("Druhá", true)]);
    assert_eq!(blends, [Blend::Over, Blend::Over, Blend::Add]);
    // One that is in no group does it with all that is under it.
    let mut alone = film([3, 0], "c");
    alone.blend = Some("Multiply50");
    let (layers, blends) = apart(&[film([0, 0], "a"), film([1, 0], "b"), alone]);
    assert_eq!(
        layers,
        [of("Prvá", false), of("Druhá", false), of("vedľa", false)]
    );
    assert_eq!(blends, [Blend::Over, Blend::Over, Blend::Multiply]);
}

#[test]
fn only_what_arena_calls_by_fifty_does_something_when_it_is_all_there() {
    for (mode, blend) in [
        ("Add50", Blend::Add),
        ("Screen50", Blend::Screen),
        ("Lighten50", Blend::Lighten),
        ("Multiply50", Blend::Multiply),
        ("Overlay50", Blend::Overlay),
        ("SoftLight50", Blend::SoftLight),
        ("Dodge50", Blend::Dodge),
        ("Burn50", Blend::Burn),
        ("Difference50", Blend::Difference),
        ("Add", Blend::Over),
        ("Alpha", Blend::Over),
        ("Wipe50", Blend::Over),
    ] {
        let clip = Clip {
            blend: Some(mode),
            ..film([0, 0], "a")
        };
        assert_eq!(element(clip).0.blend, blend, "{mode}");
    }
}

#[test]
fn a_fader_of_a_clip_says_how_much_is_seen() {
    let with = |more: Vec<String>, share| {
        let clip = Clip {
            more,
            ..film([0, 0], "a")
        };
        let mut layer = Layer::new("Vrstva", None);
        layer.share = share;
        let read = read(&composition(&[], &[layer], &[], &[clip]));
        let element = read.show.scenes.into_values().next();
        element.map(|mut one| one.elements.remove(0))
    };
    let half = with(vec![set("Opacity", 0.5)], 0.5).unwrap();
    assert_eq!((half.paint.share, half.waits), (0.25, false));
    // Somebody pulls it up when it is needed.
    let down = with(vec![set("Opacity", 0)], 0.5).unwrap();
    assert_eq!((down.paint.share, down.waits), (0.5, true));
    let moves = with(vec![moving("Opacity", [0.2, 0.8], 3.0)], 1.0).unwrap();
    assert_eq!(moves.paint.share, 0.8);
    let way = Move {
        of: Of::Share,
        from: 0.25,
        to: 1.0,
        time: 3.0,
        how: How::Again,
        smooth: false,
        path: Vec::new(),
    };
    assert_eq!(moves.moves, [way]);
}

/// The switches R, G, B and A of a clip. Arena draws nothing of one that has no colour left, whatever its fader
/// says (measured, #77).
#[test]
fn a_clip_without_any_colour_is_not_seen() {
    let with = |off: &[&str]| {
        let clip = Clip {
            more: off.iter().map(|one| set(one, 0)).collect(),
            ..film([0, 0], "a")
        };
        let other = film([1, 0], "b");
        let read = read(&composition(
            &[],
            &[Layer::new("Vrstva", None), Layer::new("Druhá", None)],
            &[],
            &[clip, other],
        ));
        let troubles = read.notes.len();
        let scenes = read.show.scenes.into_values();
        let names: Vec<String> = scenes
            .flat_map(|one| one.elements)
            .map(|one| one.name)
            .collect();
        (names, troubles)
    };
    let both = vec!["a".to_string(), "b".to_string()];
    assert_eq!(
        with(&["RScale", "GScale", "BScale", "AScale"]),
        (vec!["b".into()], 0)
    );
    assert_eq!(with(&["RScale", "GScale", "BScale"]), (vec!["b".into()], 0));
    // Without the last one a film is not clear anywhere. Those that have it have nothing clear.
    assert_eq!(with(&["AScale"]), (both.clone(), 0));
    assert_eq!(with(&["GScale"]), (both.clone(), 1));
    assert_eq!(with(&[]), (both, 0));
}

/// The programs that write into Arena pull these faders by themselves, and what was saved is where they were
/// then.
#[test]
fn a_text_of_another_program_is_seen_although_its_fader_was_down() {
    let of = |name: &'static str| {
        let source = draws("BlockTextGenerator", &[set("Text", "text")]);
        let mut clip = Clip::new([0, 0], name, source);
        clip.more = vec![set("Opacity", 0)];
        element(clip).0
    };
    for name in ["#sp-title", "#bible-a", "#timer"] {
        let element = of(name);
        assert_eq!((element.paint.share, element.waits), (1.0, false), "{name}");
    }
    // Presenter shows this one while there is no verse.
    let title = of("NAZOV #bible-clear");
    assert_eq!((title.paint.share, title.waits), (1.0, false));
    assert!(title.gives_way);
    assert!(!of("NAZOV").gives_way && of("NAZOV").waits);
}

/// It goes in this time too, and the scene that comes then can have another one.
#[test]
fn everything_keeps_the_time_of_its_layer_when_the_scenes_have_others() {
    let layers = [0.5, 2.0, 2.0].map(|fade| Layer {
        fade,
        ..Layer::new("a", Some(0))
    });
    let all = [[0, 0], [1, 0], [2, 0], [0, 1]].map(|at| film(at, "a"));
    let times = |clips: &[Clip]| -> Vec<Vec<_>> {
        let groups = [group("Skupina", 1.0, &[])];
        let (scenes, _) = sorted(read(&composition(&groups, &layers, &[], clips)));
        let of = |scene: &Scene| scene.elements.iter().map(|one| one.fade).collect();
        scenes.iter().map(of).collect()
    };
    let [quick, slow] = [Some(0.5), Some(2.0)];
    assert_eq!(times(&all), [vec![quick, slow, slow], vec![quick]]);
    // Both scenes come in two seconds: it is enough to name the other time.
    let same = [[0, 0], [1, 0], [2, 0], [1, 1]].map(|at| film(at, "a"));
    assert_eq!(times(&same), [vec![quick, None, None], vec![None]]);
}

#[test]
fn a_film_keeps_its_name_and_another_one_of_that_name_gets_a_number() {
    let of = |at, path: &str| Clip::new(at, "a", file(path, [200, 100]));
    let clips = [
        of([0, 0], r"D:\Filmy\more.mov"),
        of([0, 1], r"E:\Iné\More.mov"),
        of([0, 2], r"D:\Filmy\more.mov"),
        of([0, 3], "/Users/a/more.mp4"),
    ];
    let (scenes, read) = scenes(&clips);
    let names = scenes.iter().map(|one| match &one.elements[0].source {
        Source::File(name) => name.clone(),
        other => panic!("{other:?}"),
    });
    let names: Vec<String> = names.collect();
    assert_eq!(names, ["more.mov", "More 2.mov", "more.mov", "more.mp4"]);
    assert_eq!(read.films["More 2.mov"], r"E:\Iné\More.mov");
    assert_eq!(read.films.len(), 3);
}

#[test]
fn each_source_is_taken_over_or_told() {
    let named = |kind, tag, name, value| {
        format!(
            r#"<VideoSource type="{kind}" width="200" height="100"><In><{tag} {name}="{value}"/></In>
            </VideoSource>"#
        )
    };
    let of = |source: String| element(Clip::new([0, 0], "", source)).0;
    let ndi = of(named(
        "NDIVideoSource",
        "NDIVideoInfo",
        "sourceName",
        "PC (Kamera)",
    ));
    assert_eq!(ndi.source, Source::Ndi("PC (Kamera)".into()));
    // Cameras come over the network now. It has its place and what was done to it, and somebody says which one.
    let card = named(
        "CaptureDeviceVideoSource",
        "CaptureSource",
        "deviceId",
        "DeckLink_TV 4",
    );
    let (card, read) = element(Clip::new([0, 0], "Kamera", card));
    assert_eq!(card.source, Source::Ndi("karta TV 4".into()));
    assert_eq!(
        read.notes,
        [
            "ukazuje kameru alebo počítač cez kartu, vyber mu zdroj v sieti: „Kamera“ v scéne „Kamera“"
        ]
    );
    let clip = Clip::new(
        [0, 0],
        "",
        named("SpoutVideoSource", "SpoutInfo", "serverName", "Cez"),
    );
    let (spout, read) = element(clip);
    assert_eq!(spout.source, Source::Live("Cez".into()));
    assert_eq!(spout.name, "obraz");
    assert_eq!(read.pictures, ["Cez".to_owned()].into());
    let red = of(draws("SolidColor", &[]));
    assert_eq!(red.source, Source::Colour(Colour([255, 0, 0])));
    assert_eq!(
        (red.name.as_str(), red.place),
        ("farba", Some(Place::from(MIDDLE)))
    );
    let half = of(draws("SolidColor", &[set("Color", 0x8000_ff00_u32)]));
    assert_eq!(half.source, Source::Colour(Colour([0, 255, 0])));
    assert!((half.paint.share - 0.502).abs() < 0.001);
    for (source, why) in [
        (
            "<VideoSource type=\"CaptureDeviceVideoSource\"/>".into(),
            "má zdroj, ktorý sa nedá prevziať",
        ),
        (
            draws("ShaperGenerator", &[set("Type", 8)]),
            "má tvar, ktorý tu nie je (prstenec, hviezda, šípka), je bez neho",
        ),
        (
            draws("LineScape", &[]),
            "kreslí vzor Areny (čiary, drôty), nie je prevzatý",
        ),
        (
            "<VideoSource type=\"Iný\"/>".into(),
            "má zdroj, ktorý sa nedá prevziať",
        ),
    ] {
        let (scenes, read) = scenes(&[Clip::new([0, 0], "vec", source)]);
        assert!(scenes.is_empty());
        assert_eq!(read.notes, [format!("{why}: „vec“ v scéne „vec“")]);
    }
    let (scenes, read) = scenes(&[Clip::new([0, 0], "nič", draws("Blank", &[]))]);
    assert!(scenes.is_empty() && read.notes.is_empty());
}

#[test]
fn a_gradient_goes_from_top_to_bottom_and_loses_what_is_cut_off() {
    let of = |settings: &[String], effects: &[String]| {
        let mut clip = Clip::new([0, 0], "", draws("Gradient", settings));
        clip.effects = effects.to_vec();
        element(clip).0
    };
    let colours = |one: &Element| match one.source {
        Source::Gradient(gradient) => {
            assert_eq!((gradient.turn, gradient.round), (90.0, false));
            [gradient.from.0, gradient.to.0]
        }
        _ => panic!("{one:?}"),
    };
    let usual = of(&[], &[]);
    assert_eq!(colours(&usual), [[255, 0, 0], [255, 128, 0]]);
    assert_eq!(
        (usual.name.as_str(), usual.paint.share),
        ("prechod farieb", 1.0)
    );
    let black = set("Color 1", 0xff00_0000_u32);
    let white = set("Color 2", 0x80ff_ffff_u32);
    let crop = effect(
        "Crop",
        1.0,
        &[set("Top", 20), set("Bottom", 60), set("Right", 200)],
    );
    let cut = of(&[black, white], &[crop]);
    assert_eq!(colours(&cut), [[51; 3], [153; 3]]);
    let dark = set("Color 1", 0xff64_6464_u32);
    let light = set("Color 2", 0xffc8_c8c8_u32);
    let half = effect("Crop", 1.0, &[set("Top", 50)]);
    assert_eq!(colours(&of(&[dark, light], &[half])), [[150; 3], [200; 3]]);
    assert_eq!(cut.place, Some(Place::from([400.0, 170.0, 200.0, 40.0])));
    assert_eq!((cut.crop, cut.paint.share), ([0.0; 4], 1.0));
    // White stays white when all colours go round.
    let hue = moving("Hue", [0.0, 0.5], 4.0);
    let round = |colour: u32, name: &str| {
        format!(r#"<ParamColor name="{name}" value="{colour}"><Params>{hue}</Params></ParamColor>"#)
    };
    let way = |settings: &[String]| {
        let moves = of(settings, &[]).moves;
        moves
            .iter()
            .map(|one| (one.of, one.from.round(), one.to.round()))
            .collect::<Vec<_>>()
    };
    let (white, green) = (0xffff_ffff_u32, 0xff00_ff00_u32);
    assert_eq!(
        way(&[round(RED, "Color 1"), set("Color 2", white)]),
        [(Of::Hue, 0.0, 180.0)]
    );
    assert_eq!(
        way(&[set("Color 1", white), round(green, "Color 2")]),
        [(Of::Hue, -120.0, 60.0)]
    );
    assert_eq!(
        way(&[set("Color 1", green), round(RED, "Color 2")]),
        [(Of::Hue, 0.0, 180.0)]
    );
    assert_eq!(way(&[set("Color 1", green), set("Color 2", RED)]), []);
}

#[test]
fn a_picture_of_another_shape_is_stretched_and_cropped_as_it_was() {
    let of = |source: [u32; 2], effects: &[String]| {
        let mut clip = Clip::new([0, 0], "a", file("a.mov", source));
        clip.effects = effects.to_vec();
        element(clip).0
    };
    assert_eq!(of([400, 200], &[]), at("a", "a.mov", MIDDLE));
    assert_eq!(of([400, 400], &[]).fit, Fit::Stretch);
    assert_eq!(of([400, 201], &[]).fit, Fit::Cover);
    let crop = |sides: [u32; 4]| {
        let names = ["Left", "Top", "Right", "Bottom"];
        let all = [0, 1, 2, 3].map(|side| set(names[side], sides[side]));
        effect("Crop", 1.0, &all)
    };
    let cut = of([400, 200], &[crop([50, 0, 200, 75])]);
    assert_eq!(cut.place, Some(Place::from([450.0, 150.0, 150.0, 75.0])));
    assert_eq!((cut.crop, cut.fit), ([0.25, 0.0, 0.0, 0.25], Fit::Cover));
    // As much on two sides that are opposite goes when it fills its place, too.
    let even = of([400, 200], &[crop([50, 0, 150, 100])]);
    assert_eq!((even.crop, even.fit), ([0.0; 4], Fit::Cover));
    assert_eq!(even.place, Some(Place::from([450.0, 150.0, 100.0, 100.0])));
    let even = of([400, 400], &[crop([50, 0, 150, 100])]);
    assert_eq!(
        (even.crop, even.fit),
        ([0.25, 0.0, 0.25, 0.0], Fit::Stretch)
    );
    let even = of([400, 200], &[crop([0, 25, 200, 75])]);
    assert_eq!((even.crop, even.fit), ([0.0; 4], Fit::Cover));
    let top = of([400, 200], &[crop([0, 25, 200, 100])]);
    assert_eq!((top.crop, top.fit), ([0.0, 0.25, 0.0, 0.0], Fit::Cover));
    let both = of([400, 200], &[crop([50, 25, 150, 75])]);
    assert_eq!(both.crop, [0.25; 4]);
    // What is cut off again is a part of what was left.
    let again = of(
        [400, 200],
        &[crop([0, 0, 150, 100]), crop([0, 0, 100, 100])],
    );
    assert_eq!(again.crop, [0.0, 0.0, 0.5, 0.0]);
    assert_eq!(again.place, Some(Place::from([400.0, 150.0, 100.0, 100.0])));
    let again = of(
        [400, 200],
        &[crop([20, 10, 180, 90]), crop([40, 20, 160, 80])],
    );
    assert!(again.crop.iter().all(|side| (side - 0.2).abs() < 0.001));
    // Without a number for the right and the lower side it goes to the end.
    let open = of([400, 200], &[effect("Crop", 1.0, &[set("Left", 50)])]);
    assert_eq!(open.place, Some(Place::from([450.0, 150.0, 150.0, 100.0])));
    let mirror = of(
        [400, 200],
        &[effect("Flip", 1.0, &[]), crop([50, 0, 200, 100])],
    );
    assert_eq!(
        (mirror.flip, mirror.crop),
        (Flip::Across, [0.0, 0.0, 0.25, 0.0])
    );
}

/// The names of the ways to play are those that Arena 7 says itself: Loop, Bounce, Random, Play Once & Clear,
/// Play Once & Hold.
#[test]
fn a_film_plays_as_it_did_in_arena() {
    let of = |path: &str, settings: &[String], part: Option<[u32; 2]>| {
        let all = params(settings);
        let part = part.map(|[from, to]| {
            format!("<ValueRange name=\"startStop\" min=\"{from}\" max=\"{to}\"/>")
        });
        let mut clip = Clip::new([0, 0], "a", file(path, [200, 100]));
        clip.transport = format!(
            "<Params><ParamRange name=\"Position\" value=\"1500.4\"><PhaseSourceTransportTimeline>{all}\
             </PhaseSourceTransportTimeline>{}</ParamRange></Params>",
            part.unwrap_or_default()
        );
        let (element, deck) = element(clip);
        assert!(deck.notes.is_empty(), "{:?}", deck.notes);
        element.play
    };
    let plain = Play::default();
    let way = |way| Play { way, ..plain };
    let end = |end| Play { end, ..plain };
    assert_eq!(of("a.mov", &[], None), plain);
    let as_made = [set("Speed", 0.999_999), set("PlayMode", 0)];
    assert_eq!(of("a.mov", &as_made, None), plain);
    let mode = |mode: u32| of("a.MOV", &[set("PlayMode", mode)], None);
    assert_eq!(mode(1), way(Way::ThereAndBack));
    assert_eq!([mode(3), mode(4)], [end(End::Goes), end(End::Stays)]);
    let back = |more: &[String]| {
        let mut all = vec![set("PlayDirection", 0)];
        all.extend_from_slice(more);
        of("a.mp4", &all, None)
    };
    assert_eq!(back(&[]), way(Way::Backward));
    // It was on its way back when the composition was saved.
    assert_eq!(back(&[set("PlayMode", 1)]), way(Way::ThereAndBack));
    let once = Play {
        end: End::Stays,
        ..way(Way::Backward)
    };
    assert_eq!(back(&[set("PlayMode", 4)]), once);
    let slow = Play {
        speed: 0.4,
        from: 1.0,
        to: Some(2.092),
        ..plain
    };
    let part = of("a.avi", &[set("Speed", 0.399_999)], Some([1000, 2092]));
    assert_eq!(part, slow);
    let stands = Play {
        speed: 0.0,
        from: 1.5,
        ..plain
    };
    let found = of("a.avi", &[set("PlayDirection", 1)], Some([1000, 2092]));
    assert_eq!(found, stands);
    // A still does not go on.
    assert_eq!(of("a.png", &[set("PlayMode", 3)], None), plain);
}

#[test]
fn a_note_names_only_some_of_those_it_is_about() {
    let clips: Vec<Clip> = ["a", "b", "c", "d", "e", "f"]
        .into_iter()
        .enumerate()
        .map(|(column, name)| {
            let mut clip = film([0, column], name);
            clip.effects = vec![effect("WaveWarp", 1.0, &[])];
            if column > 3 {
                clip.effects.push(effect("Snow", 1.0, &[]));
            }
            clip
        })
        .collect();
    let (_, read) = scenes(&clips);
    assert_eq!(
        read.notes,
        [
            "má efekt Wave Warp, je bez neho: „a“ v scéne „a“, „b“ v scéne „b“, „c“ v scéne „c“, \
             „d“ v scéne „d“ a ešte 2",
            "má zriedkavý efekt, je bez neho: „e“ v scéne „e“, „f“ v scéne „f“",
        ]
    );
}

/// An effect of a layer or of a group is done after those of the clip.
#[test]
fn what_is_around_a_clip_is_done_with_it_too() {
    let moved = |by: f32| {
        let by = [set("Position X", by), set("Position Y", 0)];
        pass("TransformEffect", &by)
    };
    let mut clip = film([0, 0], "a");
    clip.effects = vec![moved(100.0)];
    let mut layer = Layer::new("Vrstva", Some(0));
    layer.effects = vec![effect("Flip", 1.0, &[])];
    let group = group("Skupina", 1.0, &[moved(-50.0)]);
    let read = read(&composition(&[group], &[layer], &[], &[clip]));
    let scene = read.show.scenes.into_values().next().unwrap();
    let mut wanted = at("a", "a.mov", [250.0, 150.0, 200.0, 100.0]);
    wanted.flip = Flip::Across;
    assert_eq!(scene.elements, [wanted]);
}

#[test]
fn letters_that_look_the_same_have_one_style() {
    let text = |at, size: f32| {
        let settings = [
            set("Text", "\n Ahoj\nsvet"),
            set("Size", size),
            set("Outline Width", 1),
        ];
        Clip::new([0, at], "", draws("TextGenerator", &settings))
    };
    let (found, read) = scenes(&[text(0, 1.0), text(1, 2.0), text(2, 1.0)]);
    assert_eq!(found[0].elements[0].name, "Ahoj");
    let styles: Vec<_> = { found.iter() }
        .map(|one| one.elements[0].style.clone().unwrap())
        .collect();
    assert_eq!(styles[0], styles[2]);
    assert_eq!(read.letters.len(), 2);
    let of = |at: usize| &read.letters[&styles[at]];
    let sizes = [0, 1].map(|at| (of(at).size, of(at).outline.unwrap().width));
    assert_eq!(sizes, [(128.0, 6.0), (256.0, 12.0)]);
}

#[test]
fn an_effect_that_writes_is_a_text_of_its_own() {
    let words = |text: &str| [set("Text", text), set("Size", 0.5), set("Line Width", 300)];
    let mut clip = film([0, 0], "a");
    let moved = |by: f32| pass("TransformEffect", &[set("Position X", by)]);
    let text = effect("TextBlock", 1.0, &words("Ahoj\nsvet"));
    clip.effects = vec![moved(100.0), text, moved(-30.0)];
    let (scenes, read) = scenes(&[clip]);
    let [film, text] = &scenes[0].elements[..] else {
        panic!("{scenes:?}");
    };
    assert_eq!(film.place, Some(Place::from([470.0, 150.0, 200.0, 100.0])));
    assert_eq!(text.source, Source::Text("Ahoj\nsvet".into()));
    assert_eq!(text.name, "a 2");
    // Its box has the height of the whole composition, which is its frame by then.
    assert_eq!(text.place, Some(Place::from([320.0, 0.0, 300.0, 400.0])));
    let style = text.style.as_deref().unwrap();
    assert_eq!(style, "Arial Bold 64");
    // One that can be there in part keeps the frame of its clip.
    let mut clip = self::film([0, 0], "a");
    clip.effects = vec![
        effect("TransformEffect", 1.0, &[set("Position X", 100)]),
        effect("TextBlock", 1.0, &words("Ahoj")),
    ];
    let place = self::scenes(&[clip.clone()]).0[0].elements[1]
        .place
        .unwrap();
    assert_eq!((place.width, place.height), (300.0, 100.0));
    // A layer that makes its clips as large as the composition does it with the film alone.
    clip.effects = vec![effect("TextBlock", 1.0, &words("Ahoj"))];
    let filled = Layer {
        track: vec![set("Auto Size", 1)],
        ..Layer::new("plné", None)
    };
    let show = self::read(&composition(&[], &[filled], &[], &[clip])).show;
    let places = show.scenes.values().flat_map(|one| &one.elements);
    let places: Vec<_> = places
        .map(|one| one.place.unwrap())
        .map(|one| [one.width, one.height])
        .collect();
    assert_eq!(places, [[1000.0, 500.0], [300.0, 100.0]]);
    assert_eq!(read.letters[style].size, 64.0);
}

#[test]
fn a_text_without_any_letters_is_none() {
    for (text, count) in [("", 0), (" \n", 0), ("A", 1)] {
        let source = draws("BlockTextGenerator", &[set("Text", text)]);
        let of = composition(
            &[],
            &[Layer::new("texty", None)],
            &[],
            &[Clip::new([0, 0], "nápis", source)],
        );
        assert_eq!(read(&of).show.scenes.len(), count, "{text:?}");
    }
}

#[test]
fn what_an_effect_draws_is_seen_as_much_as_it_says() {
    let share = |effect: String| {
        let mut clip = film([0, 0], "a");
        clip.effects = vec![effect];
        scenes(&[clip]).0[0]
            .elements
            .get(1)
            .map(|one| one.paint.share)
    };
    let text = [set("Text", "Ahoj")];
    assert_eq!(share(effect("TextBlock", 0.6, &text)), Some(0.6));
    assert_eq!(share(effect("TextBlock", 0.0, &text)), None);
    for (part, seen) in [(0.2, 0.4), (0.5, 1.0), (0.9, 1.0)] {
        assert_eq!(share(mixed("Shaper", "Lighten", part, &[])), Some(seen));
    }
}

/// The numbers were measured in Arena, see #76.
#[test]
fn a_shape_is_as_large_as_the_width_of_its_clip_says() {
    let of = |settings: &[String], effects: &[String]| {
        let mut clip = Clip::new([0, 0], "", draws("ShaperGenerator", settings));
        clip.size = [400.0, 300.0];
        clip.effects = effects.to_vec();
        let (element, deck) = element(clip);
        assert!(deck.notes.is_empty(), "{:?}", deck.notes);
        element
    };
    // A quarter of the width is as far as a circle goes from its middle.
    let usual = of(&[], &[]);
    let circle = Shape {
        form: Form::Ellipse,
        colour: Some(Colour([255; 3])),
        outline: Some(Outline {
            width: 10.0,
            colour: Colour([29, 208, 255]),
        }),
        ..Shape::default()
    };
    assert_eq!(usual.source, Source::Shape(circle));
    assert_eq!(usual.place, Some(Place::from([400.0, 100.0, 200.0, 200.0])));
    assert_eq!((usual.name.as_str(), usual.paint.share), ("tvar", 1.0));
    // What is beyond the clip goes, and all lengths go with the size.
    let clear = set("Outline Color", 0x00ff_ffff_u32);
    let half = set("Color", 0x8000_00ff_u32);
    let settings = [clear.clone(), half, set("Scale", 2), set("Outline", 0.2)];
    let small = pass("TransformEffect", &[set("Scale", 50)]);
    let cut = of(&settings, std::slice::from_ref(&small));
    let Source::Shape(shape) = cut.source else {
        panic!("{cut:?}");
    };
    assert_eq!(
        (shape.colour, shape.outline),
        (Some(Colour([255, 0, 0])), None)
    );
    assert_eq!(cut.place, Some(Place::from([400.0, 125.0, 200.0, 150.0])));
    assert_eq!((cut.crop, cut.fit), ([0.0, 0.125, 0.0, 0.125], Fit::Cover));
    assert!((cut.paint.share - 0.502).abs() < 0.001);
    let edge = [set("Type", 2), set("Color", 0), set("Noise Amount", -0.5)];
    let hexagon = of(&edge, &[small]);
    let shape = Shape {
        form: Form::Hexagon,
        colour: None,
        outline: Some(Outline {
            width: 5.0,
            colour: Colour([29, 208, 255]),
        }),
        // Half of 0.31 of 50.
        rough: 7.8,
        ..Shape::default()
    };
    assert_eq!(hexagon.source, Source::Shape(shape));
    assert_eq!(
        hexagon.place,
        Some(Place::from([442.3, 150.0, 115.5, 100.0]))
    );
    assert_eq!((hexagon.crop, hexagon.paint.share), ([0.0; 4], 1.0));
    // One that nothing moves ends at its clip too.
    let wide = [clear, set("Type", 3), set("Scale", 1.9)];
    let cut = of(&wide, &[]);
    assert_eq!(cut.place, Some(Place::from([310.0, 50.0, 380.0, 300.0])));
    assert_eq!(cut.crop, [0.0, 0.1053, 0.0, 0.1053]);
}

#[test]
fn a_box_that_is_larger_than_its_clip_is_a_colour() {
    let of = |settings: &[String]| {
        let settings = [&[set("Type", 3), set("Color", 0xffaa_bbcc_u32)], settings].concat();
        let mut clip = Clip::new([0, 0], "", draws("ShaperGenerator", &settings));
        clip.size = [400.0, 300.0];
        element(clip).0
    };
    let bare = set("Outline Color", 0x00ff_ffff_u32);
    let all = of(&[bare.clone(), set("Size", 0.5)]);
    assert_eq!(all.source, Source::Colour(Colour([0xcc, 0xbb, 0xaa])));
    assert_eq!(all.place, Some(Place::from([300.0, 50.0, 400.0, 300.0])));
    // A little less of it, or an outline, and it is seen that it is a box.
    let less = of(&[bare.clone(), set("Size", 0.49)]);
    assert!(matches!(less.source, Source::Shape(one) if one.form == Form::Box));
    assert!(matches!(of(&[set("Size", 0.5)]).source, Source::Shape(_)));
    let thin = of(&[set("Size", 0.5), set("Outline", 0)]);
    assert!(matches!(thin.source, Source::Colour(_)));
}

#[test]
fn an_effect_that_draws_a_shape_lays_it_over_the_picture() {
    let mut clip = film([0, 0], "a");
    let moved = |by: f32| pass("TransformEffect", &[set("Position X", by)]);
    let shape = [set("Type", 2), set("Color", 0), set("Scale", 2)];
    clip.effects = vec![effect("Shaper", 1.0, &shape), moved(100.0)];
    let (scenes, read) = scenes(&[clip]);
    let [film, shape] = &scenes[0].elements[..] else {
        panic!("{scenes:?}");
    };
    assert_eq!(film.place, Some(Place::from([500.0, 150.0, 200.0, 100.0])));
    assert!(matches!(shape.source, Source::Shape(one) if one.form == Form::Hexagon));
    // It is twice as high as the clip: 100 to each side, and half of that is seen.
    assert_eq!(shape.place, Some(Place::from([500.0, 150.0, 200.0, 100.0])));
    assert_eq!(shape.crop, [0.067, 0.25, 0.067, 0.25]);
    assert_eq!((shape.name.as_str(), read.notes.len()), ("a 2", 0));
    // One that Arena knows and we do not is named, and the picture stays.
    let mut clip = self::film([0, 0], "a");
    clip.effects = vec![effect("Shaper", 1.0, &[set("Type", 1)])];
    let (scenes, read) = self::scenes(&[clip]);
    assert_eq!((scenes[0].elements.len(), read.notes.len()), (1, 1));
}

#[test]
fn words_of_a_program_are_known_by_the_name_of_their_clip() {
    let source = || draws("BlockTextGenerator", &[set("Text", "00:00")]);
    let of = |name| scenes(&[Clip::new([0, 0], name, source())]);
    let (scenes, _) = of("#timer");
    let element = &scenes[0].elements[0];
    assert_eq!(element.source, Source::Words(Words::Countdown));
    assert_eq!(
        (element.name.as_str(), scenes[0].name.as_str()),
        ("odpočet", "Vrstva 1")
    );
    let (scenes, read) = of("#bible-b");
    assert!(scenes.is_empty() && read.notes.is_empty());
    // Verses of ProPresenter have only a number, and so have the lines of other texts.
    for (name, wanted) in [
        ("miesto #pab-1-a", Some(Words::VersePlace)),
        ("vers #pab-2-a", Some(Words::Verse)),
        ("#pab-3-a", Some(Words::VersePlaceEn)),
        ("#pab-4-a", Some(Words::VerseEn)),
        ("vers #pab-2-b", None),
    ] {
        let (scenes, read) = of(name);
        let found = scenes.first().map(|one| one.elements[0].source.clone());
        assert_eq!(found, wanted.map(Source::Words), "{name}");
        assert_eq!(read.notes, [""; 0], "{name}");
    }
    // What another program wrote people write here. It has its letters and its place.
    let told = "text písal iný program, tu sa píše ručne";
    for name in [
        "Okno #pab-1-a",
        "Okno #pab-2-a",
        "Okno #pab-3-a",
        "Okno #pab-4-a",
        "Okno #pab-1-b",
        "Okno #pab-9",
    ] {
        let (scenes, read) = of(name);
        let text = &scenes[0].elements[0];
        assert_eq!(text.source, Source::Text("00:00".into()), "{name}");
        assert_eq!(text.name, "Okno", "{name}");
        assert_eq!(read.notes, [format!("{told}: „Okno“ v scéne „Okno“")]);
    }
    // Nothing was in it when the composition was saved.
    let nothing = draws("BlockTextGenerator", &[set("Text", "")]);
    let (scenes, read) = self::scenes(&[Clip::new([0, 0], "Oznamy #pab", nothing)]);
    assert_eq!(scenes[0].elements[0].source, Source::Text(String::new()));
    assert_eq!(read.notes.len(), 1);
}

#[test]
fn a_layer_is_seen_as_much_as_both_of_its_faders_say() {
    let layer = Layer {
        share: 0.5,
        track: vec![set("Opacity", 0.5)],
        ..Layer::new("Logo", None)
    };
    let read = read(&composition(&[], &[layer], &[], &[film([0, 0], "a")]));
    let scene = read.show.scenes.into_values().next().unwrap();
    assert_eq!(scene.elements[0].paint.share, 0.25);
}
