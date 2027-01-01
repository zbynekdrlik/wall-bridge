//! The wall on the software card, with films, stills and letters of its own.

use film_source::Kind;
use film_source::write::{Loop, alike, plain};
use gpu_card::{Card, Ring, Still};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use wall_core::{
    CANVAS, Colour, Element, Fit, Look, Paint, Place, Said, Scene, Shadow, Source, Stage, Style,
    Words,
};
use wall_draw::{FORMAT, Stills, Wall};

const ALL: [f32; 4] = [0.0, 0.0, 2580.0, 360.0];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];

/// A card for a test, and one test at a time: software cards fall over when several are at work.
fn card() -> (MutexGuard<'static, ()>, Card) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let card = Card::with(wgpu::Features::TEXTURE_COMPRESSION_BC).expect("a card");
    (one, card)
}

fn fonts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
}

/// A folder with films of 64 x 32 points: one red, one green, one that is red and then blue.
fn media() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let (red, green, blue) = (0b11111 << 11, 0b111111 << 5, 0b11111);
    for (name, colours) in [
        ("red.mov", [red, red]),
        ("green.mov", [green, green]),
        ("turns.mov", [red, blue]),
    ] {
        let size = [64, 32];
        let pictures = colours.map(|colour| plain(Kind::Bc1, &alike(size, colour)));
        let film = Loop {
            size,
            rate: 1,
            pictures: pictures.to_vec(),
        };
        film.save(&folder.path().join(name)).unwrap();
    }
    // Its left half is white and its right half blue, and it is twice as wide as high.
    let rgba = (0..32 * 16).flat_map(|at| if at % 32 < 16 { WHITE } else { BLUE });
    let still = Still {
        width: 32,
        height: 16,
        rgba: rgba.collect(),
    };
    let file = std::fs::File::create(folder.path().join("still.png")).unwrap();
    still.write_png(file).unwrap();
    std::fs::write(folder.path().join("broken.mov"), "no film").unwrap();
    folder
}

fn look() -> Look {
    let style = Style {
        font: "Anton-Regular.ttf".into(),
        size: 90.0,
        colour: Colour([255; 3]),
        outline: None,
        shadow: None,
        across: Default::default(),
        down: Default::default(),
        line: 1.2,
        capitals: false,
    };
    let shadow = Shadow {
        right: 0.0,
        down: 100.0,
        blur: 0.0,
        colour: Colour([0, 0, 255]),
        share: 1.0,
    };
    let shaded = Style {
        shadow: Some(shadow),
        ..style.clone()
    };
    Look {
        seam: 12.0,
        styles: [("nadpis".into(), style), ("tieň".into(), shaded)].into(),
    }
}

fn element(name: &str, source: Source, [left, top, width, height]: [f32; 4]) -> Element {
    Element {
        name: name.into(),
        source,
        place: Place {
            left,
            top,
            width,
            height,
            turn: 0.0,
        },
        fit: Fit::Cover,
        style: Some("nadpis".into()),
        paint: Paint::default(),
        prepared: false,
        gives_way: false,
        fade: None,
    }
}

fn film(name: &str, file: &str, place: [f32; 4]) -> Element {
    element(name, Source::File(file.into()), place)
}

fn text(name: &str, text: &str, place: [f32; 4]) -> Element {
    element(name, Source::Text(text.into()), place)
}

fn scene(elements: &[Element]) -> Scene {
    Scene {
        name: "A".into(),
        fade: 1.0,
        order: 0,
        elements: elements.to_vec(),
    }
}

/// Draws a scene as the page shows it, and says what was wrong.
fn still(elements: &[Element]) -> (Still, Vec<String>) {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, media.path(), &fonts()).unwrap();
    let (still, troubles) = stills.take(&scene(elements), &look()).unwrap();
    let troubles = troubles.into_iter();
    (
        still,
        troubles
            .map(|one| format!("{}: {}", one.element, one.what))
            .collect(),
    )
}

#[track_caller]
fn near(found: [u8; 4], wanted: [u8; 4], by: u8) {
    let is_near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= by);
    assert!(is_near, "{found:?} and not {wanted:?}");
}

/// How many points of a part of the wall have this colour.
fn count(still: &Still, [left, top, width, height]: [u32; 4], colour: [u8; 4]) -> usize {
    let part = still.part([left, top], [width, height]);
    part.rgba
        .as_chunks()
        .0
        .iter()
        .filter(|point| **point == colour)
        .count()
}

#[test]
fn elements_lie_over_each_other_where_they_say() {
    let mut half = element(
        "farba",
        Source::Colour(Colour([0, 0, 255])),
        [100.0, 100.0, 50.0, 50.0],
    );
    half.paint.share = 0.5;
    let (still, troubles) = still(&[
        film("film", "green.mov", [0.0, 0.0, 200.0, 360.0]),
        half,
        text("nadpis", "HHH", [900.0, 0.0, 400.0, 360.0]),
    ]);
    assert_eq!(troubles, [""; 0]);
    near(still.pixel(50, 50), GREEN, 0);
    near(still.pixel(125, 125), [0, 128, 128, 255], 1);
    near(still.pixel(210, 50), BLACK, 0);
    assert!(count(&still, [900, 0, 400, 360], WHITE) > 1000);
    assert_eq!(count(&still, [200, 0, 700, 360], BLACK), 700 * 360);
}

#[test]
fn a_picture_fills_its_place_or_is_seen_whole_but_is_never_stretched() {
    // Twice as wide as high, into squares: half of it is cut off, or a quarter is empty at both ends.
    let filled = film("filled", "still.png", [0.0, 0.0, 200.0, 200.0]);
    let mut whole = film("whole", "still.png", [300.0, 0.0, 200.0, 200.0]);
    whole.fit = Fit::Whole;
    let mut high = film("high", "still.png", [600.0, 0.0, 400.0, 100.0]);
    high.fit = Fit::Whole;
    let wide = film("wide", "still.png", [1100.0, 0.0, 400.0, 100.0]);
    let (still, troubles) = still(&[filled, whole, high, wide]);
    assert_eq!(troubles, [""; 0]);
    for (x, y, wanted) in [
        (5, 5, WHITE),
        (90, 195, WHITE),
        (110, 5, BLUE),
        (195, 195, BLUE),
        (350, 40, BLACK),
        (350, 60, WHITE),
        (450, 140, BLUE),
        (450, 160, BLACK),
        (690, 50, BLACK),
        (710, 50, WHITE),
        (890, 50, BLUE),
        (910, 50, BLACK),
        (1110, 5, WHITE),
        (1490, 95, BLUE),
    ] {
        near(still.pixel(x, y), wanted, 2);
    }
}

#[test]
fn what_is_not_there_is_told_and_the_rest_is_drawn() {
    let mut no_style = text("bez", "A", ALL);
    no_style.style = Some("iný".into());
    let (still, troubles) = still(&[
        film("film", "nowhere.mov", ALL),
        film("zlý", "broken.mov", ALL),
        film("cudzí", "../red.mov", ALL),
        no_style,
        text("znaky", "漢", [0.0, 0.0, 100.0, 100.0]),
        film("dobrý", "green.mov", [500.0, 0.0, 100.0, 100.0]),
    ]);
    let begins = ["film: ", "zlý: ", "cudzí: ", "bez: ", "znaky: "];
    assert_eq!(troubles.len(), begins.len(), "{troubles:?}");
    for (trouble, begin) in troubles.iter().zip(begins) {
        assert!(trouble.starts_with(begin), "{trouble}");
    }
    assert!(troubles[0].contains("nowhere.mov") && troubles[3].contains("iný"));
    near(still.pixel(550, 50), GREEN, 0);
}

#[test]
fn letters_have_the_shadow_of_their_style_or_of_the_element() {
    let mut blue = text("a", "HHH", [0.0, 0.0, 400.0, 150.0]);
    blue.style = Some("tieň".into());
    let mut red = text("b", "HHH", [900.0, 0.0, 400.0, 150.0]);
    red.style = blue.style.clone();
    red.paint.shadow = Some(Shadow {
        colour: Colour([255, 0, 0]),
        ..look().styles["tieň"].shadow.unwrap()
    });
    let (still, _) = still(&[blue, red]);
    let letters = count(&still, [0, 0, 400, 120], WHITE);
    assert!(letters > 1000);
    assert!(count(&still, [0, 130, 400, 120], BLUE).abs_diff(letters) < letters / 20);
    assert!(count(&still, [900, 130, 400, 120], RED).abs_diff(letters) < letters / 20);
}

#[test]
fn letters_turn_around_the_middle_of_their_box() {
    // They stand at the left end of a wide box; a quarter of a turn brings them above its middle.
    let mut turned = text("a", "I", [1000.0, 30.0, 300.0, 300.0]);
    turned.style = Some("vľavo".into());
    turned.place.turn = 90.0;
    let mut look = look();
    let mut left = look.styles["nadpis"].clone();
    left.across = wall_core::Across::Left;
    look.styles.insert("vľavo".into(), left);
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, media.path(), &fonts()).unwrap();
    let (still, _) = stills.take(&scene(&[turned]), &look).unwrap();
    let all = count(&still, [0, 0, 2580, 360], BLACK);
    assert_eq!(
        count(&still, [1100, 30, 100, 40], BLACK) + 2580 * 360 - 100 * 40,
        all
    );
    assert!(all < 2580 * 360 - 500);
}

/// The wall as the program draws it, picture after picture.
struct Live {
    card: Card,
    ring: Ring,
    wall: Wall,
    stage: Stage,
    said: Said,
    look: Arc<Look>,
}

impl Live {
    fn new(card: &Card, media: &Path) -> Live {
        let [width, height] = CANVAS.map(|side| side as u32);
        Live {
            card: card.clone(),
            ring: Ring::new(card, FORMAT, width, height).solid(),
            wall: Wall::new(card, media, &fonts()).unwrap(),
            stage: Stage::default(),
            said: Said::default(),
            look: Arc::new(look()),
        }
    }

    fn go(&mut self, scene: Scene, at: f64) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.is_ready(&scene) {
            assert!(Instant::now() < end, "it was never ready");
            self.draw(at);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.stage.go(scene, &self.look, at);
    }

    fn is_ready(&mut self, scene: &Scene) -> bool {
        let lacks = self.stage.lacks(scene, &self.look).into_iter();
        let lacks = lacks.map(|element| (element, &*self.look));
        self.wall.get_ready(lacks, &self.said)
    }

    /// What is said is there as soon as its letters are painted.
    fn hear(&mut self, which: Words, text: &str, at: f64) {
        self.said.set(which, text);
        let end = Instant::now() + Duration::from_secs(20);
        while !self.wall.get_ready(self.stage.listeners(), &self.said) {
            assert!(Instant::now() < end, "it was never ready");
            self.draw(at);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.stage.hear(&self.said, at);
    }

    fn draw(&mut self, at: f64) -> Still {
        let room = self.ring.room().unwrap().unwrap();
        let mut encoder = self.card.device.create_command_encoder(&Default::default());
        let shown = self.stage.at(at);
        let troubles = (self.wall).draw(&mut encoder, &self.ring.view, &shown, at);
        assert_eq!(troubles, []);
        self.ring.send(encoder, room).unwrap().try_into().unwrap()
    }
}

#[test]
fn a_change_has_no_dark_middle_and_ends_as_the_still_says() {
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    let under = element("pod", Source::Colour(Colour([0, 0, 255])), ALL);
    let first = scene(&[under.clone(), film("film", "red.mov", ALL)]);
    let logo = film("logo", "still.png", [2000.0, 100.0, 100.0, 50.0]);
    let title = text("nadpis", "POKOJ VÁM", [0.0, 0.0, 860.0, 360.0]);
    let second = scene(&[under, film("film", "green.mov", ALL), logo, title]);
    live.go(first, 0.0);
    near(live.draw(1.0).pixel(100, 300), RED, 0);
    live.go(second.clone(), 2.0);
    // All of it is there at the first picture, and nothing of the blue under it is seen.
    for (at, wanted, logo) in [
        (2.0, RED, RED),
        (2.25, [191, 64, 0, 255], [207, 112, 64, 255]),
        (2.5, [128, 128, 0, 255], [191, 191, 128, 255]),
        (2.75, [64, 191, 0, 255], [207, 239, 191, 255]),
        (3.0, GREEN, WHITE),
    ] {
        let now = live.draw(at);
        near(now.pixel(100, 350), wanted, 2);
        near(now.pixel(2010, 125), logo, 3);
    }
    let after = live.draw(3.5);
    let mut stills = Stills::new(&card, media.path(), &fonts()).unwrap();
    let (still, _) = stills.take(&second, &live.look).unwrap();
    assert!(after == still, "the still is another picture than the wall");
}

#[test]
fn a_film_runs_since_it_came_and_goes_on_in_the_next_scene() {
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    let turns = film("film", "turns.mov", ALL);
    live.go(scene(std::slice::from_ref(&turns)), 10.5);
    // A picture a second: red, blue, red.
    let colour = |live: &mut Live, at: f64| {
        let end = Instant::now() + Duration::from_secs(20);
        // Its pictures are read ahead of the time; here the time jumps.
        loop {
            live.draw(at);
            std::thread::sleep(Duration::from_millis(20));
            let seen = live.draw(at).pixel(2000, 300);
            if seen == RED || seen == BLUE || Instant::now() > end {
                return seen;
            }
        }
    };
    near(colour(&mut live, 11.6), BLUE, 0);
    live.go(
        scene(&[turns, text("nadpis", "A", [0.0, 0.0, 800.0, 360.0])]),
        12.0,
    );
    near(live.draw(12.4).pixel(2000, 300), BLUE, 0);
    near(colour(&mut live, 13.1), RED, 0);
}

#[test]
fn two_changes_at_once_do_not_mix() {
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    let [left, right] = [[0.0, 0.0, 1290.0, 360.0], [1290.0, 0.0, 1290.0, 360.0]];
    live.go(
        scene(&[film("a", "red.mov", left), film("b", "green.mov", right)]),
        0.0,
    );
    live.draw(1.0);
    live.go(
        scene(&[film("a", "green.mov", left), film("b", "red.mov", right)]),
        2.0,
    );
    let middle = live.draw(2.25);
    near(middle.pixel(600, 100), [191, 64, 0, 255], 2);
    near(middle.pixel(1900, 100), [64, 191, 0, 255], 2);
}

#[test]
fn a_still_waits_only_for_what_is_not_there() {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, media.path(), &fonts()).unwrap();
    let scene = scene(&[film("film", "red.mov", ALL)]);
    stills.take(&scene, &look()).unwrap();
    let begin = Instant::now();
    stills.take(&scene, &look()).unwrap();
    assert!(
        begin.elapsed() < Duration::from_secs(3),
        "{:?}",
        begin.elapsed()
    );
}

#[test]
fn a_film_that_was_looked_for_ahead_is_in_the_first_picture() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Wall::new(&card, media.path(), &fonts()).unwrap();
    let ring = Ring::new(&card, FORMAT, CANVAS[0] as u32, CANVAS[1] as u32).solid();
    let (scene, look) = (scene(&[film("film", "red.mov", ALL)]), Arc::new(look()));
    let mut stage = Stage::default();
    stage.go(scene, &look, 0.0);
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        wall.look_ahead(&stage.at(1.0), 1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut encoder = card.device.create_command_encoder(&Default::default());
    let troubles = wall.draw(&mut encoder, &ring.view, &stage.at(1.0), 1.0);
    assert_eq!(troubles, []);
    let room = ring.room().unwrap().unwrap();
    let still = Still::try_from(ring.send(encoder, room).unwrap()).unwrap();
    near(still.pixel(1290, 180), RED, 8);
}

#[test]
fn words_of_other_programs_turn_into_each_other() {
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    let middle = [860.0, 0.0, 860.0, 360.0];
    let verse = element("vers", Source::Words(Words::Verse), middle);
    live.go(scene(&[film("film", "green.mov", ALL), verse]), 0.0);
    let letters = |still: &Still| {
        let points = still.rgba.as_chunks().0.iter();
        points.filter(|point| **point == WHITE).count()
    };
    assert_eq!(letters(&live.draw(5.0)), 0);
    live.hear(Words::Verse, "HHHHHH", 10.0);
    // Half of it is there: the green one under it is seen through.
    let half = live.draw(10.5);
    assert_eq!(letters(&half), 0);
    let light = |still: &Still| still.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).max();
    near([light(&half).unwrap(); 4], [128; 4], 3);
    let many = letters(&live.draw(11.0));
    assert!(many > 2000, "{many}");
    // What is the same in both stays as it is, without a dark middle.
    live.hear(Words::Verse, "HHHHHH", 20.0);
    assert_eq!(letters(&live.draw(20.5)), many);
    live.hear(Words::Verse, "", 30.0);
    assert_eq!(letters(&live.draw(31.0)), 0);
}
