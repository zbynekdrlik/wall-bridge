//! Scenes, the look and the days as people write them.

use wall_core::{
    Across, CANVAS, Colour, Day, Days, Down, Element, End, Fit, Form, Gradient, How, Layer, Layout,
    Look, Of, OfLayer, Outline, Place, Play, Prepared, Scene, Shadow, Shape, Source, Style, Way,
    Words, Wrong,
};

const KAZEN: &str = r##"
name = "Kázeň"
fade = 3.0
order = 90

[[element]]
name = "pozadie"
file = "Botanical Intensity Calm.mov"
place = [-630, -900, 3840, 2160]
prepared = true

[[element]]
name = "stmavenie"
colour = "#000000"
place = [1720, 0, 860, 360]
paint = { share = 0.25 }

[[element]]
name = "nazov"
text = "POMAZANIE, KTORÉ SME DOSTALI"
style = "nadpis"
place = [30, 20, 800, 320]
turn = -0.5
prepared = true
gives_way = true
fade = 0.5
paint = { shadow = { right = 2, down = 3, blur = 4, colour = "#102030", share = 0.5 } }

[[element]]
name = "klip"
live = "songplayer"
place = [860, 0, 860, 360]
fit = "whole"

[[element]]
name = "vers"
words = "verse"
style = "nadpis"
place = [870, 20, 840, 250]
"##;

const LOOK: &str = r##"
seam = 10

[style.nadpis]
font = "Roboto-Black.ttf"
size = 90
colour = "#ffffff"
outline = { width = 2, colour = "#000000" }
across = "left"
down = "top"
"##;

fn look() -> Look {
    toml::from_str(LOOK).unwrap()
}

fn kazen() -> Scene {
    toml::from_str(KAZEN).unwrap()
}

fn day(text: &str) -> Day {
    text.parse().unwrap()
}

#[test]
fn a_scene_is_read_as_it_is_written() {
    let scene = kazen();
    assert_eq!(
        (scene.name.as_str(), scene.fade, scene.order),
        ("Kázeň", 3.0, 90)
    );
    // Without them it takes the usual time and stands at the end.
    let bare = toml::from_str::<Scene>("name = \"A\"").unwrap();
    assert_eq!(
        (bare.fade, bare.order, bare.elements.len()),
        (1.5, u16::MAX, 0)
    );
    let [film, dark, title, clip, verse] = &scene.elements[..] else {
        panic!("{scene:?}")
    };
    let botanical = Source::File("Botanical Intensity Calm.mov".into());
    let all = Place::from([-630.0, -900.0, 3840.0, 2160.0]);
    assert_eq!(
        *film,
        Element {
            prepared: true,
            ..Element::new("pozadie", botanical, all)
        }
    );
    assert_eq!(dark.source, Source::Colour(Colour([0, 0, 0])));
    assert_eq!(dark.paint.share, 0.25);
    assert_eq!(
        title.source,
        Source::Text("POMAZANIE, KTORÉ SME DOSTALI".into())
    );
    assert_eq!(
        (title.style.as_deref(), title.place.unwrap().turn),
        (Some("nadpis"), -0.5)
    );
    assert_eq!((title.gives_way, title.fade), (true, Some(0.5)));
    let shadow = Shadow {
        right: 2.0,
        down: 3.0,
        blur: 4.0,
        colour: Colour([16, 32, 48]),
        share: 0.5,
    };
    assert_eq!(title.paint.shadow, Some(shadow));
    assert_eq!(
        (&clip.source, clip.fit),
        (&Source::Live("songplayer".into()), Fit::Whole)
    );
    assert_eq!(verse.source, Source::Words(Words::Verse));
    assert_eq!(scene.check(&look(), &Layout::default()), []);
}

#[test]
fn what_is_written_is_read_back_the_same() {
    let text = toml::to_string(&kazen()).unwrap();
    assert_eq!(toml::from_str::<Scene>(&text).unwrap(), kazen());
    // What nobody set is not written.
    assert!(
        !text.contains("brightness") && !text.contains("fit = \"cover\""),
        "{text}"
    );
    let text = toml::to_string(&look()).unwrap();
    assert_eq!(toml::from_str::<Look>(&text).unwrap(), look());
}

/// A person reads these files: what is as usual is not written down.
#[test]
fn only_what_is_not_usual_is_written() {
    let plain = r##"name = "A"
fade = 1.5
order = 65535

[[element]]
name = "a"
colour = "#102030"
place = [0.0, 1.0, 2.0, 3.0]
"##;
    let scene: Scene = toml::from_str(plain).unwrap();
    assert_eq!(toml::to_string(&scene).unwrap(), plain);
    for more in [
        "swells = true",
        "by_turns = true",
        "crop = [0.0, 0.25, 0.5, 0.0]",
        "turn = 180.0",
        "turn = -0.0059",
        "flip = \"across\"",
        "blend = \"soft-light\"",
    ] {
        let more = format!("{plain}{more}\n");
        let scene: Scene = toml::from_str(&more).unwrap();
        assert_eq!(toml::to_string(&scene).unwrap(), more);
    }
    let of = plain.replace("colour = \"#102030\"", "film_of = \"b\"");
    let scene: Scene = toml::from_str(&of).unwrap();
    assert_eq!(toml::to_string(&scene).unwrap(), of);
    for paint in [
        "share = 0.5",
        "hue = -90.0",
        "invert = [0.0, 1.0, 0.0]",
        "brightness = 0.5",
        "contrast = 0.5",
        "saturation = 0.5",
        "blur = 4.0",
        "soft = [0.0, 1.0, 0.0, 0.0]",
        "tint = \"#102030\"",
        "vivid = 2.0",
        "vibrance = -0.5",
        "palette = [\"#000000\", \"#102030\", \"#ffffff\"]",
    ] {
        let more = format!("{plain}\n[element.paint]\n{paint}\n");
        let scene: Scene = toml::from_str(&more).unwrap();
        assert_eq!(toml::to_string(&scene).unwrap(), more);
    }
    for effect in [
        "[element.paint.clear]\nfrom = 0.25\nto = 0.0",
        "[element.paint.bloom]\nfrom = 0.75\nblur = 20.0\nshare = 2.5",
        "[element.paint.coarse]\nacross = 20.0\ndown = 10.0\nstep = 2.0\nwidth = 0.25",
        "[element.paint.vignette]\nfrom = 0.5\nto = 1.0\nshare = 1.0\nclears = true",
        "[element.paint.vignette]\nfrom = -0.5\nto = 1.0\nshare = 1.0\ncorners = 0.75\nat = [-1.0, 0.0, 1.0, 1.0]",
        "[element.paint.sweep]\ntrail = 0.75",
        "[element.paint.sweep]\nat = -90.0\ntrail = 0.5\nleast = 0.25\naround = [1.5, 0.5]",
        "[element.paint]\nblur = 4.0\nspills = true",
        "[element.paint.second_shadow]\nright = 2.0\ndown = 1.0\nblur = 4.0\ncolour = \"#ffffff\"\nshare = 0.5",
        "[element.paint.grain]\nacross = 20.0\ndown = 10.0",
        "[element.paint.grain]\nacross = 20.0\ndown = 10.0\ngrey = 0.5\nlight = 1.0",
    ] {
        let more = format!("{plain}\n{effect}\n");
        let scene: Scene = toml::from_str(&more).unwrap();
        assert_eq!(toml::to_string(&scene).unwrap(), more);
    }
    for mask in [
        "file = \"a.png\"\n",
        "file = \"a.png\"\nfit = \"whole\"\ninverted = true\n",
        "file = \"a.png\"\nby = \"cover\"\n",
    ] {
        let more = format!("{plain}\n[element.mask]\n{mask}");
        let scene: Scene = toml::from_str(&more).unwrap();
        assert_eq!(toml::to_string(&scene).unwrap(), more);
    }
}

#[test]
fn what_moves_is_written_last_and_one_after_the_other() {
    let text = r##"name = "A"
fade = 1.5
order = 65535

[[element]]
name = "a"
colour = "#102030"
place = [0.0, 1.0, 2.0, 3.0]

[element.paint]
blur = 4.0

[[element.move]]
of = "second_shadow_hue"
from = 0.0
to = 90.0
time = 10.0
how = "back"
smooth = true
path = [[0.25, 0.0], [0.5, 1.0]]

[[element.move]]
of = "turn"
from = 0.0
to = 360.0
time = 60.0
"##;
    let mut scene: Scene = toml::from_str(text).unwrap();
    assert_eq!(toml::to_string(&scene).unwrap(), text);
    let turn = &scene.elements[0].moves[1];
    assert_eq!(
        (turn.of, turn.how, turn.smooth),
        (Of::Turn, How::Again, false)
    );
    assert_eq!(scene.check(&look(), &Layout::default()), []);
    scene.elements[0].moves[1].time = 0.0;
    let wrong = scene.check(&look(), &Layout::default());
    assert_eq!(wrong, [Wrong::Move("a".into())]);
    assert_eq!(
        wrong[0].to_string(),
        "prvok „a“ má pohyb, ktorý sa nedá nakresliť"
    );
}

#[test]
fn how_a_film_plays_is_written_when_it_is_not_as_usual() {
    let text = r##"name = "A"
fade = 1.5
order = 65535

[[element]]
name = "a"
file = "a.mov"
place = [0.0, 1.0, 2.0, 3.0]

[element.play]
speed = 0.5
from = 1.5
to = 3.0
way = "there_and_back"
end = "stays"
"##;
    let mut scene: Scene = toml::from_str(text).unwrap();
    assert_eq!(toml::to_string(&scene).unwrap(), text);
    let play = Play {
        speed: 0.5,
        from: 1.5,
        to: Some(3.0),
        way: Way::ThereAndBack,
        end: End::Stays,
    };
    assert_eq!(scene.elements[0].play, play);
    assert_eq!(scene.check(&look(), &Layout::default()), []);
    // As fast as it was made, which nobody has to say.
    scene.elements[0].play.speed = 1.0;
    let usual = text.replace("speed = 0.5\n", "");
    assert_eq!(toml::to_string(&scene).unwrap(), usual);
    scene.elements[0].play.speed = -1.0;
    let wrong = scene.check(&look(), &Layout::default());
    assert_eq!(wrong, [Wrong::Play("a".into())]);
    assert_eq!(
        wrong[0].to_string(),
        "prvok „a“ má prehrávanie, aké film nemôže mať"
    );
}

#[test]
fn a_gradient_is_written_with_its_two_colours() {
    let of = |gradient: &str| {
        let text = format!(
            "name = \"A\"\n[[element]]\nname = \"a\"\nplace = [0, 0, 9, 9]\ngradient = {gradient}"
        );
        let scene: Scene = toml::from_str(&text).unwrap();
        let written = toml::to_string(&scene).unwrap();
        assert_eq!(toml::from_str::<Scene>(&written).unwrap(), scene);
        (scene.elements[0].source.clone(), written)
    };
    let (plain, written) = of("{ from = \"#ffffff\", to = \"#00ffff\" }");
    let wanted = Gradient {
        from: Colour([255; 3]),
        to: Colour([0, 255, 255]),
        turn: 0.0,
        round: false,
    };
    assert_eq!(plain, Source::Gradient(wanted));
    assert!(
        !written.contains("turn") && !written.contains("round"),
        "{written}"
    );
    let (turned, _) = of("{ from = \"#ffffff\", to = \"#00ffff\", turn = 90, round = true }");
    let wanted = Gradient {
        turn: 90.0,
        round: true,
        ..wanted
    };
    assert_eq!(turned, Source::Gradient(wanted));
}

#[test]
fn a_shape_is_written_with_no_more_than_it_has() {
    let of = |shape: &str| {
        let text = format!(
            "name = \"A\"\n[[element]]\nname = \"a\"\nplace = [0, 0, 9, 9]\nshape = {shape}"
        );
        let scene: Scene = toml::from_str(&text).unwrap();
        let written = toml::to_string(&scene).unwrap();
        assert_eq!(toml::from_str::<Scene>(&written).unwrap(), scene);
        (scene.elements[0].source.clone(), written)
    };
    let (plain, written) = of("{ form = \"ellipse\", colour = \"#ffffff\" }");
    let wanted = Shape {
        form: Form::Ellipse,
        colour: Some(Colour([255; 3])),
        ..Shape::default()
    };
    assert_eq!(plain, Source::Shape(wanted));
    let more = ["round", "outline", "rough"];
    assert!(!more.iter().any(|one| written.contains(one)), "{written}");
    let (rough, written) = of(
        "{ form = \"hexagon\", round = 4, rough = 90, outline = { width = 58, colour = \"#1cffff\" } }",
    );
    let wanted = Shape {
        form: Form::Hexagon,
        colour: None,
        round: 4.0,
        outline: Some(Outline {
            width: 58.0,
            colour: Colour([28, 255, 255]),
        }),
        rough: 90.0,
    };
    assert_eq!(rough, Source::Shape(wanted));
    assert_eq!(written.matches("colour").count(), 1, "{written}");
}

#[test]
fn an_element_can_be_the_picture_of_a_layer() {
    let of = |layer: &str| {
        let text = format!(
            "name = \"A\"\n[[element]]\nname = \"kópia\"\nplace = [0, 0, 10, 10]\nlayer = {layer}"
        );
        let scene: Scene = toml::from_str(&text).unwrap();
        let written = toml::to_string(&scene).unwrap();
        assert_eq!(toml::from_str::<Scene>(&written).unwrap(), scene);
        let wrong = scene.check(&Look::default(), &Layout::default());
        (scene.elements[0].source.clone(), wrong.len())
    };
    let source = |key: &str, part| {
        Source::Layer(OfLayer {
            key: key.into(),
            part,
        })
    };
    assert_eq!(of("{ key = \"loga\" }"), (source("loga", None), 0));
    assert_eq!(of("{}"), (source("", None), 0));
    let part = Some([-10.0, 0.0, 200.0, 50.0]);
    assert_eq!(
        of("{ key = \"loga\", part = [-10, 0, 200, 50] }"),
        (source("loga", part), 0)
    );
    // A part without a size cannot be seen.
    assert_eq!(of("{ part = [0, 0, 0, 50] }").1, 1);
}

#[test]
fn a_layer_is_on_the_panels_when_nothing_else_is_said() {
    let layer: Layer = toml::from_str("key = \"a\"\nname = \"A\"\n").unwrap();
    assert!(!layer.aside);
    assert!(!toml::to_string(&layer).unwrap().contains("aside"));
    let aside = Layer {
        aside: true,
        ..layer
    };
    let written = toml::to_string(&aside).unwrap();
    assert_eq!(toml::from_str::<Layer>(&written).unwrap(), aside);
}

#[test]
fn a_style_has_what_is_usual_where_nothing_is_said() {
    let style = toml::from_str::<Style>("font = \"a.ttf\"\nsize = 40\n").unwrap();
    assert_eq!(style.colour, Colour([255; 3]));
    assert_eq!((style.across, style.down), (Across::Middle, Down::Middle));
    assert_eq!((style.line, style.capitals), (1.2, false));
    assert_eq!(style.spacing, 0.0);
    // What is usual is not written.
    assert!(!toml::to_string(&style).unwrap().contains("spacing"));
    let wide = Style {
        spacing: -0.05,
        ..style.clone()
    };
    let written = toml::to_string(&wide).unwrap();
    assert_eq!(toml::from_str::<Style>(&written).unwrap(), wide);
    assert_eq!((style.outline, style.shadow), (None, None));
    let all = look();
    assert_eq!(
        (all.seam, all.styles["nadpis"].across),
        (10.0, Across::Left)
    );
}

fn refused(text: &str) -> String {
    toml::from_str::<Scene>(text).unwrap_err().to_string()
}

#[test]
fn a_slip_of_the_pen_is_refused_and_named() {
    let with = |line: &str| {
        format!("name = \"A\"\n[[element]]\nname = \"b\"\nplace = [0, 0, 1, 1]\n{line}\n")
    };
    assert!(refused(&with("text = \"a\"\nstlye = \"x\"")).contains("stlye"));
    let both = refused(&with("text = \"a\"\nfile = \"b.mov\""));
    assert!(both.contains("text") && both.contains("file"), "{both}");
    let none = refused(&with(""));
    assert!(none.contains("file") && none.contains("words"), "{none}");
    for colour in ["red", "#12345", "#1234567", "#12345g", "123456", "#+12345"] {
        let said = refused(&with(&format!("colour = \"{colour}\"")));
        assert!(said.contains(colour), "{said}");
    }
    assert!(refused(&with("words = \"weather\"")).contains("weather"));
}

/// The scene with one element changed, and what is wrong with it then.
fn wrong(change: impl FnOnce(&mut Scene)) -> Vec<Wrong> {
    let mut scene = kazen();
    change(&mut scene);
    scene.check(&look(), &Layout::default())
}

/// Where its first element is.
fn place(scene: &mut Scene) -> &mut Place {
    scene.elements[0].place.as_mut().unwrap()
}

#[test]
fn what_cannot_be_right_is_named_with_its_element() {
    let at = |name: &str| name.to_string();
    let two = wrong(|s| s.elements[1].name = "pozadie".into());
    assert_eq!(two, [Wrong::Twice(at("pozadie"))]);
    for side in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let flat = wrong(|s| place(s).width = side);
        assert_eq!(flat, [Wrong::Place(at("pozadie"))], "{side}");
        let flat = wrong(|s| place(s).height = side);
        assert_eq!(flat, [Wrong::Place(at("pozadie"))], "{side}");
    }
    let nowhere: [fn(&mut Place); 3] = [
        |p| p.left = f32::NAN,
        |p| p.top = f32::INFINITY,
        |p| p.turn = f32::NAN,
    ];
    for change in nowhere {
        let found = wrong(|s| change(place(s)));
        assert_eq!(found, [Wrong::Place(at("pozadie"))]);
    }
    let strange = wrong(|s| s.elements[2].style = Some("iny".into()));
    assert_eq!(strange, [Wrong::Style(at("nazov"), at("iny"))]);
    for letters in [2, 4] {
        let bare = wrong(|s| s.elements[letters].style = None);
        assert_eq!(
            bare,
            [Wrong::NoStyle(kazen().elements[letters].name.clone())]
        );
    }
    for (index, name) in [(1, "stmavenie"), (3, "klip"), (4, "vers")] {
        let fixed = wrong(|s| s.elements[index].prepared = true);
        assert_eq!(fixed, [Wrong::Prepared(at(name))]);
    }
    // There is none of this name, it has a text, and it would be its own.
    for of in ["nikto", "nazov", "stmavenie"] {
        let lost = wrong(|s| s.elements[1].source = Source::FilmOf(of.into()));
        assert_eq!(lost, [Wrong::NoFilm(at("stmavenie"), at(of))]);
    }
    for fade in [-0.1, 10.1, f32::NAN] {
        assert_eq!(wrong(|s| s.fade = fade), [Wrong::Fade(None)], "{fade}");
        let own = wrong(|s| s.elements[0].fade = Some(fade));
        assert_eq!(own, [Wrong::Fade(Some(at("pozadie")))], "{fade}");
    }
    for fade in [0.0, 10.0] {
        assert_eq!(wrong(|s| s.fade = fade), []);
    }
    for share in [-0.1, 1.1, f32::NAN] {
        let found = wrong(|s| s.elements[0].paint.share = share);
        assert_eq!(found, [Wrong::Share(at("pozadie"))], "{share}");
    }
}

#[test]
fn what_is_wrong_is_said_in_words_for_people() {
    let said = Wrong::Style("nazov".into(), "iny".into()).to_string();
    assert_eq!(said, "prvok „nazov“ má štýl „iny“, ktorý vo vzhľade nie je");
    assert!(Wrong::Fade(None).to_string().contains("scény"));
}

#[test]
fn a_day_is_a_real_one() {
    assert_eq!(day("2027-01-03").to_string(), "2027-01-03");
    let text = serde_json::to_string(&day("2027-01-03")).unwrap();
    assert_eq!(text, "\"2027-01-03\"");
    assert_eq!(
        serde_json::from_str::<Day>(&text).unwrap(),
        day("2027-01-03")
    );
    assert!(serde_json::from_str::<Day>("\"2027-02-30\"").is_err());
    assert!(day("2027-01-31") < day("2027-02-01") && day("2026-12-31") < day("2027-01-01"));
    for right in ["2028-02-29", "2000-02-29", "2027-04-30", "2027-12-31"] {
        assert_eq!(day(right).to_string(), right);
    }
    for strange in [
        "2027-02-29",
        "1900-02-29",
        "2027-04-31",
        "2027-13-01",
        "2027-00-10",
        "2027-01-00",
        "2027-1-3",
        "27-01-03",
        "2027-01-03x",
        "2027/01/03",
        "+027-01-03",
        "",
    ] {
        let why = strange.parse::<Day>().unwrap_err().to_string();
        assert!(why.contains(&format!("„{strange}“")), "{why}");
    }
}

fn days() -> Days {
    let prepared = |text: &str| toml::from_str::<Prepared>(text).unwrap();
    [
        (
            "2026-12-20",
            "[kazen]\nnazov = \"PRVÝ\"\npozadie = \"a.mov\"\n",
        ),
        (
            "2026-12-27",
            "[kazen]\nnazov = \"DRUHÝ\"\nstare = \"x\"\n[oznamy]\ntext = \"o\"\n",
        ),
        ("2027-01-10", "[kazen]\nnazov = \"NESKÔR\"\n"),
    ]
    .map(|(at, text)| (day(at), prepared(text)))
    .into_iter()
    .collect()
}

#[test]
fn what_is_not_chosen_for_a_day_comes_from_the_last_one_before_it() {
    let days = days();
    let of = |at: &str, element: &str| {
        let chosen = days.chosen(day(at), "kazen", element)?;
        Some((chosen.value.to_string(), chosen.from.to_string()))
    };
    let some = |value: &str, from: &str| Some((value.to_string(), from.to_string()));
    assert_eq!(of("2026-12-27", "nazov"), some("DRUHÝ", "2026-12-27"));
    assert_eq!(of("2027-01-03", "nazov"), some("DRUHÝ", "2026-12-27"));
    assert_eq!(of("2027-01-03", "pozadie"), some("a.mov", "2026-12-20"));
    assert_eq!(of("2026-12-19", "nazov"), None);
    assert_eq!(of("2027-01-03", "klip"), None);
    assert!(days.chosen(day("2027-01-03"), "iná", "nazov").is_none());
}

#[test]
fn a_scene_gets_what_was_chosen_and_stays_what_it_is() {
    let scene = days().resolve(day("2027-01-03"), "kazen", &kazen());
    assert_eq!(scene.elements[0].source, Source::File("a.mov".into()));
    assert_eq!(scene.elements[2].source, Source::Text("DRUHÝ".into()));
    let mut same = scene.clone();
    same.elements[0].source = kazen().elements[0].source.clone();
    same.elements[2].source = kazen().elements[2].source.clone();
    assert_eq!(same, kazen());
}

/// The same film twice on the wall, chosen once.
#[test]
fn the_film_of_another_element_is_the_one_that_was_chosen_for_it() {
    let mut twice = kazen();
    twice.elements[1].source = Source::FilmOf("pozadie".into());
    assert_eq!(twice.check(&look(), &Layout::default()), []);
    let scene = days().resolve(day("2027-01-03"), "kazen", &twice);
    assert_eq!(scene.elements[1].source, Source::File("a.mov".into()));
    // Nothing was chosen: the one that the scene has.
    let scene = days().resolve(day("2026-01-01"), "kazen", &twice);
    assert_eq!(scene.elements[1].source, kazen().elements[0].source);
}

/// The seconds of one film mean nothing in another one.
#[test]
fn a_film_that_was_chosen_plays_whole_and_the_one_of_the_scene_as_it_says() {
    let mut scene = kazen();
    let play = Play {
        speed: 0.5,
        from: 1.0,
        to: Some(2.0),
        ..Play::default()
    };
    scene.elements[0].play = play;
    scene.elements[1].source = Source::FilmOf("pozadie".into());
    let of = |day_: &str| {
        let is = days().resolve(day(day_), "kazen", &scene);
        [is.elements[0].play, is.elements[1].play]
    };
    assert_eq!(of("2027-01-03"), [play.of_another(); 2]);
    assert_eq!(of("2026-01-01"), [play; 2]);
}

#[test]
fn only_what_may_be_prepared_is_taken_from_a_day() {
    let mut fixed = kazen();
    fixed.elements[2].prepared = false;
    let scene = days().resolve(day("2027-01-03"), "kazen", &fixed);
    assert_eq!(scene.elements[2], fixed.elements[2]);
}

#[test]
fn the_canvas_is_three_screens() {
    assert_eq!(CANVAS, [2580.0, 360.0]);
    assert_eq!(wall_core::SCREEN, 860.0);
}

/// A rehearsal on Saturday has what is prepared for Sunday. But what somebody prepared for a later
/// Sunday never comes before its time: that was so until 1.1.2027, when nothing was saved for today.
#[test]
fn a_scene_is_started_for_the_next_day_that_was_prepared_but_not_after_sunday() {
    let prepared = |days: &[&str]| -> Days {
        let days = days.iter().map(|at| (day(at), Prepared::default()));
        days.collect()
    };
    for (days, today, wanted) in [
        (
            &["2026-12-27", "2027-01-03"][..],
            "2027-01-02",
            "2027-01-03",
        ),
        (&["2027-01-03"], "2027-01-03", "2027-01-03"),
        (&["2026-12-27", "2027-01-10"], "2027-01-03", "2027-01-03"),
        (&["2027-01-10"], "2027-01-02", "2027-01-02"),
        (&["2027-01-06", "2027-01-10"], "2027-01-05", "2027-01-06"),
        (&["2027-01-03"], "2027-01-04", "2027-01-04"),
        // On Thursday there is a service too, and Sunday may be prepared already.
        (&["2027-01-10"], "2027-01-07", "2027-01-07"),
        (&["2027-01-10"], "2027-01-06", "2027-01-10"),
        (&["2027-01-10"], "2027-01-08", "2027-01-10"),
        (&[], "2027-01-02", "2027-01-02"),
    ] {
        let next = prepared(days).next(day(today));
        assert_eq!(next, day(wanted), "{days:?} on {today}");
    }
}

/// With them the letters end the program, and after every start again.
#[test]
fn a_look_with_a_number_that_nobody_can_draw_is_refused() {
    let look = |style: &str| {
        let text = format!("[style.a]\nfont = \"a.ttf\"\n{style}\n");
        toml::from_str::<Look>(&text)
    };
    assert!(look("size = 90\nline = 1.1").is_ok());
    for style in [
        "size = inf",
        "size = nan",
        "size = 1e39",
        "size = 1e9",
        "size = 0",
        "size = -5",
        "size = 90\nline = inf",
        "size = 90\nline = -1e5",
        "size = 90\noutline = { width = inf, colour = \"#000000\" }",
        "size = 90\nshadow = { right = nan, down = 1, blur = 1, colour = \"#000000\", share = 1 }",
        "size = 90\nshadow = { right = 1, down = inf, blur = 1, colour = \"#000000\", share = 1 }",
        "size = 90\noutline = { width = -60, colour = \"#000000\" }",
        "size = 90\nshadow = { right = 1, down = 1, blur = -1, colour = \"#000000\", share = 1 }",
        "size = 90\nshadow = { right = 1, down = 1, blur = inf, colour = \"#000000\", share = 1 }",
        "size = 90\nshadow = { right = 1, down = 1, blur = 1, colour = \"#000000\", share = inf }",
    ] {
        assert!(look(style).is_err(), "{style}");
    }
    assert!(look("size = 1").is_ok());
    // While somebody pulls it there is none at one end.
    assert!(look("size = 90\noutline = { width = 0, colour = \"#000000\" }").is_ok());
    assert!(toml::from_str::<Look>("seam = inf").is_err());
}

#[test]
fn the_next_sunday_is_found() {
    for (at, of_week, sunday) in [
        ("2027-01-01", 5, "2027-01-03"),
        ("2027-01-03", 0, "2027-01-03"),
        ("2027-01-04", 1, "2027-01-10"),
        ("2024-02-26", 1, "2024-03-03"),
        ("2024-02-29", 4, "2024-03-03"),
        ("2000-02-29", 2, "2000-03-05"),
        ("2100-02-28", 0, "2100-02-28"),
        ("2100-03-01", 1, "2100-03-07"),
        ("2026-12-31", 4, "2027-01-03"),
        ("2027-04-30", 5, "2027-05-02"),
    ] {
        let day = day(at);
        assert_eq!(day.of_week(), of_week, "{at}");
        assert_eq!(day.sunday().to_string(), sunday, "{at}");
    }
    for (at, to_prepare) in [
        ("2027-01-06", "2027-01-10"),
        ("2027-01-07", "2027-01-07"),
        ("2027-01-08", "2027-01-10"),
        ("2027-01-10", "2027-01-10"),
    ] {
        assert_eq!(day(at).to_prepare().to_string(), to_prepare, "{at}");
    }
    let day = day("2027-12-05");
    assert_eq!((day.year(), day.month(), day.day()), (2027, 12, 5));
}

/// What the installer puts on the computer of the wall.
#[test]
fn the_scenes_that_come_with_the_program_are_right() {
    let wall = concat!(env!("CARGO_MANIFEST_DIR"), "/../../installer/wall");
    let look = std::fs::read_to_string(format!("{wall}/look.toml")).unwrap();
    let look: Look = toml::from_str(&look).unwrap();
    let stage = std::fs::read_to_string(format!("{wall}/stage.toml")).unwrap();
    let stage: Layout = toml::from_str(&stage).unwrap();
    let mut names = Vec::new();
    for file in std::fs::read_dir(format!("{wall}/scenes")).unwrap() {
        let file = file.unwrap().path();
        let scene = std::fs::read_to_string(&file).unwrap();
        let scene: Scene = toml::from_str(&scene).unwrap_or_else(|why| panic!("{file:?}: {why}"));
        assert_eq!(scene.check(&look, &stage), [], "{file:?}");
        names.push((scene.order, scene.name, scene.layer));
    }
    names.sort();
    let orders = names.windows(2).all(|two| two[0].0 < two[1].0);
    assert!(names.len() == 16 && orders, "{names:?}");
    // A key of the Stream Deck has its light when its scene is the one in no layer. The last two are what
    // those show: the songs and the verse.
    let layers: Vec<&str> = names.iter().map(|one| one.2.as_str()).collect();
    assert_eq!(layers[..14], [""; 14]);
    assert_eq!(layers[14..], ["songs", "verse"]);
}

/// A camera or a program in the network.
#[test]
fn a_source_of_the_network_is_written_by_its_whole_name() {
    let text = "name = \"A\"\nfade = 1.5\norder = 65535\n\n[[element]]\nname = \"a\"\n\
        ndi = \"CAM1 (usb)\"\nplace = [0.0, 1.0, 2.0, 3.0]\n";
    let mut scene: Scene = toml::from_str(text).unwrap();
    assert_eq!(scene.elements[0].source, Source::Ndi("CAM1 (usb)".into()));
    assert_eq!(toml::to_string(&scene).unwrap(), text);
    assert_eq!(scene.check(&look(), &Layout::default()), []);
    scene.elements[0].source = Source::Ndi(" ".into());
    let wrong = scene.check(&look(), &Layout::default());
    assert_eq!(wrong, [Wrong::NoSender("a".into())]);
    assert_eq!(wrong[0].to_string(), "prvku „a“ chýba meno zdroja v sieti");
}
