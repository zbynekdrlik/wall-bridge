//! The wall on the software card, with films, stills and letters of its own.

use film_source::Kind;
use film_source::write::{Loop, alike, plain};
use gpu_card::{Card, Ring, Still};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use wall_core::{
    Backdrop, Blend, Bloom, Clear, Coarse, Colour, Element, End, Fit, Flip, Form, Gradient, Grain,
    How, Layer, Layout, Look, Mask, MaskBy, Mix, Move, Of, OfLayer, Outline, Output, Paint, Panel,
    Place, Play, Said, Scene, Shadow, Shape, Source, Stage, Step, Style, Sweep, To, Tone, Turn,
    Vignette, Way, Words, steps,
};
use wall_draw::{Alone, FORMAT, Newest, Stills, Wall};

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

/// The three screens of the hall.
fn hall() -> Arc<Layout> {
    Arc::default()
}

fn fonts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
}

/// A folder with films of 64 x 32 points: one red, one green, one that is red and then blue.
fn media() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let (red, green, blue) = (0b11111 << 11, 0b111111 << 5, 0b11111);
    for (name, colours) in [
        ("red.mov", vec![red, red]),
        ("green.mov", vec![green, green]),
        ("turns.mov", vec![red, blue]),
        ("three.mov", vec![red, green, blue]),
    ] {
        let size = [64, 32];
        let pictures = colours.iter();
        let film = Loop {
            size,
            rate: 1,
            pictures: pictures
                .map(|colour| plain(Kind::Bc1, &alike(size, *colour)))
                .collect(),
        };
        film.save(&folder.path().join(name)).unwrap();
    }
    // Their left half is white and their right half blue or black, and they are twice as wide as high.
    for (name, right) in [("still.png", BLUE), ("half.png", BLACK)] {
        let rgba = (0..32 * 16).flat_map(|at| if at % 32 < 16 { WHITE } else { right });
        let still = Still {
            width: 32,
            height: 16,
            rgba: rgba.collect(),
        };
        let file = std::fs::File::create(folder.path().join(name)).unwrap();
        still.write_png(file).unwrap();
    }
    // Twice as high as wide, and only its upper half is white.
    let rgba = (0..16 * 32).flat_map(|at| if at < 16 * 16 { WHITE } else { BLACK });
    let still = Still {
        width: 16,
        height: 32,
        rgba: rgba.collect(),
    };
    let file = std::fs::File::create(folder.path().join("upper.png")).unwrap();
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
        spacing: 0.0,
        capitals: false,
        firm: false,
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

fn element(name: &str, source: Source, place: [f32; 4]) -> Element {
    Element {
        style: Some("nadpis".into()),
        ..Element::new(name, source, Place::from(place))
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
        layer: String::new(),
        elements: elements.to_vec(),
    }
}

/// Draws a scene as the page shows it, and says what was wrong.
fn still(elements: &[Element]) -> (Still, Vec<String>) {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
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

/// Each point of a part of the wall that is not black, and its colour.
fn lit(still: &Still, [left, top, width, height]: [u32; 4]) -> Vec<([u32; 2], [u8; 4])> {
    let points = (top..top + height).flat_map(|y| (left..left + width).map(move |x| [x, y]));
    points
        .map(|[x, y]| ([x, y], still.pixel(x, y)))
        .filter(|(_, colour)| *colour != BLACK)
        .collect()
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
    // Between them nothing is seen. The card draws the column beside the film too, with as much as the film
    // covers of it. That is nothing, but a card that is off by a hair when it works that out could make a
    // single step of it. On the software card of Windows one point was not black, and we think it is this.
    let beside = lit(&still, [200, 0, 700, 360]);
    let is_step = |([x, _], colour): &([u32; 2], [u8; 4])| {
        *x == 200 && colour.iter().zip(BLACK).all(|(a, b)| a.abs_diff(b) <= 1)
    };
    assert!(beside.iter().all(is_step), "{beside:?}");
}

#[test]
fn a_picture_fills_its_place_or_is_seen_whole_or_is_stretched() {
    // Twice as wide as high, into squares: half of it is cut off, or a quarter is empty at both ends.
    let filled = film("filled", "still.png", [0.0, 0.0, 200.0, 200.0]);
    let mut whole = film("whole", "still.png", [300.0, 0.0, 200.0, 200.0]);
    whole.fit = Fit::Whole;
    let mut high = film("high", "still.png", [600.0, 0.0, 400.0, 100.0]);
    high.fit = Fit::Whole;
    let wide = film("wide", "still.png", [1100.0, 0.0, 400.0, 100.0]);
    let mut stretched = film("stretched", "still.png", [1600.0, 0.0, 400.0, 50.0]);
    stretched.fit = Fit::Stretch;
    stretched.crop = [0.25, 0.0, 0.0, 0.0];
    let (still, troubles) = still(&[filled, whole, high, wide, stretched]);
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
        // A third of what is left of it is white, and it fills its place to all four sides.
        (1605, 5, WHITE),
        (1715, 45, WHITE),
        (1752, 5, BLUE),
        (1995, 45, BLUE),
    ] {
        near(still.pixel(x, y), wanted, 2);
    }
}

#[test]
fn what_is_left_of_a_picture_that_is_cropped_lies_in_its_place() {
    // White on the left and blue on the right, twice as wide as high.
    let cropped = |name, crop, place, more: fn(&mut Element)| {
        let mut one = film(name, "still.png", place);
        one.crop = crop;
        more(&mut one);
        one
    };
    let as_usual: fn(&mut Element) = |_| {};
    let (still, troubles) = still(&[
        cropped(
            "filled",
            [0.25, 0.0, 0.25, 0.0],
            [0.0, 0.0, 200.0, 200.0],
            as_usual,
        ),
        cropped(
            "whole",
            [0.375, 0.0, 0.125, 0.0],
            [300.0, 0.0, 200.0, 100.0],
            |one| {
                one.fit = Fit::Whole;
            },
        ),
        cropped(
            "mirror",
            [0.375, 0.5, 0.125, 0.0],
            [600.0, 0.0, 200.0, 100.0],
            |one| {
                one.flip = Flip::Across;
            },
        ),
    ]);
    assert_eq!(troubles, [""; 0]);
    for (x, y, wanted) in [
        (5, 5, WHITE),
        (85, 195, WHITE),
        (115, 5, BLUE),
        (195, 195, BLUE),
        // A square in the middle, a quarter of it white.
        (345, 50, BLACK),
        (355, 50, WHITE),
        (365, 50, WHITE),
        (385, 50, BLUE),
        (445, 50, BLUE),
        (455, 50, BLACK),
        (605, 50, BLUE),
        (735, 50, BLUE),
        (765, 50, WHITE),
        (795, 50, WHITE),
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

/// The second shadow is that of an element with its first one.
#[test]
fn a_shadow_can_have_a_shadow_too() {
    let shadow = |right, down, colour| Shadow {
        right,
        down,
        blur: 0.0,
        colour: Colour(colour),
        share: 1.0,
    };
    let white = Source::Colour(Colour([255; 3]));
    let mut one = element("a", white, [100.0, 50.0, 100.0, 50.0]);
    one.paint.shadow = Some(shadow(100.0, 0.0, [0, 0, 255]));
    one.paint.second_shadow = Some(shadow(0.0, 50.0, [255, 0, 0]));
    let (still, _) = still(&[one]);
    for (at, wanted) in [
        ([150, 75], WHITE),
        ([250, 75], BLUE),
        ([150, 125], RED),
        ([250, 125], RED),
        ([350, 125], BLACK),
    ] {
        near(still.pixel(at[0], at[1]), wanted, 1);
    }
}

#[test]
fn what_is_blurred_ends_at_its_edges_or_goes_beyond_them() {
    let beside = |spills: bool| {
        let red = Source::Colour(Colour([255, 0, 0]));
        let mut one = element("a", red, [500.0, 100.0, 300.0, 100.0]);
        one.paint.blur = 20.0;
        one.paint.spills = spills;
        let (still, _) = still(&[one]);
        [still.pixel(490, 150)[0], still.pixel(510, 150)[0]]
    };
    assert_eq!(beside(false), [0, 255]);
    let [out, inside] = beside(true);
    assert!(
        (20..50).contains(&out) && out.abs_diff(255 - inside) < 10,
        "{out} {inside}"
    );
    // Letters have nothing at their edges, so they always do.
    let mut words = text("a", "I", [900.0, 100.0, 300.0, 150.0]);
    let lit = |one: &Element| {
        let (still, _) = still(std::slice::from_ref(one));
        let row = (900..1200).filter(|x| still.pixel(*x, 175)[0] > 5);
        row.count()
    };
    let sharp = lit(&words);
    words.paint.blur = 10.0;
    assert!(lit(&words) > sharp + 12, "{sharp}");
}

/// At its edges a clear one shows what is under it, and the other one is black there.
#[test]
fn a_vignette_is_dark_or_clear() {
    let corner = |clears: bool| {
        let all = [0.0, 0.0, 2580.0, 360.0];
        let green = element("a", Source::Colour(Colour([0, 255, 0])), all);
        let mut red = element("b", Source::Colour(Colour([255, 0, 0])), all);
        red.paint.vignette = Some(Vignette {
            from: 0.5,
            to: 1.0,
            share: 1.0,
            clears,
            corners: 0.0,
            at: Vignette::SIDES,
        });
        let (still, _) = still(&[green, red]);
        near(still.pixel(1290, 180), RED, 1);
        still.pixel(5, 5)
    };
    near(corner(false), BLACK, 1);
    near(corner(true), GREEN, 1);
}

/// Measured in Arena: with x and y from -1 to 1 in the box of its Vignette, so much is left of a picture.
fn left_by_arena(x: f32, y: f32) -> f32 {
    let (roundness, size, softness) = (0.3_f32, 0.1, 0.96);
    let p = (1.0 - x * x) * (1.0 - y * y);
    (44.0 * (1.0 - softness) * (p.max(0.0).powf(2.0 * roundness) - size)).clamp(0.0, 1.0)
}

#[test]
fn a_vignette_along_the_sides_is_that_of_arena_also_of_a_picture_that_is_cut() {
    let mut red = element(
        "a",
        Source::Colour(Colour([255, 0, 0])),
        [1000.0, 0.0, 400.0, 360.0],
    );
    let dark = Vignette {
        from: 0.9 - 1.0 / (44.0 * 0.04),
        to: 0.9,
        share: 1.0,
        clears: false,
        corners: 0.6,
        at: Vignette::SIDES,
    };
    // The whole box, and the right half of one that begins 400 points further to the left.
    for (left, wide, at) in [
        (1000.0, 400.0, Vignette::SIDES),
        (600.0, 800.0, [-1.0, 0.0, 1.0, 1.0]),
    ] {
        red.paint.vignette = Some(Vignette { at, ..dark });
        let (still, _) = still(std::slice::from_ref(&red));
        for (x, y) in [
            (1200, 180),
            (1020, 180),
            (1350, 180),
            (1390, 180),
            (1200, 20),
            (1375, 30),
            (1395, 5),
        ] {
            let across = (x as f32 + 0.5 - left) / wide * 2.0 - 1.0;
            let down = (y as f32 + 0.5) / 180.0 - 1.0;
            let wanted = (255.0 * left_by_arena(across, down)).round() as u8;
            near(still.pixel(x, y), [wanted, 0, 0, 255], 2);
        }
    }
}

/// Measured in Arena: so much is left of a picture by its Radar, at this angle from its edge.
fn left_by_radar(degrees: f32, trail: f32, fade: f32) -> f32 {
    let way = (degrees / 360.0).rem_euclid(1.0);
    (way.powf(30.0 * (1.0 - trail).max(0.01)) + fade).clamp(0.0, 1.0)
}

#[test]
fn a_light_goes_round_on_a_picture_as_in_arena() {
    let mut red = element(
        "a",
        Source::Colour(Colour([255, 0, 0])),
        [1000.0, 0.0, 400.0, 360.0],
    );
    let under = element("b", Source::Colour(Colour([0, 255, 0])), ALL);
    // Around its own middle, and around that of a picture of which it is the right half.
    for (at, trail, least, middle, around) in [
        (0.0, 0.75, 0.1, 1200.0, Sweep::MIDDLE),
        (200.0, 0.9, 0.5, 1200.0, Sweep::MIDDLE),
        (90.0, 1.0, 0.0, 1000.0, [0.0, 0.5]),
    ] {
        red.paint.sweep = Some(Sweep {
            at,
            trail,
            least,
            around,
        });
        let (still, _) = still(&[under.clone(), red.clone()]);
        for (x, y) in [
            (1390, 150),
            (1210, 350),
            (1020, 200),
            (1100, 20),
            (1300, 40),
        ] {
            let (across, down) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - 180.0);
            let left = left_by_radar(down.atan2(across).to_degrees() - at, trail, least);
            // Where nothing of it is seen it is black, and what is under it stays hidden.
            let wanted = (255.0 * left).round() as u8;
            near(still.pixel(x, y), [wanted, 0, 0, 255], 2);
        }
    }
}

#[test]
fn letters_turn_around_the_middle_of_their_box() {
    // They stand at the left end of a wide box; a quarter of a turn brings them above its middle.
    let mut turned = text("a", "I", [1000.0, 30.0, 300.0, 300.0]);
    turned.style = Some("vľavo".into());
    turned.place.as_mut().unwrap().turn = 90.0;
    let mut look = look();
    let mut left = look.styles["nadpis"].clone();
    left.across = wall_core::Across::Left;
    look.styles.insert("vľavo".into(), left);
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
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
        Live::on(card, &hall(), media)
    }

    fn on(card: &Card, layout: &Arc<Layout>, media: &Path) -> Live {
        let [width, height] = layout.points();
        let mut stage = Stage::default();
        stage.stand(layout, 0.0);
        Live {
            card: card.clone(),
            ring: Ring::new(card, width, height).solid(),
            wall: Wall::new(card, layout, media, &fonts()).unwrap(),
            stage,
            said: Said::default(),
            look: Arc::new(look()),
        }
    }

    fn go(&mut self, scene: Scene, at: f64) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.is_ready(&scene, at) {
            assert!(Instant::now() < end, "it was never ready");
            self.draw(at);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.stage.go(scene, &self.look, at);
    }

    fn is_ready(&mut self, scene: &Scene, at: f64) -> bool {
        let lacks = self.stage.lacks(scene, &self.look, at);
        let lacks = lacks.iter().map(|laid| (laid, &*self.look));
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
        let (still, troubles) = self.draw_with(at);
        assert_eq!(troubles, [""; 0]);
        still
    }

    /// Also with what was wrong.
    fn draw_with(&mut self, at: f64) -> (Still, Vec<String>) {
        let room = self.ring.room().unwrap().unwrap();
        let mut encoder = self.card.device.create_command_encoder(&Default::default());
        let shown = self.stage.at(at);
        let troubles = (self.wall).draw(&mut encoder, &self.ring.view, &shown, at);
        let drawn = self.ring.send(encoder, room).unwrap();
        self.wall.sent();
        let troubles = troubles.into_iter();
        let troubles = troubles.map(|one| format!("{}: {}", one.element, one.what));
        (drawn.try_into().unwrap(), troubles.collect())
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
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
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

/// Its pictures are read ahead of the time; in a test the time jumps.
fn becomes(live: &mut Live, at: f64, wanted: [u8; 4]) {
    let end = Instant::now() + Duration::from_secs(20);
    while live.draw(at).pixel(2000, 300) != wanted {
        let is = live.draw(at).pixel(2000, 300);
        assert!(Instant::now() < end, "at {at}: {is:?}, not {wanted:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A second of red, one of green and one of blue.
#[test]
fn a_film_goes_the_way_and_only_the_part_that_somebody_says() {
    let (_one, card) = card();
    let media = media();
    let plain = Play::default();
    let way = |way| Play { way, ..plain };
    let part = |from, to| Play { from, to, ..plain };
    for (play, seen) in [
        (plain, [RED, GREEN, BLUE, RED]),
        (way(Way::Backward), [BLUE, GREEN, RED, BLUE]),
        // What is at an end is not there twice.
        (way(Way::ThereAndBack), [RED, GREEN, BLUE, GREEN]),
        (part(1.0, None), [GREEN, BLUE, GREEN, BLUE]),
        (part(0.0, Some(2.0)), [RED, GREEN, RED, GREEN]),
        (part(1.0, Some(2.0)), [GREEN; 4]),
    ] {
        let mut live = Live::new(&card, media.path());
        let mut one = film("film", "three.mov", ALL);
        (one.play, one.fade) = (play, Some(0.0));
        live.go(scene(&[one]), 9.0);
        for (at, wanted) in [9.5, 10.5, 11.5, 12.5].into_iter().zip(seen) {
            becomes(&mut live, at, wanted);
        }
    }
}

/// The film is red for a second and blue for the next one.
#[test]
fn a_film_plays_as_fast_as_it_is_told_and_ends_as_it_is_told() {
    let (_one, card) = card();
    let media = media();
    let plain = Play::default();
    let [stays, goes] = [End::Stays, End::Goes].map(|end| Play { end, ..plain });
    let speed = |speed| Play { speed, ..plain };
    for (play, seen) in [
        (plain, [RED, BLUE, RED, BLUE]),
        (speed(0.5), [RED, RED, BLUE, BLUE]),
        (speed(0.0), [RED; 4]),
        (stays, [RED, BLUE, BLUE, BLUE]),
        (goes, [RED, BLUE, BLACK, BLACK]),
    ] {
        let mut live = Live::new(&card, media.path());
        let mut one = film("film", "turns.mov", ALL);
        (one.play, one.fade) = (play, Some(0.0));
        live.go(scene(&[one]), 9.0);
        for (at, wanted) in [9.5, 10.5, 11.5, 12.5].into_iter().zip(seen) {
            becomes(&mut live, at, wanted);
        }
    }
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
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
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
    let mut wall = Wall::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let ring = Ring::new(&card, 2580, 360).solid();
    let (scene, look) = (scene(&[film("film", "red.mov", ALL)]), Arc::new(look()));
    let mut stage = Stage::default();
    stage.go(scene, &look, 0.0);
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end {
        wall.look_ahead(&stage.at(1.0), 1.0);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Who looks for it only now does not find it.
    std::fs::remove_file(media.path().join("red.mov")).unwrap();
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

/// What another program of the test has drawn, and what it was asked for.
#[derive(Default)]
struct Given {
    picture: Option<wgpu::Texture>,
    faded: f32,
    trouble: Option<String>,
    looks: Vec<Vec<String>>,
    is_waited_for: bool,
    asked: usize,
    taken: usize,
    used: usize,
}

struct Other(Arc<Mutex<Given>>);

impl wall_draw::Live for Other {
    fn look(&mut self, names: &[&str], _: f64) {
        let names = names.iter().map(|name| (*name).into());
        self.0.lock().unwrap().looks.push(names.collect());
    }

    fn newest(&mut self, name: &str) -> Newest {
        assert_eq!(name, "klip");
        let mut given = self.0.lock().unwrap();
        given.taken += 1;
        Newest {
            picture: given.picture.clone(),
            faded: given.faded,
            trouble: given.trouble.clone(),
        }
    }

    fn is_ready(&mut self, name: &str) -> bool {
        assert_eq!(name, "klip");
        let mut given = self.0.lock().unwrap();
        given.asked += 1;
        !given.is_waited_for
    }

    fn used(&mut self, _: &wgpu::SubmissionIndex) {
        self.0.lock().unwrap().used += 1;
    }
}

/// A picture of another program: all of it in one colour.
fn plain_texture(card: &Card, [width, height]: [u32; 2], colour: [u8; 4]) -> wgpu::Texture {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let texture = card.target("klip", FORMAT, [width, height], usage);
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(width * 4),
        rows_per_image: None,
    };
    let bytes = colour.repeat((width * height) as usize);
    (card.queue).write_texture(texture.as_image_copy(), &bytes, layout, texture.size());
    texture
}

#[test]
fn the_picture_of_another_program_is_on_the_wall() {
    let (_one, card) = card();
    let given = Arc::new(Mutex::new(Given::default()));
    let media = media();
    let mut wall = Live::new(&card, media.path());
    wall.wall = Wall::new(&card, &hall(), media.path(), &fonts())
        .unwrap()
        .with(Box::new(Other(given.clone())));
    let live = |name, place| element(name, Source::Live("klip".into()), place);
    let mut whole = live("celý", [0.0, 0.0, 860.0, 360.0]);
    whole.fit = Fit::Whole;
    let under = element("pod", Source::Colour(Colour([0, 0, 255])), ALL);
    let both = scene(&[under, whole, live("vedľa", [1720.0, 0.0, 860.0, 360.0])]);
    wall.stage.go(both, &wall.look.clone(), 0.0);

    // Nobody sends: what is under it is seen.
    let none = wall.draw(5.0);
    near(none.pixel(400, 180), BLUE, 0);
    let counts = || {
        let given = given.lock().unwrap();
        (given.taken, given.used)
    };
    // A square: whole in the middle of its place, and filling the other one.
    given.lock().unwrap().picture = Some(plain_texture(&card, [64, 64], RED));
    (given.lock().unwrap()).looks.clear();
    wall.wall.look_ahead(&wall.stage.at(6.0), 6.0);
    assert_eq!(given.lock().unwrap().looks, [["klip", "klip"]]);
    let before = counts();
    let seen = wall.draw(6.0);
    for (x, colour) in [
        (240, BLUE),
        (260, RED),
        (600, RED),
        (620, BLUE),
        (1730, RED),
    ] {
        near(seen.pixel(x, 180), colour, 0);
    }
    // Both show the same one, and it is given back once.
    assert_eq!(counts(), (before.0 + 1, before.1 + 1));
    // Its colours are multiplied already: half of a green point lets half of the blue through.
    given.lock().unwrap().picture = Some(plain_texture(&card, [128, 64], [0, 128, 0, 128]));
    near(wall.draw(7.0).pixel(100, 180), [0, 128, 127, 255], 1);
    // What is wrong is told, and the last picture is seen all the same.
    given.lock().unwrap().trouble = Some("nikto".into());
    let (still, troubles) = wall.draw_with(8.0);
    near(still.pixel(100, 180), [0, 128, 127, 255], 1);
    assert_eq!(troubles, ["celý: nikto", "vedľa: nikto"]);
    // Its program has stopped, and it is half gone.
    (given.lock().unwrap()).picture = Some(plain_texture(&card, [64, 64], RED));
    given.lock().unwrap().faded = 0.5;
    near(
        wall.draw_with(9.0).0.pixel(1730, 180),
        [128, 0, 127, 255],
        1,
    );
}

/// Both can have the same name, and are not the same.
#[test]
fn what_comes_over_the_network_stands_beside_the_programs() {
    let (_one, card) = card();
    let [program, network] = [RED, GREEN].map(|colour| {
        Arc::new(Mutex::new(Given {
            picture: Some(plain_texture(&card, [64, 64], colour)),
            ..Given::default()
        }))
    });
    let media = media();
    let mut wall = Live::new(&card, media.path());
    let bare = || Wall::new(&card, &hall(), media.path(), &fonts()).unwrap();
    wall.wall = bare()
        .with(Box::new(Other(program.clone())))
        .with_network(Box::new(Other(network.clone())));
    let left = element(
        "klip",
        Source::Live("klip".into()),
        [0.0, 0.0, 860.0, 360.0],
    );
    let right = [1720.0, 0.0, 860.0, 360.0];
    let right = element("kamera", Source::Ndi("klip".into()), right);
    let both = scene(&[left, right]);
    wall.stage.go(both.clone(), &wall.look.clone(), 0.0);
    wall.wall.look_ahead(&wall.stage.at(5.0), 5.0);
    for given in [&program, &network] {
        assert_eq!(given.lock().unwrap().looks, [["klip"]]);
    }
    let still = wall.draw(5.0);
    near(still.pixel(400, 180), RED, 0);
    near(still.pixel(2150, 180), GREEN, 0);
    for given in [&program, &network] {
        let given = given.lock().unwrap();
        assert_eq!((given.taken, given.used), (1, 1));
    }

    // A scene waits for each of them, and all of them are asked for.
    let (laid, look, said) = (hall().lay(&both), look(), Said::default());
    let mut is_ready = |waits: [bool; 2]| {
        for (given, waits) in [&program, &network].into_iter().zip(waits) {
            let mut given = given.lock().unwrap();
            (given.is_waited_for, given.asked) = (waits, 0);
        }
        let is_ready = (wall.wall).get_ready(laid.iter().map(|laid| (laid, &look)), &said);
        let asked = [&program, &network].map(|given| given.lock().unwrap().asked);
        assert_eq!(asked, [1, 1]);
        is_ready
    };
    assert!(is_ready([false, false]));
    assert!(!is_ready([true, false]) && !is_ready([false, true]));

    // Without the library nobody is waited for, and nothing is there.
    wall.wall = bare();
    assert!((wall.wall).get_ready(laid.iter().map(|laid| (laid, &look)), &said));
    near(wall.draw(6.0).pixel(2150, 180), BLACK, 0);
}

/// As when somebody brings a film and a font after the scene came.
#[test]
fn what_was_missing_is_looked_for_when_somebody_asks_again() {
    let (_one, card) = card();
    let (media, letters) = (media(), tempfile::tempdir().unwrap());
    let mut wall = Live::new(&card, media.path());
    wall.wall = Wall::new(&card, &hall(), media.path(), letters.path()).unwrap();
    let both = scene(&[film("film", "late.mov", ALL), text("názov", "MIER", ALL)]);
    wall.go(both, 0.0);
    let (still, troubles) = wall.draw_with(5.0);
    near(still.pixel(10, 10), BLACK, 0);
    assert_eq!(troubles.len(), 2, "{troubles:?}");

    let [red, late] = ["red.mov", "late.mov"].map(|name| media.path().join(name));
    std::fs::copy(red, late).unwrap();
    let font = "Anton-Regular.ttf";
    std::fs::copy(fonts().join(font), letters.path().join(font)).unwrap();
    assert_eq!(wall.draw_with(6.0).1, troubles, "nobody asked");
    wall.wall.try_again();
    let end = Instant::now() + Duration::from_secs(20);
    let still = loop {
        let (still, troubles) = wall.draw_with(7.0);
        if troubles.is_empty() && still.pixel(10, 10) == RED {
            break still;
        }
        assert!(Instant::now() < end, "{troubles:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(count(&still, [860, 0, 860, 360], WHITE) > 500);
}

/// Each key that is pressed asks for it again, and the scene waits until it is ready.
#[test]
fn a_font_that_never_comes_is_not_waited_for() {
    let (_one, card) = card();
    let (media, letters) = (media(), tempfile::tempdir().unwrap());
    let mut wall = Wall::new(&card, &hall(), media.path(), letters.path()).unwrap();
    let (words, look) = (Said::default(), look());
    let title = hall().lay(&scene(&[text("názov", "MIER", ALL)]));
    for press in 0..2 {
        wall.try_again();
        let end = Instant::now() + Duration::from_secs(20);
        while !wall.get_ready([(&title[0], &look)], &words) {
            assert!(Instant::now() < end, "press {press}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// What is seen of it is better than nothing.
#[test]
fn a_film_that_is_damaged_further_on_stays_when_somebody_asks_again() {
    let (_one, card) = card();
    let media = media();
    let path = media.path().join("turns.mov");
    let mut bytes = std::fs::read(&path).unwrap();
    // Each picture begins with the name of its kind.
    let mut begins = (0..bytes.len()).filter(|at| bytes[*at..].starts_with(b"1TXD"));
    let second = begins.nth(1).unwrap();
    bytes[second] = b'X';
    std::fs::write(path, bytes).unwrap();
    let mut wall = Live::new(&card, media.path());
    wall.go(scene(&[film("film", "turns.mov", ALL)]), 0.0);
    near(wall.draw(0.99).pixel(10, 10), [252, 0, 0, 255], 4);
    let end = Instant::now() + Duration::from_secs(20);
    while wall.draw_with(1.5).1.is_empty() {
        assert!(Instant::now() < end, "it is never told");
        std::thread::sleep(Duration::from_millis(5));
    }
    wall.wall.try_again();
    let (still, troubles) = wall.draw_with(1.5);
    near(still.pixel(10, 10), RED, 0);
    assert_eq!(troubles.len(), 1, "{troubles:?}");
}

/// A film and letters, each around the middle of its own place.
#[test]
fn what_swells_is_larger_while_it_comes() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Live::new(&card, media.path());
    let mut square = film("film", "red.mov", [800.0, 130.0, 100.0, 100.0]);
    let mut word = text("text", "MIER", [1720.0, 0.0, 860.0, 360.0]);
    for one in [&mut square, &mut word] {
        (one.fade, one.swells) = (Some(10.0), true);
    }
    wall.go(scene(&[square, word]), 0.0);
    // Half of it is seen, and it is larger by a twentieth: by 2.5 points on each side.
    let half = wall.draw(7.5);
    for (x, red) in [(796, 0), (799, 128), (900, 128), (904, 0)] {
        near(half.pixel(x, 180), [red, 0, 0, 255], 2);
    }
    for y in [128, 231] {
        near(half.pixel(850, y), [128, 0, 0, 255], 2);
    }
    let whole = wall.draw(10.0);
    near(whole.pixel(799, 180), BLACK, 0);
    near(whole.pixel(801, 180), RED, 0);
    // The letters too: the columns from the first to the last that has something of them.
    let wide = |still: &Still| {
        let has_some = |x: &u32| (0..360).any(|y| still.pixel(*x, y) != BLACK);
        let mut columns = (1720..2580).filter(has_some);
        (columns.next().unwrap(), columns.next_back().unwrap())
    };
    let ((from, to), (left, right)) = (wide(&half), wide(&whole));
    let larger = f64::from(to - from) / f64::from(right - left);
    assert!((1.03..1.07).contains(&larger), "{larger}");
    assert!(
        (from + to).abs_diff(left + right) <= 4,
        "{from} {to}, {left} {right}"
    );
}

/// While it waits the wall is drawn many times without it.
#[test]
fn what_waits_to_come_is_ready_when_it_is_seen() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Live::new(&card, media.path());
    let mut square = film("film", "red.mov", [0.0, 0.0, 400.0, 200.0]);
    let mut word = text("text", "MIER", [1720.0, 0.0, 860.0, 360.0]);
    for one in [&mut square, &mut word] {
        (one.fade, one.swells) = (Some(3.0), true);
    }
    wall.go(scene(&[square, word]), 0.0);
    for at in [0.5, 1.0] {
        let waits = wall.draw(at);
        assert_eq!(count(&waits, [0, 0, 2580, 360], BLACK), 2580 * 360);
    }
    let half = wall.draw(2.25);
    near(half.pixel(200, 100), [128, 0, 0, 255], 2);
    assert!(count(&half, [1720, 0, 860, 360], BLACK) < 860 * 360 - 500);
}

#[test]
fn a_scene_that_comes_back_later_waits_for_its_film() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Live::new(&card, media.path());
    let red = scene(&[film("film", "red.mov", ALL)]);
    wall.go(red.clone(), 0.0);
    wall.draw(2.0);
    wall.go(scene(&[]), 10.0);
    for at in [10.5, 11.5, 12.0] {
        wall.draw(at);
    }
    wall.go(red, 20.0);
    near(wall.draw(20.5).pixel(100, 100), [128, 0, 0, 255], 2);
}

/// As when somebody brings a film and a font while the page is open.
#[test]
fn a_still_has_what_was_brought_since_the_last_one() {
    let (_one, card) = card();
    let (media, letters) = (media(), tempfile::tempdir().unwrap());
    let mut stills = Stills::new(&card, &hall(), media.path(), letters.path()).unwrap();
    let both = scene(&[film("film", "late.mov", ALL), text("názov", "MIER", ALL)]);
    let (still, troubles) = stills.take(&both, &look()).unwrap();
    assert_eq!(troubles.len(), 2, "{troubles:?}");
    near(still.pixel(10, 10), BLACK, 0);

    let [red, late] = ["red.mov", "late.mov"].map(|name| media.path().join(name));
    std::fs::copy(red, late).unwrap();
    let font = "Anton-Regular.ttf";
    std::fs::copy(fonts().join(font), letters.path().join(font)).unwrap();
    let (still, troubles) = stills.take(&both, &look()).unwrap();
    assert!(troubles.is_empty(), "{troubles:?}");
    near(still.pixel(10, 10), RED, 0);
    assert!(count(&still, [860, 0, 860, 360], WHITE) > 500);
}

/// Two panels that hang apart. What they show lies side by side in the first output, without the gap; the
/// right one is twice as large in the second, and the third is the whole stage for people.
fn apart() -> Layout {
    let stage = r#"
        size = [1000, 400]
        output = [
            { name = "A", size = [400, 100] },
            { name = "B", size = [400, 200] },
            { name = "prehľad", size = [500, 200], overview = true },
        ]
        [[panel]]
        name = "ľavý"
        place = [0, 100, 200, 100]
        map = [0, 0, 200, 100]
        to = [{ output = "A", at = [0, 0, 200, 100] }]
        [[panel]]
        name = "pravý"
        place = [600, 100, 200, 100]
        map = [200, 0, 200, 100]
        to = [
            { output = "A", at = [200, 0, 200, 100] },
            { output = "B", at = [0, 0, 400, 200] },
        ]
    "#;
    toml::from_str(stage).unwrap()
}

/// Draws a scene on a stage of its own.
fn still_on(layout: Layout, elements: &[Element]) -> Still {
    assert_eq!(layout.check(), []);
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &Arc::new(layout), media.path(), &fonts()).unwrap();
    let (still, troubles) = stills.take(&scene(elements), &look()).unwrap();
    assert_eq!(troubles, []);
    still
}

fn colour(name: &str, colour: [u8; 4], place: [f32; 4]) -> Element {
    let [red, green, blue, _] = colour;
    element(name, Source::Colour(Colour([red, green, blue])), place)
}

#[test]
fn a_picture_goes_on_behind_the_gap_between_two_panels() {
    // A stripe that begins on the left panel, is longest behind the gap and ends on the right one.
    let stripe = colour("pás", RED, [100.0, 120.0, 600.0, 20.0]);
    let still = still_on(apart(), &[stripe]);
    assert_eq!([still.width, still.height], [500, 500]);
    // Side by side: 100 points of each panel.
    assert_eq!(count(&still, [0, 0, 500, 100], RED), 200 * 20);
    assert_eq!(count(&still, [100, 20, 200, 20], RED), 200 * 20);
    // Twice as large, and only on its half of the panel.
    assert_eq!(count(&still, [0, 100, 500, 200], RED), 200 * 40);
    assert_eq!(count(&still, [0, 140, 200, 40], RED), 200 * 40);
    // Half as large, each panel at its place. Behind the gap there is nothing.
    assert_eq!(count(&still, [0, 300, 500, 200], RED), 2 * 50 * 10);
    assert_eq!(count(&still, [50, 360, 50, 10], RED), 50 * 10);
    assert_eq!(count(&still, [300, 360, 50, 10], RED), 50 * 10);
}

#[test]
fn a_film_for_a_map_of_the_panels_comes_to_each_of_them_and_keeps_its_place_among_the_others() {
    let below = colour("pod", RED, [0.0, 100.0, 1000.0, 50.0]);
    // White on what the left panel has of the map, blue on the other one.
    let mut film = film("film", "still.png", [0.0, 0.0, 400.0, 100.0]);
    film.mapped = true;
    let above = colour("nad", GREEN, [0.0, 190.0, 1000.0, 10.0]);
    let still = still_on(apart(), &[below, film, above]);
    assert_eq!(count(&still, [0, 0, 500, 100], RED), 0);
    for (x, wanted) in [(10, WHITE), (190, WHITE), (210, BLUE), (390, BLUE)] {
        near(still.pixel(x, 10), wanted, 2);
        near(still.pixel(x, 85), wanted, 2);
        near(still.pixel(x, 95), GREEN, 0);
    }
    near(still.pixel(200, 110), BLUE, 2);
    // For people it is where the panels are.
    near(still.pixel(50, 360), WHITE, 2);
    near(still.pixel(350, 360), BLUE, 2);
    near(still.pixel(200, 360), BLACK, 0);
}

#[test]
fn an_element_is_only_on_the_panels_it_is_for() {
    let mut one = colour("jeden", RED, [0.0, 0.0, 1000.0, 400.0]);
    one.on = vec!["pravý".into()];
    let mut each = text("každý", "H", ALL);
    each.place = None;
    each.each = true;
    each.on = vec!["ľavý".into(), "pravý".into()];
    let still = still_on(apart(), &[one, each]);
    near(still.pixel(5, 5), BLACK, 0);
    near(still.pixel(205, 5), RED, 0);
    near(still.pixel(5, 105), RED, 0);
    // A letter of its own in the middle of each.
    let [left, right] = [0, 200].map(|x| count(&still, [x + 50, 0, 100, 100], WHITE));
    assert!(left > 500 && left.abs_diff(right) < 20, "{left} {right}");
    assert_eq!(count(&still, [0, 0, 400, 100], WHITE), left + right);
}

#[test]
fn letters_are_painted_as_fine_as_the_panel_that_shows_them_largest() {
    // An edge of a letter goes from black to white in a point or two, also where it is twice as large.
    let still = still_on(
        apart(),
        &[text("nadpis", "H", [600.0, 100.0, 200.0, 100.0])],
    );
    let grey = |[left, top, width, height]: [u32; 4]| {
        let part = still.part([left, top], [width, height]);
        let points = part.rgba.as_chunks::<4>().0.iter();
        points.filter(|point| (30..225).contains(&point[0])).count() as f32
    };
    let (small, large) = (grey([200, 0, 200, 100]), grey([0, 100, 400, 200]));
    let white = count(&still, [0, 100, 400, 200], WHITE);
    assert!(white > 4000, "{white}");
    // Only the edges are longer. Letters that were made larger have four times as many grey points.
    assert!(large < 3.0 * small.max(150.0), "{small} {large}");
}

#[test]
fn a_panel_has_its_brightness_and_its_shape_but_people_see_the_scene_as_it_is() {
    let mut layout = apart();
    layout.panels[0].tone.brightness = 0.5;
    // Without its right half.
    layout.panels[1].shape = vec![vec![[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]]];
    let still = still_on(layout, &[colour("farba", WHITE, [0.0, 0.0, 1000.0, 400.0])]);
    near(still.pixel(100, 50), [128, 128, 128, 255], 1);
    near(still.pixel(290, 50), WHITE, 0);
    near(still.pixel(310, 50), BLACK, 0);
    near(still.pixel(190, 200), WHITE, 0);
    near(still.pixel(210, 200), BLACK, 0);
    near(still.pixel(50, 360), WHITE, 0);
    // There is no light there, so nobody sees one.
    near(still.pixel(340, 360), WHITE, 0);
    near(still.pixel(360, 360), BLACK, 0);
}

/// Every setting once on a panel, and once on an output.
#[test]
fn panels_and_outputs_have_their_colours_to_a_point_or_two() {
    let tones = [
        [0.5, 1.0, 0.0, 0.0, 0.0],
        [0.6, 1.053, 0.0, 0.0, 0.0],
        [1.0, 0.7, 0.0, 0.0, 0.0],
        [0.5, 1.5, 0.5, 0.0, -0.3],
        [1.3, 0.5, 0.3, -0.3, 0.0],
        [0.7, 1.5, -0.3, 0.3, 0.1],
        [1.5, 1.5, 0.2, 0.0, -0.2],
        [1.0, 1.5, 0.4, -0.4, 0.0],
        [1.0, 1.0, -1.0, 1.0, 0.0],
        [0.0, 2.0, 0.0, 0.0, 1.0],
        [2.0, 2.0, 0.0, -0.1, 0.0],
    ];
    let tones = tones.map(|[brightness, contrast, red, green, blue]| Tone {
        brightness,
        contrast,
        colour: [red, green, blue],
    });
    let many = tones.len();
    let output = |name: String, height, tone| Output {
        name,
        size: [50, height],
        overview: false,
        tone,
    };
    let mut layout = Layout::plain([50.0, 10.0]);
    let usual = layout.panels[0].clone();
    let strip = |number: usize| Place::from([0.0, number as f32 * 10.0, 50.0, 10.0]);
    let to = |output: String, at| To {
        output,
        at,
        turn: Turn::NONE,
    };
    let own = tones.iter().enumerate().map(|(number, tone)| Panel {
        name: format!("panel {number}"),
        to: vec![to("panely".into(), strip(number))],
        tone: *tone,
        ..usual.clone()
    });
    layout.panels = own.collect();
    let name = |number: usize| format!("výstup {number}");
    layout.panels.push(Panel {
        name: "všade".into(),
        to: (0..many).map(|one| to(name(one), strip(0))).collect(),
        ..usual
    });
    layout.outputs = vec![output("panely".into(), 10 * many as u32, Tone::USUAL)];
    let outputs = tones.iter().enumerate();
    (layout.outputs).extend(outputs.map(|(number, tone)| output(name(number), 10, *tone)));

    let greys = [0, 32, 96, 160, 255];
    let elements: Vec<_> = (greys.iter().enumerate())
        .map(|(number, grey)| {
            let place = [number as f32 * 10.0, 0.0, 10.0, 10.0];
            colour(&format!("sivá {number}"), [*grey; 4], place)
        })
        .collect();
    let begins: Vec<_> = layout.places().map(|(begin, _)| begin).collect();
    let still = still_on(layout, &elements);
    let wanted = |steps: &[Step], grey: u8| {
        let mut is = [f32::from(grey) / 255.0; 3];
        for step in steps {
            is = [0, 1, 2].map(|one| (is[one] * step.times[one] + step.plus[one]).clamp(0.0, 1.0));
        }
        let [red, green, blue] = is.map(|is| (is * 255.0).round() as u8);
        [red, green, blue, 255]
    };
    for (number, tone) in tones.into_iter().enumerate() {
        for (column, grey) in greys.into_iter().enumerate() {
            let x = column as u32 * 10 + 5;
            let [left, top] = begins[0];
            let panel = still.pixel(left + x, top + number as u32 * 10 + 5);
            near(panel, wanted(&steps(tone, Tone::USUAL), grey), 2);
            let [left, top] = begins[1 + number];
            let output = still.pixel(left + x, top + 5);
            near(output, wanted(&steps(Tone::USUAL, tone), grey), 2);
        }
    }
}

/// A shape is there so that nothing shines where there are no lights.
#[test]
fn a_panel_that_is_made_lighter_is_still_dark_where_it_has_no_lights() {
    let mut layout = apart();
    layout.panels[0].shape = vec![vec![[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]]];
    layout.panels[0].tone.colour = [0.0, 0.5, 0.0];
    let still = still_on(layout, &[colour("farba", RED, [0.0, 0.0, 1000.0, 400.0])]);
    near(still.pixel(50, 50), [255, 128, 0, 255], 1);
    near(still.pixel(150, 50), BLACK, 0);
}

#[test]
fn a_change_on_panels_that_hang_apart_has_no_dark_middle() {
    let (_one, card) = card();
    let media = media();
    let layout = Arc::new(apart());
    let mut wall = Live::on(&card, &layout, media.path());
    let mut map = film("film", "red.mov", [0.0, 0.0, 400.0, 100.0]);
    map.mapped = true;
    let stage = film("film", "green.mov", [0.0, 0.0, 1000.0, 400.0]);
    wall.go(scene(&[map]), 0.0);
    let first = wall.draw(10.0);
    assert_eq!(count(&first, [0, 0, 400, 100], RED), 400 * 100);
    assert_eq!(count(&first, [0, 100, 400, 200], RED), 400 * 200);
    wall.go(scene(&[stage]), 10.0);
    let middle = wall.draw(10.5);
    for (x, y) in [(10, 10), (390, 90), (200, 200), (50, 360), (350, 360)] {
        near(middle.pixel(x, y), [128, 128, 0, 255], 2);
    }
    near(middle.pixel(200, 360), BLACK, 0);
    let end = wall.draw(12.0);
    assert_eq!(count(&end, [0, 0, 400, 100], GREEN), 400 * 100);
}

#[test]
fn panels_can_be_moved_while_a_scene_is_shown() {
    let (_one, card) = card();
    let media = media();
    let layout = Arc::new(apart());
    let mut wall = Live::on(&card, &layout, media.path());
    wall.go(
        scene(&[colour("pás", RED, [100.0, 100.0, 50.0, 100.0])]),
        0.0,
    );
    assert_eq!(count(&wall.draw(5.0), [100, 0, 50, 100], RED), 50 * 100);
    let mut moved = apart();
    moved.panels[0].place.left = 60.0;
    let moved = Arc::new(moved);
    wall.wall.stand(&moved).unwrap();
    wall.stage.stand(&moved, 5.0);
    assert_eq!(count(&wall.draw(6.0), [40, 0, 50, 100], RED), 50 * 100);
}

#[test]
fn the_photo_of_the_stage_is_behind_the_panels_where_people_look_and_nowhere_else() {
    let mut layout = apart();
    let all = Place::from([0.0, 0.0, 1000.0, 400.0]);
    // White on the left half, blue on the right one.
    layout.backdrop = Some(Backdrop {
        file: "still.png".into(),
        place: Some(all),
        brightness: 0.5,
    });
    let stripe = colour("pás", RED, [0.0, 100.0, 100.0, 100.0]);
    let still = still_on(layout.clone(), &[stripe]);
    // No LED has anything of it.
    assert_eq!(count(&still, [100, 0, 400, 300], BLACK), 400 * 300);
    near(still.pixel(50, 50), RED, 0);
    // Half as bright around the panels, and the panels are dark where the scene has nothing.
    near(still.pixel(10, 310), [128, 128, 128, 255], 2);
    near(still.pixel(490, 490), [0, 0, 128, 255], 2);
    near(still.pixel(10, 375), RED, 0);
    assert_eq!(count(&still, [50, 350, 50, 50], BLACK), 50 * 50);
    assert_eq!(count(&still, [300, 350, 100, 50], BLACK), 100 * 50);

    // All is ready with the photo, and not before.
    let (_one, card) = card();
    let media = media();
    let mut live = Live::on(&card, &Arc::new(layout.clone()), media.path());
    let end = Instant::now() + Duration::from_secs(20);
    while !live.wall.get_ready([], &Said::default()) {
        assert!(Instant::now() < end, "the photo was never ready");
        std::thread::sleep(Duration::from_millis(5));
    }
    near(live.draw(0.0).pixel(10, 310), [128, 128, 128, 255], 2);

    // One that is not there is told, and the scene is seen.
    layout.backdrop.as_mut().unwrap().file = "nowhere.png".into();
    let mut stills = Stills::new(&card, &Arc::new(layout), media.path(), &fonts()).unwrap();
    let stripe = colour("pás", RED, [0.0, 100.0, 100.0, 100.0]);
    let (still, troubles) = stills.take(&scene(&[stripe]), &look()).unwrap();
    near(still.pixel(10, 375), RED, 0);
    near(still.pixel(10, 310), BLACK, 0);
    let named: Vec<_> = troubles.iter().map(|one| one.element.as_str()).collect();
    assert_eq!(named, ["fotka pódia"]);
}

#[test]
fn stills_can_be_of_one_stage_after_the_other() {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let scene = scene(&[colour("farba", RED, [0.0, 0.0, 700.0, 150.0])]);
    let mut moved = apart();
    moved.panels[1].place.left = 500.0;
    let sizes = [(hall(), 0), (apart().into(), 1), (moved.into(), 1)];
    for (layout, more) in sizes.iter().chain(&sizes) {
        stills.stand(layout).unwrap();
        let (still, troubles) = stills.take(&scene, &look()).unwrap();
        assert_eq!(troubles, []);
        assert_eq!([still.width, still.height], layout.points());
        let wanted = match (more, layout.panels[1].place.left) {
            (0, _) => 700 * 150,
            // Half of the left panel, and what the right one has of it, in all three outputs.
            (_, 600.0) => 200 * 50 + 100 * 50 + 200 * 100 + 100 * 25 + 50 * 25,
            _ => 200 * 50 + 200 * 50 + 400 * 100 + 100 * 25 + 100 * 25,
        };
        let all = [0, 0, still.width, still.height];
        assert_eq!(count(&still, all, RED), wanted);
    }
}

/// One panel that is fed four times, hanging in each way that there is, and once more half beside its output.
/// It has a shape of its own, and none of its sides is like another.
fn four_ways() -> Layout {
    let stage = r#"
        size = [300, 200]
        output = [
            { name = "0", size = [200, 100] },
            { name = "90", size = [100, 200] },
            { name = "180", size = [200, 100] },
            { name = "270", size = [100, 200] },
            { name = "kus", size = [60, 120] },
        ]
        [[panel]]
        name = "panel"
        place = [50, 40, 200, 100]
        to = [
            { output = "0", at = [0, 0, 200, 100] },
            { output = "90", at = [0, 0, 100, 200], turn = 90 },
            { output = "180", at = [0, 0, 200, 100], turn = 180 },
            { output = "270", at = [0, 0, 100, 200], turn = 270 },
            { output = "kus", at = [-30, -20, 100, 200], turn = 90 },
        ]
        tone = { brightness = 0.7 }
        shape = [[[0, 0], [1, 0], [1, 1], [0.1, 1]], [[0.8, 0.1], [0.9, 0.1], [0.9, 0.6]]]
    "#;
    toml::from_str(stage).unwrap()
}

/// How many of these points are not the same. One on an edge can be rounded to the other side.
fn others(one: impl Iterator<Item = [u8; 4]>, other: impl Iterator<Item = [u8; 4]>) -> usize {
    let is_other = |(one, other): &([u8; 4], [u8; 4])| {
        let mut both = one.iter().zip(other);
        both.any(|(one, other)| one.abs_diff(*other) > 12)
    };
    one.zip(other).filter(is_other).count()
}

#[test]
fn a_panel_that_hangs_turned_shows_the_same_as_one_that_does_not() {
    let (_one, card) = card();
    let media = media();
    let layout = Arc::new(four_ways());
    let mut wall = Live::on(&card, &layout, media.path());
    let mut logo = film("logo", "still.png", [70.0, 50.0, 60.0, 30.0]);
    logo.place.as_mut().unwrap().turn = 20.0;
    let mut title = text("nadpis", "Ľ7", [120.0, 40.0, 130.0, 100.0]);
    title.paint.shadow = Some(Shadow {
        right: 9.0,
        down: 4.0,
        blur: 3.0,
        colour: Colour([0, 255, 0]),
        share: 1.0,
    });
    let ground = film("film", "red.mov", [0.0, 0.0, 300.0, 120.0]);
    wall.go(scene(&[ground, logo.clone(), title]), 0.0);
    // The second one is seen while the scene changes into another one.
    let first = wall.draw(5.0);
    wall.go(scene(&[film("film", "green.mov", ALL), logo]), 5.0);
    let middle = wall.draw(5.4);
    let begins: Vec<[u32; 2]> = layout.places().map(|(begin, _)| begin).collect();
    let points = || (0..100).flat_map(|y| (0..200).map(move |x| [x, y]));
    for still in [&first, &middle] {
        // As people see it, and not as it goes to the panel.
        let seen = |turn: usize| {
            let [left, top] = begins[turn];
            points().map(move |[x, y]| {
                let [right, down] = [199 - x, 99 - y];
                let [x, y] = [[x, y], [y, right], [right, down], [down, x]][turn];
                still.pixel(left + x, top + y)
            })
        };
        let colours: std::collections::BTreeSet<_> = seen(0).collect();
        assert!(colours.len() > 100, "{}", colours.len());
        for turn in [1, 2, 3] {
            let others = others(seen(turn), seen(0));
            assert!(others < 60, "{turn}: {others} points are others");
        }
        // The part of it is where it is in the whole one.
        let part = |[left, top]: [u32; 2]| {
            let points = (0..120).flat_map(|y| (0..60).map(move |x| [x, y]));
            points.map(move |[x, y]| still.pixel(left + x, top + y))
        };
        let [left, top] = begins[1];
        let others = others(part(begins[4]), part([left + 30, top + 20]));
        assert!(others < 20, "{others} points of the part are others");
    }
}

/// Its output shows a part of it, and no picture of the card has as many points as all of it.
#[test]
fn a_panel_with_a_shape_can_be_much_larger_than_its_output() {
    let mut layout = apart();
    let panel = &mut layout.panels[0];
    panel.to[0].at = Place::from([-7900.0, 0.0, 16000.0, 100.0]);
    // Without its right half, which begins at the 100th point of the output.
    panel.shape = vec![vec![[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]]];
    layout.panels.truncate(1);
    let still = still_on(layout, &[colour("farba", WHITE, [0.0, 0.0, 1000.0, 400.0])]);
    near(still.pixel(90, 50), WHITE, 0);
    near(still.pixel(110, 50), BLACK, 0);
}

/// What is seen in the middle of a screen where the second colour lies on the first one.
fn mixed(below: [u8; 4], above: [u8; 4], how: impl Fn(&mut Element)) -> [u8; 4] {
    let mut over = colour("hore", above, ALL);
    how(&mut over);
    let (still, troubles) = still(&[colour("dole", below, ALL), over]);
    assert!(troubles.is_empty(), "{troubles:?}");
    still.pixel(400, 200)
}

#[test]
fn each_way_to_lie_on_what_is_below_is_its_own() {
    let (below, above) = ([200, 100, 50, 255], [100, 200, 80, 255]);
    for (blend, wanted) in [
        (Blend::Over, [100, 200, 80]),
        (Blend::Add, [255, 255, 130]),
        (Blend::Screen, [222, 222, 114]),
        (Blend::Lighten, [200, 200, 80]),
        (Blend::Multiply, [78, 78, 16]),
        (Blend::Overlay, [188, 157, 31]),
        (Blend::SoftLight, [178, 144, 41]),
        (Blend::Dodge, [255, 255, 73]),
        (Blend::Burn, [115, 57, 0]),
        (Blend::Difference, [100, 100, 30]),
    ] {
        let found = mixed(below, above, |one| one.blend = blend);
        let wanted = [wanted[0], wanted[1], wanted[2], 255];
        let is_near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(is_near, "{blend:?}: {found:?} and not {wanted:?}");
    }
    // With half of its share it goes half of the way, as it does in Arena: to a sum that is white at most
    // (measured, #77).
    let half = |one: &mut Element| (one.blend, one.paint.share) = (Blend::Add, 0.5);
    near(mixed(below, above, half), [228, 178, 90, 255], 1);
}

#[test]
fn colours_go_round_their_circle_and_into_their_opposite() {
    let paint = |hue, invert| {
        move |one: &mut Element| {
            one.paint = Paint {
                hue,
                invert,
                ..Paint::default()
            };
        }
    };
    near(mixed(BLACK, RED, paint(120.0, [0.0; 3])), GREEN, 1);
    near(
        mixed(BLACK, RED, paint(0.0, [1.0; 3])),
        [0, 255, 255, 255],
        1,
    );
    near(
        mixed(BLACK, RED, paint(0.0, [0.0, 1.0, 0.0])),
        [255, 255, 0, 255],
        1,
    );
}

/// The first screen with a picture on green, painted so: white on the left and another colour on the right.
fn painted(file: &str, change: impl Fn(&mut Paint)) -> Still {
    let mut picture = film("obraz", file, FIRST);
    change(&mut picture.paint);
    let (still, troubles) = still(&[colour("dole", GREEN, ALL), picture]);
    assert!(troubles.is_empty(), "{troubles:?}");
    still
}

#[test]
fn a_palette_gives_each_light_its_colour() {
    let of = |colours: &[[u8; 3]]| {
        let palette: Vec<_> = colours.iter().copied().map(Colour).collect();
        quarters(&painted("half.png", |paint| {
            paint.palette = palette.clone()
        }))
    };
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    assert_eq!(of(&[red, blue]), [BLUE, RED]);
    assert_eq!(of(&[red, [1, 2, 3], blue]), [BLUE, RED]);
}

#[test]
fn a_colour_without_life_is_grey_and_as_light_as_before() {
    let of = |vivid| {
        let vivid = |one: &mut Element| one.paint.vivid = vivid;
        mixed(BLACK, [200, 100, 50, 255], vivid)
    };
    near(of(1.0), [200, 100, 50, 255], 1);
    let [red, green, blue, _] = of(0.0);
    assert!(
        red.abs_diff(green) <= 1 && green.abs_diff(blue) <= 1,
        "{red} {green} {blue}"
    );
    assert!((50..200).contains(&red), "{red}");
    let [red, green, blue, _] = of(1.5);
    assert!(red > 205 && blue < 45, "{red} {green} {blue}");
}

#[test]
fn a_picture_has_the_light_and_the_contrast_that_somebody_gives_it() {
    let of = |change: fn(&mut Paint)| {
        let change = |one: &mut Element| change(&mut one.paint);
        mixed(BLACK, [200, 100, 50, 255], change)
    };
    near(of(|paint| paint.brightness = 0.5), [100, 50, 25, 255], 1);
    // Away from the middle of all light, or nearer to it.
    near(of(|paint| paint.contrast = 0.5), [164, 114, 89, 255], 1);
    near(of(|paint| paint.contrast = 1.5), [236, 86, 11, 255], 1);
    near(of(|paint| paint.saturation = 0.0), [125, 125, 125, 255], 1);
    near(of(|paint| paint.saturation = 0.5), [162, 112, 87, 255], 1);
}

#[test]
fn a_pale_colour_gets_more_life_than_a_full_one() {
    /// How far its strongest and its weakest part are from each other.
    fn life(colour: [u8; 4], vibrance: f32) -> i32 {
        let [red, green, blue, _] = mixed(BLACK, colour, |one| one.paint.vibrance = vibrance);
        let all = [red, green, blue].map(i32::from);
        all.iter().max().unwrap() - all.iter().min().unwrap()
    }
    let (pale, full) = ([150, 125, 100, 255], [230, 120, 10, 255]);
    assert!((life(pale, 0.0) - 50).abs() <= 1 && (life(full, 0.0) - 220).abs() <= 1);
    let more = [pale, full].map(|one| life(one, 1.0) - life(one, 0.0));
    assert!(more[0] > 10 && more[1] < more[0], "{more:?}");
    let less = [pale, full].map(|one| life(one, 0.0) - life(one, -1.0));
    assert!(less[1] > 30 && less[1] > less[0], "{less:?}");
}

#[test]
fn what_is_dark_in_a_picture_can_be_clear() {
    let of = |from, to| {
        quarters(&painted("half.png", |paint| {
            paint.clear = Some(Clear { from, to })
        }))
    };
    assert_eq!(of(0.0, 1.0), [WHITE, GREEN]);
    assert_eq!(of(1.0, 0.0), [GREEN, BLACK]);
    // Half of what is black is seen when it lies in the middle of both.
    let [white, black] = of(-1.0, 1.0);
    assert_eq!(white, WHITE);
    near(black, [0, 128, 0, 255], 2);
}

#[test]
fn what_is_bright_shines_over_what_is_beside_it() {
    let bloom = |from, share| {
        move |paint: &mut Paint| {
            let blur = 60.0;
            paint.bloom = Some(Bloom { from, blur, share });
        }
    };
    let dark = |still: &Still| [445, 840].map(|x| still.pixel(x, 180)[0]);
    let plain = dark(&painted("half.png", |_| {}));
    assert_eq!(plain, [0, 0]);
    let [near, far] = dark(&painted("half.png", bloom(0.5, 1.0)));
    assert!(near > 20 && far < 5, "{near} {far}");
    let [twice, _] = dark(&painted("half.png", bloom(0.5, 2.0)));
    assert!(
        twice.abs_diff(2 * near) <= 4,
        "{twice} and not twice {near}"
    );
    // Nothing is brighter than white.
    assert_eq!(dark(&painted("half.png", bloom(1.0, 1.0))), plain);
}

#[test]
fn a_coarse_blur_goes_as_far_as_it_says_to_each_side() {
    let coarse = |across, down| {
        move |paint: &mut Paint| {
            let (step, width) = (2.0, 0.5);
            paint.coarse = Some(Coarse {
                across,
                down,
                step,
                width,
            });
        }
    };
    // Between the two halves it is soft anyway over the width of one point of the still, 27 here.
    let beside = |still: &Still| [460, 500].map(|x| still.pixel(x, 180)[0]);
    assert_eq!(beside(&painted("half.png", |_| {})), [0, 0]);
    let [near, far] = beside(&painted("half.png", coarse(50.0, 0.0)));
    assert!(near > 20 && far == 0, "{near} {far}");
    assert_eq!(beside(&painted("half.png", coarse(0.0, 50.0))), [0, 0]);
    // The other way round for what lies above something else.
    let below = |coarse: &dyn Fn(&mut Paint)| painted("upper.png", coarse).pixel(430, 220)[0];
    assert_eq!(below(&|_| {}), 0);
    assert_eq!(below(&coarse(50.0, 0.0)), 0);
    assert!(below(&coarse(0.0, 50.0)) > 20);
}

#[test]
fn grain_throws_the_points_about_and_every_time_anew() {
    let of = |grain: Grain, at| {
        let mut picture = film("obraz", "half.png", FIRST);
        picture.paint.grain = Some(grain);
        let (_one, card) = card();
        let media = media();
        let mut live = Live::new(&card, media.path());
        live.go(scene(&[picture]), 0.0);
        live.draw(at)
    };
    let plain = Grain {
        across: 40.0,
        down: 0.0,
        grey: 0.0,
        light: 0.0,
    };
    let still = of(plain, 2.0);
    let whites = |still: &Still, left| count(still, [left, 100, 20, 100], WHITE);
    // Near the middle some are white and some are black, and farther away none are others.
    let [left, right] = [400, 440].map(|left| whites(&still, left));
    assert!((1_000..1_990).contains(&left), "{left}");
    assert!((10..1_000).contains(&right), "{right}");
    assert_eq!([340, 500].map(|left| whites(&still, left)), [2_000, 0]);
    assert_eq!(of(plain, 2.0).rgba, still.rgba);
    assert_ne!(of(plain, 2.01).rgba, still.rgba);
}

#[test]
fn grain_can_take_colour_away_and_make_lighter() {
    let of = |grey, light| {
        let mut plain = colour("farba", [90, 30, 30, 255], FIRST);
        plain.paint.grain = Some(Grain {
            across: 0.0,
            down: 0.0,
            grey,
            light,
        });
        let still = still(&[plain]).0;
        let points = (0..100).flat_map(|y| (0..100).map(move |x| [300 + x, 100 + y]));
        let points: Vec<_> = points.map(|[x, y]| still.pixel(x, y)).collect();
        let least = |side: usize| points.iter().map(|point| point[side]).min().unwrap();
        let most = |side: usize| points.iter().map(|point| point[side]).max().unwrap();
        [[least(0), most(0)], [least(1), most(1)]]
    };
    assert_eq!(of(0.0, 0.0), [[90, 90], [30, 30]]);
    let near = |found: [[u8; 2]; 2], wanted: [[u8; 2]; 2]| {
        let all = found.iter().flatten().zip(wanted.iter().flatten());
        let is_near = all.clone().all(|(one, other)| one.abs_diff(*other) <= 2);
        assert!(is_near, "{found:?} and not {wanted:?}");
    };
    // From twice to three times as light.
    near(of(0.0, 1.0), [[180, 255], [60, 90]]);
    // With a quarter it loses from a quarter to a half of its colour.
    let [red, green] = of(0.25, 0.0);
    assert!(red[0] > 55 && red[1] < 88 && red[1] - red[0] > 5, "{red:?}");
    assert!(
        green[0] > 32 && green[1] < 55 && green[1] - green[0] > 2,
        "{green:?}"
    );
}

/// What is at a quarter and at three quarters of the first screen, and the same lower down.
fn quarters(still: &Still) -> [[u8; 4]; 2] {
    let at = |x| still.pixel(x, 90);
    for x in [215, 645] {
        assert_eq!(still.pixel(x, 270), at(x), "it is the same above and below");
    }
    [at(215), at(645)]
}

#[test]
fn an_element_is_seen_as_in_a_mirror() {
    let one = [0.0, 0.0, 860.0, 360.0];
    let seen = |flip, turn, fit| {
        let mut film = film("film", "still.png", one);
        (film.flip, film.fit) = (flip, fit);
        film.place.as_mut().unwrap().turn = turn;
        quarters(&still(&[film]).0)
    };
    assert_eq!(seen(Flip::None, 0.0, Fit::Cover), [WHITE, BLUE]);
    assert_eq!(seen(Flip::Across, 0.0, Fit::Cover), [BLUE, WHITE]);
    assert_eq!(seen(Flip::Across, 0.0, Fit::Whole), [BLUE, WHITE]);
    assert_eq!(seen(Flip::Down, 0.0, Fit::Cover), [WHITE, BLUE]);
    assert_eq!(seen(Flip::Both, 0.0, Fit::Cover), [BLUE, WHITE]);
    // It is turned after that.
    assert_eq!(seen(Flip::Across, 180.0, Fit::Cover), [WHITE, BLUE]);
}

#[test]
fn what_is_top_becomes_bottom() {
    let place = [0.0, 0.0, 360.0, 360.0];
    let seen = |flip| {
        // Turned by a quarter, its white half is at the top.
        let mut film = film("film", "still.png", place);
        (film.flip, film.place.as_mut().unwrap().turn) = (flip, 90.0);
        let still = still(&[film]).0;
        [still.pixel(180, 90), still.pixel(180, 270)]
    };
    assert_eq!(seen(Flip::None), [WHITE, BLUE]);
    assert_eq!(seen(Flip::Across), [BLUE, WHITE]);
    assert_eq!(seen(Flip::Down), [WHITE, BLUE]);
}

/// The box around all that is lit in the first screen.
fn around(still: &Still) -> [u32; 4] {
    let lit = lit(still, [0, 0, 860, 360]);
    let side = |at: usize| lit.iter().map(move |(point, _)| point[at]);
    [
        side(0).min().unwrap(),
        side(1).min().unwrap(),
        side(0).max().unwrap(),
        side(1).max().unwrap(),
    ]
}

/// Letters lie where the words say, which is not in the middle. In a mirror they are on the other side.
#[test]
fn letters_are_mirrored_with_all_of_their_place() {
    let seen = |flip| {
        let mut words = text("slovo", "LA", [0.0, 0.0, 860.0, 360.0]);
        words.flip = flip;
        let (_one, card) = card();
        let media = media();
        let mut look = look();
        let style = look.styles.get_mut("nadpis").unwrap();
        (style.across, style.down) = (wall_core::Across::Left, wall_core::Down::Top);
        let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
        stills.take(&scene(&[words]), &look).unwrap().0
    };
    let usual = seen(Flip::None);
    let [left, top, right, bottom] = around(&usual);
    assert!(right < 430 && bottom < 180, "{right} {bottom}");
    let near = |found: [u32; 4], wanted: [u32; 4]| {
        let is_near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(is_near, "{found:?} and not {wanted:?}");
    };
    let across = seen(Flip::Across);
    near(around(&across), [859 - right, top, 859 - left, bottom]);
    near(
        around(&seen(Flip::Down)),
        [left, 359 - bottom, right, 359 - top],
    );
    // The long foot of the L goes the other way now: it is the last letter, and its stem is on the right.
    let stem = |still: &Still, x: u32| lit(still, [x, top, 8, bottom - top]).len();
    assert!(stem(&across, 859 - left - 8) > stem(&across, 859 - right));
}

#[test]
fn a_mask_says_where_an_element_is_seen() {
    let one = [0.0, 0.0, 860.0, 360.0];
    let seen = |how: &dyn Fn(&mut Element)| {
        let mut red = colour("červená", RED, one);
        red.mask = Some(Mask {
            file: "half.png".into(),
            fit: Fit::Cover,
            by: MaskBy::Light,
            inverted: false,
        });
        how(&mut red);
        let (still, troubles) = still(&[colour("dole", GREEN, ALL), red]);
        assert!(troubles.is_empty(), "{troubles:?}");
        still
    };
    assert_eq!(quarters(&seen(&|_| {})), [RED, GREEN]);
    let inverted = |red: &mut Element| red.mask.as_mut().unwrap().inverted = true;
    assert_eq!(quarters(&seen(&inverted)), [GREEN, RED]);
    assert_eq!(
        quarters(&seen(&|red| red.flip = Flip::Across)),
        [GREEN, RED]
    );
    let turned = |red: &mut Element| red.place.as_mut().unwrap().turn = 180.0;
    assert_eq!(quarters(&seen(&turned)), [GREEN, RED]);
    // All of the mask is twice as wide as high, so beside it there is nothing of the element.
    let whole = seen(&|red| red.mask.as_mut().unwrap().fit = Fit::Whole);
    // Its two halves go into each other over the width of one of its points.
    let row = [60, 80, 400, 460, 800].map(|x| whole.pixel(x, 180));
    assert_eq!(row, [GREEN, RED, RED, GREEN, GREEN]);
}

/// A picture on glass says more than how bright it is: also what is black in it covers.
#[test]
fn a_mask_can_count_by_what_it_covers() {
    let media = media();
    let rgba = (0..32 * 16).flat_map(|at| {
        if at % 32 < 16 {
            BLACK
        } else {
            [255, 255, 255, 0]
        }
    });
    let glass = Still {
        width: 32,
        height: 16,
        rgba: rgba.collect(),
    };
    let file = std::fs::File::create(media.path().join("glass.png")).unwrap();
    glass.write_png(file).unwrap();
    let (_one, card) = card();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let mut seen = |by| {
        let mut red = colour("červená", RED, FIRST);
        red.mask = Some(Mask {
            file: "glass.png".into(),
            fit: Fit::Cover,
            by,
            inverted: false,
        });
        let scene = scene(&[colour("dole", GREEN, ALL), red]);
        quarters(&stills.take(&scene, &look()).unwrap().0)
    };
    assert_eq!(seen(MaskBy::Cover), [RED, GREEN]);
    assert_eq!(seen(MaskBy::Light), [GREEN, GREEN]);
}

/// It lies over the place of the letters, and not over what they cover of it.
#[test]
fn a_mask_of_another_shape_is_cut_like_a_film() {
    let masked = |name: &str, file: &str, place: [f32; 4]| {
        let mut one = element(name, Source::Colour(Colour([255, 0, 0])), place);
        one.mask = Some(Mask {
            file: file.into(),
            fit: Fit::Cover,
            by: MaskBy::Light,
            inverted: false,
        });
        one
    };
    let across = masked("vedľa", "half.png", [1000.0, 200.0, 100.0, 100.0]);
    let down = masked("dolu", "upper.png", [2000.0, 200.0, 100.0, 100.0]);
    let (still, troubles) = still(&[across, down]);
    assert!(troubles.is_empty(), "{troubles:?}");
    for (x, y, colour) in [
        (1005, 250, RED),
        (1040, 250, RED),
        (1060, 250, BLACK),
        (1095, 250, BLACK),
        (2050, 205, RED),
        (2050, 240, RED),
        (2050, 260, BLACK),
        (2050, 295, BLACK),
    ] {
        near(still.pixel(x, y), colour, 2);
    }
}

#[test]
fn a_mask_over_letters_lies_over_all_of_their_place() {
    let place = [0.0, 0.0, 860.0, 360.0];
    let seen = |turn: f32, mask: bool| {
        let mut words = text("slovo", "MMMMMM", place);
        words.place.as_mut().unwrap().turn = turn;
        words.mask = mask.then(|| Mask {
            file: "half.png".into(),
            fit: Fit::Cover,
            by: MaskBy::Light,
            inverted: false,
        });
        around(&still(&[words]).0)
    };
    let [left, top, right, bottom] = seen(0.0, false);
    assert!(left < 400 && right > 460, "{left} {right}");
    let [its, _, end, _] = seen(0.0, true);
    // The black half begins at 430, and a point of the mask is 27 wide.
    assert!(its == left && (430..=457).contains(&end), "{its} {end}");
    let [its, high, end, low] = seen(180.0, true);
    assert!(
        (402..=430).contains(&its) && end.abs_diff(right) <= 1,
        "{its} {end}"
    );
    assert!(high.abs_diff(359 - bottom) <= 1 && low.abs_diff(359 - top) <= 1);
}

#[test]
fn without_its_mask_an_element_is_not_seen_and_that_is_told() {
    let mut red = colour("červená", RED, ALL);
    red.mask = Some(Mask {
        file: "nie je.png".into(),
        fit: Fit::Cover,
        by: MaskBy::Light,
        inverted: false,
    });
    let (still, troubles) = still(&[colour("dole", GREEN, ALL), red]);
    assert_eq!(still.pixel(400, 200), GREEN);
    assert!(
        matches!(&troubles[..], [one] if one.starts_with("červená: ")),
        "{troubles:?}"
    );
}

#[test]
fn a_gradient_goes_from_one_colour_to_the_other() {
    let seen = |turn, round| {
        let gradient = Gradient {
            from: Colour([255, 0, 0]),
            to: Colour([0, 0, 255]),
            turn,
            round,
        };
        let one = element(
            "prechod",
            Source::Gradient(gradient),
            [0.0, 0.0, 860.0, 360.0],
        );
        let (still, troubles) = still(&[one]);
        assert!(troubles.is_empty(), "{troubles:?}");
        still
    };
    let across = seen(0.0, false);
    near(across.pixel(4, 180), [254, 0, 1, 255], 2);
    near(across.pixel(430, 20), [128, 0, 128, 255], 2);
    near(across.pixel(855, 180), [1, 0, 254, 255], 2);
    let down = seen(90.0, false);
    near(down.pixel(20, 90), [191, 0, 64, 255], 2);
    near(down.pixel(800, 270), [64, 0, 191, 255], 2);
    let round = seen(0.0, true);
    near(round.pixel(430, 180), [255, 0, 0, 255], 3);
    near(round.pixel(645, 180), [128, 0, 128, 255], 2);
    near(round.pixel(855, 180), [3, 0, 252, 255], 3);
}

/// One shape alone, 400 x 200 in the middle of the first 860 points.
fn shape(shape: Shape) -> Still {
    let one = element("tvar", Source::Shape(shape), [230.0, 80.0, 400.0, 200.0]);
    let (still, troubles) = still(&[colour("dole", GREEN, ALL), one]);
    assert!(troubles.is_empty(), "{troubles:?}");
    still
}

/// From which to which point a row has this colour.
fn from_to(still: &Still, row: u32, colour: [u8; 4]) -> [u32; 2] {
    let its: Vec<u32> = (0..860)
        .filter(|x| still.pixel(*x, row) == colour)
        .collect();
    assert_eq!(its.len() as u32, its[its.len() - 1] - its[0] + 1);
    [its[0], its[its.len() - 1]]
}

#[test]
fn a_shape_fills_its_place() {
    let red = |form, round| {
        shape(Shape {
            form,
            colour: Some(Colour([255, 0, 0])),
            round,
            ..Shape::default()
        })
    };
    let near = |found: [u32; 2], wanted: [u32; 2]| {
        let is_near = (0..2).all(|at| found[at].abs_diff(wanted[at]) <= 1);
        assert!(is_near, "{found:?}, wanted {wanted:?}");
    };
    let plain = red(Form::Box, 0.0);
    for row in [80, 180, 279] {
        assert_eq!(from_to(&plain, row, RED), [230, 629]);
    }
    assert_eq!([plain.pixel(430, 79), plain.pixel(430, 280)], [GREEN; 2]);
    // 50.5 above the middle of its corner it is 31.2 of 60 to the side.
    let round = red(Form::Box, 60.0);
    near(from_to(&round, 89, RED), [259, 600]);
    assert_eq!(from_to(&round, 180, RED), [230, 629]);
    // Half as high as it can be: 0.866 of its half.
    let ellipse = red(Form::Ellipse, 0.0);
    near(from_to(&ellipse, 130, RED), [257, 602]);
    near(from_to(&ellipse, 180, RED), [230, 629]);
    assert_eq!(ellipse.pixel(430, 180), RED);
    // Its sides go from the corners to half of its width.
    let hexagon = red(Form::Hexagon, 0.0);
    near(from_to(&hexagon, 180, RED), [230, 629]);
    near(from_to(&hexagon, 130, RED), [280, 579]);
    near(from_to(&hexagon, 81, RED), [329, 530]);
}

#[test]
fn an_outline_lies_along_the_inner_side_of_the_edge() {
    let outlined = |form, colour| {
        shape(Shape {
            form,
            colour,
            outline: Some(Outline {
                width: 20.0,
                colour: Colour([0, 0, 255]),
            }),
            ..Shape::default()
        })
    };
    let red = Some(Colour([255, 0, 0]));
    for form in [Form::Box, Form::Ellipse, Form::Hexagon] {
        let still = outlined(form, red);
        // Down through the middle it is as wide for all of them.
        let down = [85, 95, 104, 110, 250, 262, 275].map(|row| still.pixel(430, row));
        assert_eq!(down, [BLUE, BLUE, RED, RED, RED, BLUE, BLUE], "{form:?}");
        let clear = outlined(form, None);
        let down = [79, 85, 95, 104, 180, 262].map(|row| clear.pixel(430, row));
        assert_eq!(down, [GREEN, BLUE, BLUE, GREEN, GREEN, BLUE], "{form:?}");
    }
    let still = outlined(Form::Box, red);
    let across = [229, 230, 249, 250, 609, 610, 629, 630].map(|x| still.pixel(x, 180));
    let wanted = [GREEN, BLUE, BLUE, RED, RED, BLUE, BLUE, GREEN];
    assert_eq!(across, wanted);
}

#[test]
fn a_rough_edge_goes_in_along_strokes_and_is_never_the_same() {
    let rough = Shape {
        colour: Some(Colour([255, 0, 0])),
        rough: 40.0,
        ..Shape::default()
    };
    let one = element("tvar", Source::Shape(rough), [230.0, 80.0, 400.0, 200.0]);
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    live.go(scene(&[one]), 0.0);
    let mut at = |now| {
        let still = live.draw(now);
        // Which points of its left side are red, by how far in they are.
        let of_row = |row| (0..60).map(move |x| (x, row));
        let points = (140..220).flat_map(of_row);
        points
            .map(|(x, row)| (x, still.pixel(230 + x, row) == RED))
            .collect::<Vec<_>>()
    };
    let first = at(2.0);
    let of = |is_red| first.iter().filter(move |one| one.1 == is_red);
    let least = of(true).map(|one| one.0).min().unwrap();
    let most = of(false).map(|one| one.0).max().unwrap();
    assert!(least < 5 && (35..=40).contains(&most), "{least} to {most}");
    assert_eq!(at(2.0), first);
    assert_ne!(at(2.02), first);
}

/// Larger than any picture of the card it is drawn smaller, and its line is as wide as it was said.
#[test]
fn a_shape_larger_than_a_picture_can_be_keeps_its_line() {
    let outlined = Shape {
        colour: Some(Colour([255, 0, 0])),
        outline: Some(Outline {
            width: 20.0,
            colour: Colour([0, 0, 255]),
        }),
        ..Shape::default()
    };
    let wide = wall_core::LARGEST as f32 * 2.0;
    let one = element("tvar", Source::Shape(outlined), [230.0, 80.0, wide, 200.0]);
    let (still, troubles) = still(&[colour("dole", GREEN, ALL), one]);
    assert!(troubles.is_empty(), "{troubles:?}");
    let across = [225, 235, 245, 255, 265, 300].map(|x| still.pixel(x, 180));
    assert_eq!(across, [GREEN, BLUE, BLUE, RED, RED, RED]);
}

/// Each is another one in the next picture, and what is cut off takes its part of it.
#[test]
fn several_shapes_do_not_take_each_other_s_looks() {
    let one = |name: &str, form, colour, place, crop| Element {
        crop,
        ..element(
            name,
            Source::Shape(Shape {
                form,
                colour: Some(Colour(colour)),
                ..Shape::default()
            }),
            place,
        )
    };
    let (left, right) = ([0.0, 0.0, 200.0, 200.0], [430.0, 0.0, 200.0, 200.0]);
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let mut take = |elements: &[Element]| {
        let (still, troubles) = stills.take(&scene(elements), &look()).unwrap();
        assert!(troubles.is_empty(), "{troubles:?}");
        // The middle and a corner of each.
        [(100, 100), (4, 4), (530, 100), (434, 4)].map(|(x, y)| still.pixel(x, y))
    };
    let whole = [0.0; 4];
    let first = take(&[
        one("a", Form::Box, red, left, whole),
        one("b", Form::Ellipse, blue, right, whole),
    ]);
    assert_eq!(first, [RED, RED, BLUE, BLACK]);
    let second = take(&[
        one("a", Form::Ellipse, blue, left, whole),
        one("b", Form::Box, red, right, whole),
    ]);
    assert_eq!(second, [BLUE, BLACK, RED, RED]);
    // Of the second only the quarter at the bottom on the right is left, and it is as large as the first.
    let third = take(&[
        one("a", Form::Ellipse, blue, left, whole),
        one("b", Form::Ellipse, red, right, [0.5, 0.5, 0.0, 0.0]),
    ]);
    assert_eq!(third, [BLUE, BLACK, RED, RED]);
}

/// Two of the same shape, one after the other and both at once: each has its own colours.
#[test]
fn several_gradients_do_not_take_each_other_s_colours() {
    let plain = |colour| Gradient {
        from: Colour(colour),
        to: Colour(colour),
        turn: 0.0,
        round: false,
    };
    let one = |name: &str, colour, left| {
        let place = [left, 0.0, 430.0, 360.0];
        element(name, Source::Gradient(plain(colour)), place)
    };
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let mut take =
        |elements: &[Element]| quarters(&stills.take(&scene(elements), &look()).unwrap().0);
    let (red, green, blue) = ([255, 0, 0], [0, 255, 0], [0, 0, 255]);
    assert_eq!(
        take(&[one("a", red, 0.0), one("b", green, 430.0)]),
        [RED, GREEN]
    );
    assert_eq!(
        take(&[one("a", blue, 0.0), one("b", red, 430.0)]),
        [BLUE, RED]
    );
    assert_eq!(take(&[one("b", green, 430.0)]), [BLACK, GREEN]);
    assert_eq!(
        take(&[one("a", red, 0.0), one("b", blue, 430.0)]),
        [RED, BLUE]
    );
}

/// What is under both is seen through the change as it is through each of them.
#[test]
fn a_change_between_two_that_mix_has_no_dark_middle() {
    let (_one, card) = card();
    let media = media();
    let mut live = Live::new(&card, media.path());
    let scene_of = |colours: [u8; 4], blend| {
        let mut above = colour("hore", colours, ALL);
        above.blend = blend;
        scene(&[colour("dole", [60, 60, 60, 255], ALL), above])
    };
    live.go(scene_of([200, 0, 0, 255], Blend::Lighten), 0.0);
    near(live.draw(2.0).pixel(400, 200), [200, 60, 60, 255], 1);
    live.go(scene_of([0, 200, 0, 255], Blend::Lighten), 2.0);
    near(live.draw(2.5).pixel(400, 200), [100, 100, 60, 255], 2);
    near(live.draw(4.0).pixel(400, 200), [60, 200, 60, 255], 1);
    // One that does something else comes over the one that goes.
    live.go(scene_of([0, 0, 200, 255], Blend::Over), 4.0);
    near(live.draw(4.5).pixel(400, 200), [30, 65, 130, 255], 2);
    near(live.draw(6.0).pixel(400, 200), [0, 0, 200, 255], 1);
}

/// Scenes in layers, as the program draws them.
struct Layered {
    live: Live,
    mix: Mix,
}

const FIRST: [f32; 4] = [0.0, 0.0, 860.0, 360.0];
const SECOND: [f32; 4] = [860.0, 0.0, 860.0, 360.0];
const THIRD: [f32; 4] = [1720.0, 0.0, 860.0, 360.0];

impl Layered {
    /// The layers by their keys from back to front. No panel shows one that begins with a `-`, and one with
    /// a `=` mixes only with itself.
    fn new(card: &Card, layout: &Arc<Layout>, media: &Path, layers: &[&str]) -> Layered {
        let layers = layers.iter().map(|key| Layer {
            key: key.trim_start_matches(['-', '=']).into(),
            name: (*key).into(),
            aside: key.starts_with('-'),
            apart: key.starts_with('='),
            ..wall_core::Layer::default()
        });
        let mut mix = Mix::default();
        mix.stand(layout, 0.0);
        mix.arrange(&layers.collect::<Vec<_>>());
        Layered {
            live: Live::on(card, layout, media),
            mix,
        }
    }

    fn go(&mut self, layer: &str, elements: &[Element], at: f64) {
        let scene = scene(elements);
        let look = self.live.look.clone();
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let lacks = self.mix.lacks(layer, &scene, &look, at);
            let lacks = lacks.iter().map(|laid| (laid, &*look));
            if self.live.wall.get_ready(lacks, &self.live.said) {
                break;
            }
            assert!(Instant::now() < end, "it was never ready");
            self.draw(at);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.mix.go(layer, scene, &look, at);
    }

    fn draw(&mut self, at: f64) -> Still {
        let live = &mut self.live;
        let room = live.ring.room().unwrap().unwrap();
        let mut encoder = live.card.device.create_command_encoder(&Default::default());
        let shown = self.mix.at(at);
        let troubles = (live.wall).draw(&mut encoder, &live.ring.view, &shown, at);
        let drawn = live.ring.send(encoder, room).unwrap();
        live.wall.sent();
        assert_eq!(troubles, []);
        drawn.try_into().unwrap()
    }
}

/// The picture of a layer, or of a part of it.
fn of(name: &str, layer: &str, part: Option<[f32; 4]>, place: [f32; 4]) -> Element {
    let key = layer.into();
    element(name, Source::Layer(OfLayer { key, part }), place)
}

/// What is at a quarter and at three quarters of each screen.
fn screens(still: &Still) -> [[u8; 4]; 6] {
    [215, 645, 1075, 1505, 1935, 2365].map(|x| still.pixel(x, 180))
}

#[test]
fn an_element_shows_what_is_in_a_layer_behind_it() {
    let (_one, card) = card();
    let media = media();
    let seen = |source: &str, what: &[Element]| {
        let mut wall = Layered::new(&card, &hall(), media.path(), &[source, "hore"]);
        wall.go("zdroj", &[film("film", "still.png", FIRST)], 0.0);
        wall.go("hore", what, 0.0);
        screens(&wall.draw(9.0))
    };
    let same = || of("kópia", "zdroj", Some(FIRST), SECOND);
    let none = [BLACK, BLACK];
    let both =
        |a: [[u8; 4]; 2], b: [[u8; 4]; 2], c: [[u8; 4]; 2]| [a[0], a[1], b[0], b[1], c[0], c[1]];
    assert_eq!(
        seen("zdroj", &[same()]),
        both([WHITE, BLUE], [WHITE, BLUE], none)
    );
    // Without panels of its own only the other one shows it, also more than once.
    assert_eq!(seen("-zdroj", &[same()]), both(none, [WHITE, BLUE], none));
    let mut mirrored = of("zrkadlo", "zdroj", Some(FIRST), THIRD);
    mirrored.flip = Flip::Across;
    assert_eq!(
        seen("-zdroj", &[same(), mirrored]),
        both(none, [WHITE, BLUE], [BLUE, WHITE])
    );
    // It is drawn again in another place, all of the stage point by point.
    assert_eq!(
        seen("-zdroj", &[of("celé", "zdroj", None, ALL)]),
        both([WHITE, BLUE], none, none)
    );
    // Where nothing is in the layer, what is under it is seen.
    let under = colour("pod", GREEN, ALL);
    assert_eq!(
        seen("-zdroj", &[under, of("celé", "zdroj", None, ALL)]),
        both([WHITE, BLUE], [GREEN, GREEN], [GREEN, GREEN])
    );
}

#[test]
fn a_part_of_a_layer_fills_its_place_or_is_whole_in_it() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-zdroj", "hore"]);
    wall.go("zdroj", &[film("film", "still.png", FIRST)], 0.0);
    // All of the stage in one screen is a stripe in the middle, a third as high.
    let mut whole = of("celé", "zdroj", None, FIRST);
    whole.fit = Fit::Whole;
    // A part of the right half, where it is blue alone: the soft edge in the middle is not in it.
    let half = of("pol", "zdroj", Some([460.0, 0.0, 387.0, 162.0]), SECOND);
    wall.go("hore", &[whole, half], 0.0);
    let still = wall.draw(9.0);
    let stripe = [70, 210, 300].map(|x| still.pixel(x, 180));
    assert_eq!(stripe, [WHITE, BLUE, BLACK]);
    assert_eq!([still.pixel(70, 110), still.pixel(70, 250)], [BLACK, BLACK]);
    assert_eq!([still.pixel(70, 125), still.pixel(70, 235)], [WHITE, WHITE]);
    for x in [860, 1290, 1719] {
        assert_eq!(still.pixel(x, 0), BLUE, "{x}");
        assert_eq!(still.pixel(x, 359), BLUE, "{x}");
    }
}

#[test]
fn a_layer_that_is_shown_small_is_all_there() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-zdroj", "hore"]);
    let mut upper = film("film", "upper.png", [0.0, 0.0, 860.0, 360.0]);
    upper.fit = Fit::Whole;
    wall.go("zdroj", &[upper], 0.0);
    // The still is in the middle of a screen, and half as large as that.
    let small = of("malé", "zdroj", Some(FIRST), [1000.0, 100.0, 430.0, 180.0]);
    wall.go("hore", &[small], 0.0);
    let still = wall.draw(9.0);
    for y in [105, 180] {
        assert_eq!(still.pixel(1215, y), WHITE, "{y}");
    }
    for (x, y) in [(1215, 200), (1215, 275), (1160, 140), (1270, 140)] {
        assert_eq!(still.pixel(x, y), BLACK, "{x} {y}");
    }
}

#[test]
fn two_that_turn_into_each_other_mix_with_what_is_under_them_in_a_picture_of_their_layer_too() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-zdroj", "hore"]);
    let over = |file: &str| {
        let mut film = film("film", file, FIRST);
        film.blend = Blend::Add;
        [colour("pod", BLUE, FIRST), film]
    };
    wall.go("zdroj", &over("red.mov"), 0.0);
    wall.go("hore", &[of("kópia", "zdroj", Some(FIRST), THIRD)], 0.0);
    wall.go("zdroj", &over("green.mov"), 5.0);
    let seen = screens(&wall.draw(5.5));
    near(seen[4], [128, 128, 255, 255], 2);
    near(seen[5], [128, 128, 255, 255], 2);
}

/// What is in it is put together before it comes over the others.
#[test]
fn a_layer_can_mix_only_with_itself() {
    let (_one, card) = card();
    let media = media();
    let seen = |layer: &str, share| {
        let mut wall = Layered::new(&card, &hall(), media.path(), &["dole", layer]);
        wall.go("dole", &[colour("dole", GREEN, ALL)], 0.0);
        let more = |name, place| {
            let mut one = colour(name, RED, place);
            (one.blend, one.paint.share) = (Blend::Add, share);
            one
        };
        // On the second screen there is something of its own under it.
        let own = colour("vlastné", BLUE, SECOND);
        let ones = [own, more("a", FIRST), more("b", SECOND)];
        wall.go("hore", &ones, 0.0);
        let seen = screens(&wall.draw(9.0));
        [seen[0], seen[2], seen[4]]
    };
    assert_eq!(
        seen("hore", 1.0),
        [[255, 255, 0, 255], [255, 0, 255, 255], GREEN]
    );
    assert_eq!(seen("=hore", 1.0), [RED, [255, 0, 255, 255], GREEN]);
    let half = seen("=hore", 0.5);
    near(half[0], [128, 128, 0, 255], 2);
    near(half[1], [128, 0, 255, 255], 2);
    // Also when there is nothing else in it.
    let mut wall = Layered::new(&card, &hall(), media.path(), &["dole", "=hore"]);
    wall.go("dole", &[colour("dole", GREEN, ALL)], 0.0);
    let mut alone = colour("a", RED, FIRST);
    alone.blend = Blend::Add;
    wall.go("hore", &[alone], 0.0);
    assert_eq!(screens(&wall.draw(9.0))[0], RED);
}

#[test]
fn a_layer_can_show_one_that_shows_another_one() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-a", "-b", "c"]);
    wall.go("a", &[film("film", "still.png", FIRST)], 0.0);
    let mut turned = of("z a", "a", Some(FIRST), SECOND);
    turned.flip = Flip::Across;
    wall.go("b", &[turned], 0.0);
    wall.go("c", &[of("z b", "b", Some(SECOND), THIRD)], 0.0);
    let seen = screens(&wall.draw(9.0));
    assert_eq!(seen, [BLACK, BLACK, BLACK, BLACK, BLUE, WHITE]);
}

/// It is drawn before those who show it, and still lies where it lies.
#[test]
fn a_layer_shows_also_one_that_lies_in_front() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["a", "b", "-c"]);
    let ground = colour("podklad", GREEN, [0.0, 0.0, 1720.0, 360.0]);
    wall.go("a", &[ground, of("z b", "b", Some(FIRST), SECOND)], 0.0);
    let mut turned = of("z c", "c", Some(THIRD), FIRST);
    turned.flip = Flip::Across;
    wall.go("b", &[turned], 0.0);
    wall.go("c", &[film("film", "still.png", THIRD)], 0.0);
    let seen = screens(&wall.draw(9.0));
    assert_eq!(seen, [BLUE, WHITE, BLUE, WHITE, BLACK, BLACK]);
}

#[test]
fn a_layer_that_shows_itself_or_is_not_there_is_not_shown() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["dole", "hore"]);
    let ones = ["dole", "niet"].map(|key| of(key, key, Some(THIRD), FIRST));
    wall.go("dole", &ones, 0.0);
    // And two that show each other: what else is in them is seen.
    let back = of("späť", "dole", Some(FIRST), SECOND);
    wall.go("hore", &[colour("farba", GREEN, THIRD), back], 0.0);
    let seen = screens(&wall.draw(9.0));
    assert_eq!(seen, [BLACK, BLACK, BLACK, BLACK, GREEN, GREEN]);
    let there = of("tam", "hore", Some(THIRD), SECOND);
    wall.go("dole", &[there, colour("modrá", BLUE, FIRST)], 9.0);
    let seen = screens(&wall.draw(20.0));
    assert_eq!(seen, [BLUE, BLUE, BLUE, BLUE, GREEN, GREEN]);
}

#[test]
fn a_change_in_a_layer_is_seen_where_it_is_shown() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-zdroj", "hore"]);
    wall.go("zdroj", &[film("film", "red.mov", FIRST)], 0.0);
    wall.go("hore", &[of("kópia", "zdroj", Some(FIRST), THIRD)], 0.0);
    assert_eq!(screens(&wall.draw(5.0))[4], RED);
    wall.go("zdroj", &[film("film", "green.mov", FIRST)], 5.0);
    near(screens(&wall.draw(5.5))[4], [128, 128, 0, 255], 2);
    assert_eq!(screens(&wall.draw(7.0))[4], GREEN);
    // Its fader goes over it there too.
    wall.mix.fade("zdroj", None, 0.5, 0.0, 7.0);
    near(screens(&wall.draw(8.0))[4], [0, 128, 0, 255], 2);
    wall.mix.clear("zdroj", Some(0.0), 8.0);
    assert_eq!(screens(&wall.draw(9.0))[4], BLACK);
}

/// Two panels that hang apart and lie beside each other in a map, and a third one that shows a layer.
const APART: &str = r#"
size = [400, 100]

[[output]]
name = "von"
size = [300, 100]

[[panel]]
name = "ľavý"
place = [0, 0, 100, 100]
map = [1000, 0, 100, 100]
to = [{ output = "von", at = [0, 0, 100, 100] }]

[[panel]]
name = "stred"
place = [150, 0, 100, 100]
to = [{ output = "von", at = [100, 0, 100, 100] }]

[[panel]]
name = "pravý"
place = [300, 0, 100, 100]
map = [1100, 0, 100, 100]
to = [{ output = "von", at = [200, 0, 100, 100] }]
"#;

#[test]
fn what_is_only_on_some_panels_is_there_in_the_picture_of_its_layer() {
    let (_one, card) = card();
    let media = media();
    let layout: Arc<Layout> = Arc::new(toml::from_str(APART).unwrap());
    let mut wall = Layered::new(&card, &layout, media.path(), &["-zdroj", "hore"]);
    let whole = [0.0, 0.0, 400.0, 100.0];
    let mut right = colour("vpravo", GREEN, whole);
    right.on = vec!["pravý".into()];
    // White on the left panel and blue on the right one, which are beside each other in the map.
    let mut mapped = film("mapa", "still.png", [1000.0, 0.0, 200.0, 100.0]);
    mapped.mapped = true;
    let copy = || {
        let mut copy = of("kópia", "zdroj", None, [150.0, 0.0, 100.0, 100.0]);
        copy.fit = Fit::Whole;
        copy
    };
    // All of the stage is a quarter as large there, so the left panel is 25 points wide.
    let seen = |still: &Still| [112, 140, 187].map(|x| still.pixel(x, 50));
    wall.go("zdroj", &[mapped.clone()], 0.0);
    wall.go("hore", &[copy()], 0.0);
    assert_eq!(seen(&wall.draw(9.0)), [WHITE, BLACK, BLUE]);
    wall.go("zdroj", &[mapped, right], 9.0);
    assert_eq!(seen(&wall.draw(19.0)), [WHITE, BLACK, GREEN]);
}

#[test]
fn letters_beside_the_panels_are_there_for_those_who_show_their_layer() {
    let (_one, card) = card();
    let media = media();
    let mut wall = Layered::new(&card, &hall(), media.path(), &["-zdroj", "hore"]);
    let beside = [0.0, 1000.0, 860.0, 360.0];
    wall.go("zdroj", &[text("slovo", "MIER", beside)], 0.0);
    wall.go("hore", &[of("kópia", "zdroj", Some(beside), SECOND)], 0.0);
    let copied = wall.draw(9.0);
    wall.go("hore", &[text("slovo", "MIER", SECOND)], 9.0);
    let usual = wall.draw(19.0);
    let count = |still: &Still| lit(still, [860, 0, 860, 360]).len();
    let (copied, usual) = (count(&copied), count(&usual));
    assert!(usual > 5000, "{usual}");
    assert!(copied.abs_diff(usual) < usual / 50, "{copied} {usual}");
}

#[test]
fn a_still_has_what_is_in_the_layers_behind_it() {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let source = Scene {
        layer: "zdroj".into(),
        ..scene(&[film("film", "still.png", FIRST)])
    };
    let shows = Scene {
        layer: "hore".into(),
        ..scene(&[of("kópia", "zdroj", Some(FIRST), SECOND)])
    };
    let alone = Alone {
        scene: shows.clone(),
        behind: vec![source],
        ..Alone::default()
    };
    let (still, troubles) = stills.take_with(&alone, &look(), None).unwrap();
    assert_eq!(troubles, []);
    let seen = screens(&still);
    assert_eq!(seen, [BLACK, BLACK, WHITE, BLUE, BLACK, BLACK]);
    let (still, _) = stills.take(&shows, &look()).unwrap();
    assert_eq!(screens(&still), [BLACK; 6]);
}

/// A scene so many seconds after it came, as the page shows it to who looks how it moves.
fn moment(elements: &[Element], at: Option<f32>) -> Still {
    let (_one, card) = card();
    let media = media();
    let mut stills = Stills::new(&card, &hall(), media.path(), &fonts()).unwrap();
    let alone = Alone {
        scene: scene(elements),
        ..Alone::default()
    };
    let taken = stills.take_with(&alone, &look(), at);
    let (still, troubles) = taken.unwrap();
    assert!(troubles.is_empty(), "{troubles:?}");
    still
}

fn goes(mut element: Element, moves: &[(Of, f32, f32)]) -> Element {
    let moves = moves.iter().map(|(of, from, to)| Move {
        of: *of,
        from: *from,
        to: *to,
        time: 10.0,
        how: How::Once,
        smooth: false,
        path: Vec::new(),
    });
    element.moves = moves.collect();
    element
}

#[test]
fn all_kinds_of_elements_go_where_their_moves_bring_them() {
    let place = [100.0, 100.0, 200.0, 100.0];
    let blue = || Source::Colour(Colour([0, 0, 255]));
    let gradient = Source::Gradient(Gradient {
        from: Colour([0, 0, 255]),
        to: Colour([0, 0, 255]),
        turn: 0.0,
        round: false,
    });
    let masked = Element {
        mask: Some(Mask {
            file: "still.png".into(),
            fit: Fit::Cover,
            by: MaskBy::Light,
            inverted: false,
        }),
        ..element("maska", blue(), place)
    };
    let right = [(Of::Right, 0.0, 2000.0), (Of::Down, 50.0, 100.0)];
    for (one, colour) in [
        (film("film", "red.mov", place), RED),
        (element("farba", blue(), place), BLUE),
        (element("prechod", gradient, place), BLUE),
        // Its left half is seen.
        (masked, BLUE),
    ] {
        let one = [goes(one, &right)];
        // Without a moment it is where somebody has put it.
        let still = moment(&one, None);
        near(still.pixel(150, 110), colour, 8);
        near(still.pixel(1150, 180), BLACK, 0);
        let still = moment(&one, Some(5.0));
        near(still.pixel(150, 150), BLACK, 0);
        near(still.pixel(1150, 180), colour, 8);
        near(still.pixel(1150, 170), BLACK, 0);
        near(still.pixel(1150, 270), colour, 8);
        near(still.pixel(2150, 250), BLACK, 0);
        near(moment(&one, Some(99.0)).pixel(2150, 250), colour, 8);
    }
}

#[test]
fn letters_go_with_their_box_and_their_shadow_goes_around_them() {
    let all = |still: &Still, colour: fn([u8; 4]) -> bool| {
        let points = (0..360).flat_map(|y| (0..2580).map(move |x| (x, y)));
        let lit: Vec<_> = points
            .filter(|(x, y)| colour(still.pixel(*x, *y)))
            .collect();
        assert!(!lit.is_empty());
        let middle = |of: fn(&(u32, u32)) -> u32| {
            let (least, most) = (lit.iter().map(of).min(), lit.iter().map(of).max());
            f64::from(least.unwrap() + most.unwrap()) / 2.0
        };
        [middle(|one| one.0), middle(|one| one.1)]
    };
    let white = |colour: [u8; 4]| colour[1] > 128;
    let blue = |colour: [u8; 4]| colour[0] < 10 && colour[2] > 128;
    let mut words = text("slovo", "I", [400.0, 100.0, 200.0, 100.0]);
    words.style = Some("tieň".into());
    let near = |found: [f64; 2], meant: [f64; 2]| {
        let is_near = (0..2).all(|side| (found[side] - meant[side]).abs() <= 2.0);
        assert!(is_near, "{found:?} and not {meant:?}");
    };
    let still = moment(&[words.clone()], None);
    let [x, y] = all(&still, white);
    near(all(&still, blue), [x, y + 100.0]);
    let moves = [
        (Of::Right, 0.0, 200.0),
        (Of::Down, 0.0, -100.0),
        (Of::ShadowTurn, 0.0, -180.0),
        (Of::ShadowHue, 0.0, 120.0),
    ];
    let still = moment(&[goes(words.clone(), &moves)], Some(5.0));
    near(all(&still, white), [x + 100.0, y - 50.0]);
    // The shadow goes against the clock from below to the right of them, and blue is on its way to red.
    let violet = |colour: [u8; 4]| colour[1] < 10 && colour[0] > 100 && colour[2] > 128;
    near(all(&still, violet), [x + 200.0, y - 50.0]);
    // A box that turns has the letters with it: turned half round an I is the same.
    let still = moment(&[goes(words, &[(Of::Turn, 0.0, 360.0)])], Some(5.0));
    near(all(&still, white), [1000.0 - x, 300.0 - y]);
}

#[test]
fn how_much_is_seen_and_how_large_and_in_which_colours_it_is_goes_with_the_moves() {
    let place = [1000.0, 100.0, 200.0, 100.0];
    let red = || element("farba", Source::Colour(Colour([200, 0, 0])), place);
    let at = |moves: &[(Of, f32, f32)]| moment(&[goes(red(), moves)], Some(5.0));
    near(
        at(&[(Of::Share, 0.0, 1.0)]).pixel(1100, 150),
        [100, 0, 0, 255],
        2,
    );
    near(
        at(&[(Of::Hue, 0.0, 240.0)]).pixel(1100, 150),
        [0, 200, 0, 255],
        2,
    );
    near(
        at(&[(Of::Brightness, 0.0, 1.0)]).pixel(1100, 150),
        [100, 0, 0, 255],
        2,
    );
    near(
        at(&[(Of::Invert, 0.0, 2.0)]).pixel(1100, 150),
        [55, 255, 255, 255],
        2,
    );
    let larger = at(&[(Of::Size, 1.0, 3.0)]);
    near(larger.pixel(905, 55), [200, 0, 0, 255], 2);
    near(larger.pixel(895, 150), BLACK, 0);
    // What is painted over with a colour shows that one as it goes round.
    let mut tinted = element("farba", Source::Colour(Colour([255; 3])), place);
    tinted.paint.tint = Some(Colour([200, 0, 0]));
    let still = moment(&[goes(tinted, &[(Of::TintHue, 0.0, 240.0)])], Some(5.0));
    near(still.pixel(1100, 150), [0, 200, 0, 255], 2);
    let gradient = Source::Gradient(Gradient {
        from: Colour([0; 3]),
        to: Colour([200, 0, 0]),
        turn: 0.0,
        round: false,
    });
    let turns = goes(
        element("prechod", gradient, place),
        &[(Of::GradientTurn, 0.0, 360.0)],
    );
    let still = moment(&[turns], Some(5.0));
    near(still.pixel(1010, 150), [190, 0, 0, 255], 3);
    near(still.pixel(1190, 150), [10, 0, 0, 255], 3);
}
