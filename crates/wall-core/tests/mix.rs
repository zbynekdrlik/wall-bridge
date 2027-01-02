//! Scenes in layers: each comes and goes alone, and faders go over them.

use std::sync::Arc;
use wall_core::{
    Colour, Element, Layer, Layout, Lies, Look, Mix, Place, Said, Scene, Source, Words,
};

fn element(name: &str) -> Element {
    let colour = Source::Colour(Colour([1, 2, 3]));
    Element::new(name, colour, Place::from([0.0, 0.0, 10.0, 10.0]))
}

fn waits(name: &str) -> Element {
    Element {
        waits: true,
        ..element(name)
    }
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

fn layer(key: &str) -> Layer {
    Layer {
        key: key.into(),
        name: key.to_uppercase(),
        ..Layer::default()
    }
}

fn layers(keys: &[&str]) -> Mix {
    let mut mix = Mix::default();
    let layers: Vec<Layer> = keys.iter().map(|key| layer(key)).collect();
    mix.arrange(&layers);
    mix
}

/// A scene with one element, which has the name of the scene, is there at once.
fn go(mix: &mut Mix, layer: &str, name: &str, at: f64) {
    mix.go(layer, scene(0.0, &[element(name)]), &Arc::default(), at);
}

/// The names of what is there, from back to front, and how much of it is seen.
fn is(mix: &Mix, at: f64, wanted: &[(&str, f32)]) {
    let found = mix.at(at);
    let found = found
        .iter()
        .map(|one| (one.laid.element.name.as_str(), one.share));
    let found: Vec<_> = found.collect();
    let is_same = found.len() == wanted.len()
        && (found.iter().zip(wanted)).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-4);
    assert!(is_same, "at {at}: {found:?} and not {wanted:?}");
}

#[test]
fn a_scene_takes_the_place_of_the_one_in_its_layer_and_of_no_other() {
    let mut mix = layers(&["obsah", "mena"]);
    go(&mut mix, "mena", "OKSANA", 0.0);
    go(&mut mix, "", "pozadie", 0.0);
    go(&mut mix, "obsah", "film", 0.0);
    is(
        &mix,
        1.0,
        &[("pozadie", 1.0), ("film", 1.0), ("OKSANA", 1.0)],
    );
    mix.go(
        "obsah",
        scene(2.0, &[element("kamera")]),
        &Arc::default(),
        1.0,
    );
    is(
        &mix,
        2.0,
        &[
            ("pozadie", 1.0),
            ("film", 0.5),
            ("kamera", 0.5),
            ("OKSANA", 1.0),
        ],
    );
    is(
        &mix,
        3.0,
        &[("pozadie", 1.0), ("kamera", 1.0), ("OKSANA", 1.0)],
    );
    // What is in a layer that nobody knows is under all of them.
    go(&mut mix, "nikde", "iné", 4.0);
    is(&mix, 4.0, &[("iné", 1.0), ("kamera", 1.0), ("OKSANA", 1.0)]);
}

#[test]
fn elements_of_two_layers_never_turn_into_each_other() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "", "film", 0.0);
    go(&mut mix, "hore", "film", 0.0);
    assert!(mix.at(1.0).iter().all(|one| !one.adds));
    is(&mix, 1.0, &[("film", 1.0), ("film", 1.0)]);
}

#[test]
fn a_layer_is_emptied_alone_and_in_its_time() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "", "dole", 0.0);
    mix.go(
        "hore",
        scene(2.0, &[element("logo")]),
        &Arc::default(),
        -10.0,
    );
    mix.clear("hore", None, 1.0);
    is(&mix, 2.0, &[("dole", 1.0), ("logo", 0.5)]);
    is(&mix, 3.0, &[("dole", 1.0)]);
    // There is nothing left that could go, and a stage that changes brings nothing back.
    mix.clear("hore", None, 4.0);
    mix.stand(&Arc::new(Layout::default()), 5.0);
    is(&mix, 5.0, &[("dole", 1.0)]);
    mix.clear("nič", None, 5.0);
    mix.clear("", Some(4.0), 6.0);
    is(&mix, 7.0, &[("dole", 0.75)]);
}

#[test]
fn the_fader_of_a_layer_stays_when_another_scene_comes() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "", "dole", 0.0);
    go(&mut mix, "hore", "logo", 0.0);
    mix.fade("hore", None, 0.0, 2.0, 1.0);
    is(&mix, 1.5, &[("dole", 1.0), ("logo", 0.75)]);
    // It is there still, so that its film is open when the fader goes up.
    is(&mix, 3.0, &[("dole", 1.0), ("logo", 0.0)]);
    mix.fade("hore", None, 0.5, 0.0, 4.0);
    go(&mut mix, "hore", "iné logo", 5.0);
    is(&mix, 5.0, &[("dole", 1.0), ("iné logo", 0.5)]);
}

#[test]
fn the_fader_of_an_element_counts_until_a_scene_comes() {
    let mut mix = layers(&["hore"]);
    let two = scene(1.0, &[element("kamera"), element("titulok")]);
    mix.go("hore", two.clone(), &Arc::default(), -9.0);
    go(&mut mix, "", "kamera", 0.0);
    mix.fade("hore", Some("kamera"), 0.2, 1.0, 0.0);
    is(
        &mix,
        0.5,
        &[("kamera", 1.0), ("kamera", 0.6), ("titulok", 1.0)],
    );
    // Both faders together.
    mix.fade("hore", None, 0.5, 0.0, 2.0);
    is(
        &mix,
        2.0,
        &[("kamera", 1.0), ("kamera", 0.1), ("titulok", 0.5)],
    );
    mix.fade("hore", None, 1.0, 0.0, 2.0);
    // Another stage is no other scene.
    mix.stand(&Arc::new(Layout::default()), 3.0);
    is(
        &mix,
        3.0,
        &[("kamera", 1.0), ("kamera", 0.2), ("titulok", 1.0)],
    );
    mix.go("hore", two, &Arc::default(), 4.0);
    is(
        &mix,
        4.5,
        &[("kamera", 1.0), ("kamera", 0.6), ("titulok", 1.0)],
    );
    is(
        &mix,
        5.0,
        &[("kamera", 1.0), ("kamera", 1.0), ("titulok", 1.0)],
    );
    // Nobody is hurt by a name that is not there.
    mix.fade("hore", Some("nič"), 0.0, 0.0, 6.0);
    mix.fade("nič", Some("kamera"), 0.0, 0.0, 6.0);
    mix.fade("nič", None, 0.0, 0.0, 6.0);
    is(
        &mix,
        6.0,
        &[("kamera", 1.0), ("kamera", 1.0), ("titulok", 1.0)],
    );
}

#[test]
fn what_waits_is_not_seen_until_somebody_pulls_it_up() {
    let mut mix = Mix::default();
    let both = scene(0.0, &[element("film"), waits("kamera")]);
    mix.go("", both.clone(), &Arc::default(), 0.0);
    is(&mix, 0.0, &[("film", 1.0), ("kamera", 0.0)]);
    mix.fade("", Some("kamera"), 1.0, 2.0, 1.0);
    is(&mix, 2.0, &[("film", 1.0), ("kamera", 0.5)]);
    is(&mix, 3.0, &[("film", 1.0), ("kamera", 1.0)]);
    mix.go("", both, &Arc::default(), 4.0);
    is(&mix, 4.0, &[("film", 1.0), ("kamera", 0.0)]);
}

/// An element can be whole in each of several panels, and its fader is for all of them.
#[test]
fn a_fader_goes_for_all_places_of_its_element() {
    let mut mix = Mix::default();
    let layout = Layout::default();
    let on: Vec<String> = (layout.panels.iter().take(2))
        .map(|panel| panel.name.clone())
        .collect();
    let each = Element {
        place: None,
        on: on.clone(),
        each: true,
        ..element("film")
    };
    mix.go("", scene(0.0, &[each]), &Arc::default(), 0.0);
    mix.fade("", Some("film"), 0.25, 0.0, 1.0);
    let names: Vec<_> = on.iter().map(|name| format!("film · {name}")).collect();
    is(&mix, 1.0, &[(&names[0], 0.25), (&names[1], 0.25)]);
}

#[test]
fn other_layers_keep_what_is_in_them_when_one_is_made_or_goes() {
    let mut mix = layers(&["a", "b"]);
    go(&mut mix, "", "dole", 0.0);
    go(&mut mix, "a", "áno", 0.0);
    go(&mut mix, "b", "bé", 0.0);
    mix.fade("b", None, 0.5, 0.0, 0.0);
    let keys = ["b", "c", "a"].map(layer);
    mix.arrange(&keys);
    go(&mut mix, "c", "cé", 1.0);
    is(
        &mix,
        1.0,
        &[("dole", 1.0), ("bé", 0.5), ("cé", 1.0), ("áno", 1.0)],
    );
    mix.arrange(&keys[..1]);
    is(&mix, 1.0, &[("dole", 1.0), ("bé", 0.5)]);
    // One that is made anew begins with nothing.
    mix.arrange(&keys);
    is(&mix, 1.0, &[("dole", 1.0), ("bé", 0.5)]);
}

#[test]
fn a_new_layer_stands_on_the_same_stage_and_hears_what_was_said() {
    let mut mix = Mix::default();
    let mut said = Said::default();
    said.set(Words::Verse, "POKOJ");
    mix.hear(&said, 0.0);
    mix.stand(&Arc::new(Layout::plain([50.0, 20.0])), 0.0);
    mix.arrange(&[layer("hore")]);
    let verse = Element {
        source: Source::Words(Words::Verse),
        ..element("verš")
    };
    let all = Element {
        place: None,
        on: vec![Layout::plain([50.0, 20.0]).panels[0].name.clone()],
        ..element("všade")
    };
    mix.go("hore", scene(0.0, &[verse, all]), &Arc::default(), 1.0);
    let shown = mix.at(1.0);
    assert_eq!(shown[0].text, "POKOJ");
    assert_eq!(shown[1].laid.place, Place::from([0.0, 0.0, 50.0, 20.0]));
    assert_eq!(mix.listeners().count(), 1);
    said.set(Words::Verse, "RADOSŤ");
    mix.hear(&said, 2.0);
    assert_eq!(mix.at(99.0)[0].text, "RADOSŤ");
}

#[test]
fn a_scene_lacks_what_its_own_layer_does_not_have() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "", "film", 0.0);
    let scene = scene(0.0, &[element("film")]);
    let lacks = |layer| mix.lacks(layer, &scene, &Look::default(), 1.0).len();
    assert_eq!([lacks(""), lacks("hore")], [0, 1]);
}

#[test]
fn the_picture_of_the_panels_is_over_everything() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "hore", "logo", 0.0);
    mix.show_panels(scene(0.0, &[element("okraj")]), &Arc::default(), 1.0);
    is(&mix, 1.0, &[("logo", 1.0), ("okraj", 1.0)]);
    go(&mut mix, "", "film", 2.0);
    mix.hide_panels(2.0, 2.0);
    is(&mix, 3.0, &[("film", 1.0), ("logo", 1.0), ("okraj", 0.5)]);
    is(&mix, 4.0, &[("film", 1.0), ("logo", 1.0)]);
}

#[test]
fn what_is_there_says_in_which_layer_it_is() {
    let mut mix = layers(&["hore"]);
    go(&mut mix, "hore", "logo", 0.0);
    go(&mut mix, "", "film", 0.0);
    mix.show_panels(scene(0.0, &[element("okraj")]), &Arc::default(), 0.0);
    let found: Vec<_> = mix.at(1.0).iter().map(|one| one.layer).collect();
    assert_eq!(found, [Some(""), Some("hore"), None]);
}

#[test]
fn what_is_in_a_layer_that_no_panel_shows_says_so() {
    let mut mix = layers(&["zdroj", "hore"]);
    let aside = |mix: &Mix, at| -> Vec<bool> {
        let shown = mix.at(at);
        shown
            .iter()
            .map(|one| one.laid.lies == Lies::Aside)
            .collect()
    };
    go(&mut mix, "zdroj", "film", 0.0);
    go(&mut mix, "hore", "logo", 0.0);
    assert_eq!(aside(&mix, 1.0), [false, false]);
    let put = |is_aside| {
        let source = Layer {
            aside: is_aside,
            ..layer("zdroj")
        };
        [source, layer("hore")]
    };
    mix.arrange(&put(true));
    assert_eq!(aside(&mix, 1.0), [true, false]);
    // Also what comes into it later, and what a scene lacks there.
    go(&mut mix, "zdroj", "iný", 2.0);
    mix.stand(&Arc::new(Layout::plain([50.0, 20.0])), 2.0);
    assert_eq!(aside(&mix, 3.0), [true, false]);
    let next = scene(0.0, &[element("ďalší")]);
    let lacks = |layer| mix.lacks(layer, &next, &Look::default(), 3.0)[0].lies == Lies::Aside;
    assert_eq!([lacks("zdroj"), lacks("hore")], [true, false]);
    mix.arrange(&put(false));
    assert_eq!(aside(&mix, 3.0), [false, false]);
    let apart = put(false).map(|layer| Layer {
        apart: true,
        ..layer
    });
    mix.arrange(&apart);
    let lies = mix.at(3.0).into_iter().map(|one| one.laid.lies);
    assert_eq!(lies.collect::<Vec<_>>(), [Lies::Apart; 2]);
    let apart = put(false).map(|layer| Layer {
        apart: true,
        ..layer
    });
    mix.arrange(&apart);
    let lies = mix.at(3.0).into_iter().map(|one| one.laid.lies);
    assert_eq!(lies.collect::<Vec<_>>(), [Lies::Apart; 2]);
}

#[test]
fn a_scene_can_always_come_under_all_layers() {
    let mut mix = layers(&["a", "b"]);
    let has = |mix: &Mix| ["", "a", "b", "c"].map(|key| mix.has(key));
    assert_eq!(has(&mix), [true, true, true, false]);
    mix.arrange(&[layer("b")]);
    assert_eq!(has(&mix), [true, false, true, false]);
}

#[test]
fn what_is_in_every_layer_stays_on_a_panel_that_gets_another_name() {
    let mut mix = layers(&["hore"]);
    let mut layout = Layout::plain([50.0, 20.0]);
    layout.panels[0].name = "stred".into();
    mix.stand(&Arc::new(layout.clone()), 0.0);
    let on = |name: &str| Element {
        place: None,
        on: vec!["stred".into()],
        ..element(name)
    };
    let pattern = scene(0.0, &[on("okraj")]);
    // For the panels a scene lies as it will be there.
    let laid = mix.lay(&pattern);
    assert_eq!(laid.len(), 1);
    assert_eq!(laid[0].place, Place::from([0.0, 0.0, 50.0, 20.0]));
    mix.go("", scene(0.0, &[on("film")]), &Arc::default(), 0.0);
    mix.go("hore", scene(0.0, &[on("logo")]), &Arc::default(), 0.0);
    mix.show_panels(pattern, &Arc::default(), 0.0);
    layout.panels[0].name = "hlavný".into();
    mix.rename_places(&[("hlavný".to_owned(), "stred".to_owned())].into());
    mix.stand(&Arc::new(layout), 1.0);
    let shown = mix.at(1.0);
    let on: Vec<_> = shown.iter().map(|one| one.laid.on.join(" ")).collect();
    assert_eq!(on, ["hlavný"; 3]);
    // They are the same as before and do not come anew.
    assert!(shown.iter().all(|one| one.since == 0.0 && one.share == 1.0));
}
