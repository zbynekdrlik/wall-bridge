//! What the effects of Arena become here.

use crate::arena::*;
use wall_core::{
    Across, Bloom, Coarse, Colour, Down, Element, Fit, Flip, Grain, How, Mask, MaskBy, Move, Of,
    Outline, Paint, Place, Shadow, Source, Sweep, Vignette,
};

const RED: u32 = 0xff00_00ff;
const GREEN: u32 = 0xff00_ff00;

/// A picture of 200 x 100 points in the middle with these effects on it, and what is told of it.
fn with(effects: &[String]) -> (Element, Vec<String>) {
    let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
    clip.effects = effects.to_vec();
    let (element, deck) = element(clip);
    let end = ": „a“ v scéne „a“";
    let notes = deck.notes.iter();
    let notes = notes.map(|one| one.strip_suffix(end).unwrap().to_owned());
    (element, notes.collect())
}

/// How it is painted with one effect, of which nothing has to be told.
fn paint(kind: &str, settings: &[String]) -> Paint {
    painted(&[effect(kind, 1.0, settings)])
}

fn painted(effects: &[String]) -> Paint {
    let (element, notes) = with(effects);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(element.moves.is_empty(), "{:?}", element.moves);
    element.paint
}

fn is_near(found: f32, wanted: f32) {
    let far = (found - wanted).abs();
    assert!(
        far <= 0.002 * wanted.abs().max(1.0),
        "{found} and not {wanted}"
    );
}

fn told(effects: &[String]) -> Vec<String> {
    with(effects).1
}

fn way(of: Of, from: f32, to: f32, time: f32) -> Move {
    Move {
        of,
        from,
        to,
        time,
        how: How::Again,
        smooth: false,
        path: Vec::new(),
    }
}

#[test]
fn what_is_off_or_not_seen_does_nothing() {
    let off = effect("InvertRGB", 1.0, &[]);
    let off = off.replacen("<Params>", &format!("<Params>{}", set("Bypassed", 1)), 1);
    assert_eq!(painted(&[off]), Paint::default());
    assert_eq!(painted(&[effect("InvertRGB", 0.0, &[])]), Paint::default());
    let no = effect("Saturation", 0.5, &[set("Saturation", 0)]);
    assert_eq!(told(&[no]), ["má efekt len sčasti, prevzatý je celý"]);
    assert!(told(&[effect("Saturation", 0.96, &[])]).is_empty());
}

#[test]
fn colours_are_turned_into_their_opposite_and_round_their_circle() {
    let all = paint("InvertRGB", &[]);
    assert_eq!(all.invert, [1.0; 3]);
    let red = [set("R", 0), set("G", 0.25)];
    assert_eq!(paint("InvertRGB", &red).invert, [0.0, 0.25, 1.0]);
    // Twice is as it was, and half of it half.
    let twice = [effect("InvertRGB", 1.0, &[]), effect("InvertRGB", 1.0, &[])];
    assert_eq!(painted(&twice).invert, [0.0; 3]);
    let half = effect("InvertRGB", 0.25, &[]);
    assert_eq!(painted(&[half]).invert, [0.25; 3]);
    let share = moving("Opacity", [0.0, 1.0], 45.0);
    let blinks = pass("InvertRGB", &[]);
    let blinks =
        format!(r#"<RenderPass type="DryWetEffect"><Params>{share}</Params>{blinks}</RenderPass>"#);
    let (element, notes) = with(&[blinks]);
    assert!(notes.is_empty());
    assert_eq!(element.paint, Paint::default());
    assert_eq!(element.moves, [way(Of::Invert, 0.0, 1.0, 45.0)]);

    let hue = [set("Hue Rotate", 0.25), set("Sat. Scale", 0.75)];
    let turned = paint("HueRotate", &hue);
    assert_eq!((turned.hue, turned.vivid), (90.0, 1.5));
    assert_eq!(paint("HueRotate", &[]), Paint::default());
    let (element, _) = with(&[effect(
        "HueRotate",
        1.0,
        &[moving("Hue Rotate", [0.25, 1.25], 8.0)],
    )]);
    assert_eq!(element.paint.hue, 90.0);
    assert_eq!(element.moves, [way(Of::Hue, 0.0, 360.0, 8.0)]);
}

#[test]
fn light_and_colour_become_as_much_as_arena_makes_them() {
    for (at, much) in [
        (0.0, 0.0),
        (0.25, 0.5),
        (0.5, 1.0),
        (0.55, 1.1275),
        (0.6, 1.255),
        (0.85, 3.703),
        (1.0, 10.0),
    ] {
        is_near(
            paint("Saturation", &[set("Saturation", at)]).saturation,
            much,
        );
    }
    // The same number in both, and two after each other are not more than the most.
    for (at, much) in [(-0.4, -0.4), (0.0, 0.0), (0.7, 0.7)] {
        is_near(paint("Vibrance", &[set("Vibrance", at)]).vibrance, much);
    }
    let most = effect("Vibrance", 1.0, &[set("Vibrance", 0.7)]);
    is_near(painted(&[most.clone(), most]).vibrance, 1.0);
    // A point `c` becomes `steep * (c + more - 0.5) + 0.5`, and we say `((c - 0.5) * contrast + 0.5) * bright`.
    for (contrast, more) in [(0.0, 0.0), (0.2, 0.0), (-0.5, 0.0), (0.0, 0.3), (0.1, -0.1)] {
        let paint = paint(
            "BrightnessContrast",
            &[set("Contrast", contrast), set("Brightness", more)],
        );
        let steep = match contrast < 0.0 {
            true => 1.0 + contrast,
            false => 1.0 + 5.0 * contrast,
        };
        for point in [0.0, 0.4, 1.0] {
            let ours = ((point - 0.5) * paint.contrast + 0.5) * paint.brightness;
            is_near(ours, steep * (point + more));
        }
    }
    // One after the other.
    let both = painted(&[
        effect("BrightnessContrast", 1.0, &[set("Brightness", 0.1)]),
        effect("BrightnessContrast", 1.0, &[set("Contrast", 0.2)]),
    ]);
    for point in [0.0, 0.5] {
        let ours = ((point - 0.5) * both.contrast + 0.5) * both.brightness;
        is_near(ours, 2.0 * (point + 0.1));
    }
    let twice = painted(&[
        effect("BrightnessContrast", 1.0, &[set("Contrast", -0.5)]),
        effect("BrightnessContrast", 1.0, &[set("Contrast", -0.5)]),
    ]);
    is_near(
        ((1.0 - 0.5) * twice.contrast + 0.5) * twice.brightness,
        0.25,
    );
    // So dark that nothing is left.
    let none = paint("BrightnessContrast", &[set("Contrast", -1)]);
    assert_eq!((none.brightness, none.contrast), (0.0, 1.0));
}

#[test]
fn a_picture_is_painted_with_one_colour_or_with_several() {
    let plain = paint("Colorize", &[set("Color", GREEN)]);
    let green = Paint {
        tint: Some(Colour([0, 255, 0])),
        ..Paint::default()
    };
    assert_eq!(plain, green);
    let strong = paint("Colorize", &[set("Contrast", 0.4)]);
    assert_eq!(strong.tint, Some(Colour([255, 0, 0])));
    is_near(strong.brightness, 2.0);
    let inverted = [set("Color", RED), set("Invert", 1)];
    let inverted = paint("Colorize", &inverted);
    assert_eq!(inverted.tint, None);
    assert_eq!(inverted.palette, [Colour([255, 0, 0]), Colour([0; 3])]);
    let choices = |count: usize| {
        let one = |at: usize| {
            let is_on = if at == 1 { r#" enabled="0""# } else { "" };
            format!(
                r#"<Choice value="{}"{is_on}/>"#,
                0xff00_0000_u32 + at as u32
            )
        };
        let all: String = (0..count).map(one).collect();
        format!(r#"<ParamColor name="Color"><Palette>{all}</Palette></ParamColor>"#)
    };
    let palette = |count, more: &[String]| {
        let settings = [vec![set("Mode", 1), choices(count)], more.to_vec()].concat();
        with(&[effect("Colorize", 1.0, &settings)])
    };
    let red = |red| Colour([red, 0, 0]);
    let (element, notes) = palette(4, &[]);
    assert!(notes.is_empty());
    assert_eq!(element.paint.palette, [red(0), red(2), red(3)]);
    let (element, _) = palette(4, &[set("Invert", 1)]);
    assert_eq!(element.paint.palette, [red(3), red(2), red(0)]);
    let (element, notes) = palette(4, &[set("Contrast", 0.5)]);
    assert_eq!(element.paint.palette.len(), 3);
    assert_eq!(notes, ["je ofarbený paletou s iným kontrastom"]);
    assert_eq!(palette(10, &[]).0.paint.palette.len(), 9);
    for count in [2, 11] {
        let (element, notes) = palette(count, &[]);
        assert_eq!(element.paint, Paint::default());
        assert_eq!(notes, ["je ofarbený paletou, ktorá sa nedá prevziať"]);
    }
    let hue = moving("Hue", [0.0, 0.5], 4.0);
    let round =
        format!(r#"<ParamColor name="Color" value="{RED}"><Params>{hue}</Params></ParamColor>"#);
    let (element, _) = with(&[effect("Colorize", 1.0, &[round])]);
    assert_eq!(element.moves, [way(Of::TintHue, 0.0, 180.0, 4.0)]);
}

#[test]
fn a_blur_goes_as_far_as_the_frame_is_large() {
    // The frame is the picture of 200 x 100 points until a Transform has opened it.
    let usual = paint("Blur", &[]).blur;
    is_near(usual, 2.5 * 0.0485 * 0.05 * (200.0_f32 * 100.0).sqrt());
    let open = pass("TransformEffect", &[]);
    let opened = painted(&[open.clone(), effect("Blur", 1.0, &[])]).blur;
    is_near(opened, 2.5 * 0.0485 * 0.05 * (1000.0_f32 * 400.0).sqrt());
    let wide = [
        set("Blur X Distance", 0.2),
        set("Blur Y Distance", 0.05),
        set("Gaussian", 0.4),
    ];
    is_near(paint("Blur", &wide).blur, usual * 2.0 * 2.0_f32.powf(0.8));
    // Two of them are not twice as much.
    let twice = painted(&[effect("Blur", 1.0, &[]), effect("Blur", 1.0, &[])]);
    is_near(twice.blur, usual * 2.0_f32.sqrt());
    // And it becomes larger together with its picture.
    let large = pass("TransformEffect", &[set("Scale", 300)]);
    let large = painted(&[effect("Blur", 1.0, &[]), large]);
    is_near(large.blur, 3.0 * usual);
}

/// One that is as large as its frame ends there. Another one goes on into what is beside it.
#[test]
fn what_is_blurred_goes_beyond_its_picture_only_in_a_larger_frame() {
    let open = pass("TransformEffect", &[set("Scale", 50)]);
    for kind in ["Blur", "PixelBlur", "Bloom"] {
        let blurred = effect(kind, 1.0, &[]);
        assert!(!painted(std::slice::from_ref(&blurred)).spills, "{kind}");
        assert!(!painted(&[blurred.clone(), open.clone()]).spills, "{kind}");
        assert!(painted(&[open.clone(), blurred]).spills, "{kind}");
    }
    assert!(!painted(&[open, effect("Saturation", 1.0, &[])]).spills);
}

/// Arena has only the picture in the frame then: what is beyond it does not come back in through the blur.
#[test]
fn what_is_larger_than_its_frame_is_cut_before_it_is_blurred() {
    let large = pass("TransformEffect", &[set("Scale", 800)]);
    for kind in ["Blur", "PixelBlur", "Bloom"] {
        let (element, notes) = with(&[large.clone(), effect(kind, 1.0, &[])]);
        assert_eq!(element.place, Some(Place::from([0.0, 0.0, 1000.0, 400.0])));
        assert_eq!(element.crop, [0.1875, 0.25, 0.1875, 0.25], "{kind}");
        assert!(!element.paint.spills && notes.is_empty(), "{kind}");
    }
}

#[test]
fn grids_grain_and_what_becomes_clear_are_taken_over() {
    let coarse = |across, down, step, width| {
        Some(Coarse {
            across,
            down,
            step,
            width,
        })
    };
    assert_eq!(paint("PixelBlur", &[]).coarse, coarse(20.0, 20.0, 2.0, 0.2));
    let other = [
        set("Distance X", 40),
        set("Distance Y", 10),
        set("Interval", 0.5),
        set("Gaussian", 1.5),
    ];
    assert_eq!(
        paint("PixelBlur", &other).coarse,
        coarse(40.0, 10.0, 1.0, 1.0)
    );
    let large = pass("TransformEffect", &[set("Scale", 50)]);
    let small = painted(&[effect("PixelBlur", 1.0, &other), large.clone()]);
    assert_eq!(small.coarse, coarse(20.0, 5.0, 0.5, 1.0));

    let grain = |across, down, grey, light| {
        Some(Grain {
            across,
            down,
            grey,
            light,
        })
    };
    assert_eq!(
        paint("NoisyEffect", &[]).grain,
        grain(12.5, 6.25, 0.125, 0.0)
    );
    let other = [
        set("Noise", 0.5),
        set("Noise X", 0.5),
        set("Noise Y", 0),
        set("Noise C", 0.25),
    ];
    let noisy = effect("NoisyEffect", 0.5, &other);
    assert_eq!(
        painted(std::slice::from_ref(&noisy)).grain,
        grain(12.5, 0.0, 0.25, 0.125)
    );
    let small = painted(&[noisy, large]);
    assert_eq!(small.grain, grain(6.25, 0.0, 0.25, 0.125));

    let clear = |share: f32, settings: &[String]| {
        let clear = painted(&[effect("AutoMask", share, settings)])
            .clear
            .unwrap();
        // Ten thousand parts of what is white are enough.
        [clear.from, clear.to].map(|side| (side * 1e4).round() / 1e4)
    };
    assert_eq!(clear(1.0, &[]), [0.0, 1.0]);
    assert_eq!(clear(1.0, &[set("Contrast", 0.25)]), [0.0, 2.0]);
    assert_eq!(clear(1.0, &[set("Contrast", 0.6)]), [0.0, 0.5]);
    assert_eq!(clear(1.0, &[set("Invert", 1)]), [1.0, 0.0]);
    let sharp = [set("Invert", 1), set("Contrast", 0.8)];
    assert_eq!(clear(1.0, &sharp), [1.0, 0.75]);
    // With half of it half of what is black is left.
    assert_eq!(clear(0.5, &[]), [-1.0, 1.0]);
    assert_eq!(clear(0.25, &[set("Invert", 1)]), [4.0, 0.0]);
}

#[test]
fn what_shines_goes_as_far_and_is_as_strong_as_it_was_measured() {
    let bloom = |settings: &[String]| paint("Bloom", settings).bloom;
    let usual = bloom(&[]).unwrap();
    is_near(usual.from, 0.8);
    is_near(usual.blur, 50.0 * 0.25 * 1.65);
    is_near(usual.share, 0.85 * 10.0_f32.powf(1.36) / 0.2);
    let other = bloom(&[
        set("Threshold", 0.5),
        set("Knee", 0),
        set("Amount", 0.2),
        set("Iterations", 1),
        set("Size", 0.5),
        set("Gaussian", 0.3),
    ]);
    let other = other.unwrap();
    is_near(other.from, 0.5);
    is_near(other.blur, 25.0 * 0.625);
    is_near(other.share, 1.7);
    assert_eq!(bloom(&[set("Amount", 0)]), None);
    // All of it shines when nothing is asked of it.
    let all = bloom(&[set("Threshold", 0), set("Knee", 0.5)]).unwrap();
    assert_eq!(all.from, 0.0);
    let half = painted(&[effect("Bloom", 0.5, &[])]).bloom.unwrap();
    is_near(half.share, usual.share / 2.0);
    let grows = effect(
        "Bloom",
        1.0,
        &[
            moving("Amount", [0.5, 1.0], 3.0),
            moving("Knee", [0.1, 0.2], 3.0),
        ],
    );
    let (element, notes) = with(&[grows]);
    assert!(notes.is_empty());
    let Some(Bloom { share, from, .. }) = element.paint.bloom else {
        panic!("{element:?}");
    };
    is_near(share, usual.share);
    // What begins to shine is what is as bright as it was where the knee begins.
    is_near(from, 0.8);
    let [grows, edge] = &element.moves[..] else {
        panic!("{element:?}");
    };
    assert_eq!((grows.of, grows.to, grows.time), (Of::Bloom, 1.0, 3.0));
    is_near(grows.from, 0.5_f32.powf(1.36));
    assert_eq!((edge.of, edge.from, edge.time), (Of::BloomFrom, 0.0, 3.0));
    is_near(edge.to, -0.1);
    let higher = [moving("Threshold", [0.4, 0.6], 2.0)];
    let (element, _) = with(&[effect("Bloom", 1.0, &higher)]);
    let [edge] = &element.moves[..] else {
        panic!("{element:?}");
    };
    is_near(element.paint.bloom.unwrap().from, 0.3);
    is_near(edge.to, 0.2);
}

#[test]
fn the_edge_of_a_dark_picture_is_where_it_was_measured() {
    let of = |settings: &[String]| paint("Vignette", settings).vignette.unwrap();
    let usual = of(&[]);
    // What is under it is seen there.
    assert!(usual.clears);
    assert_eq!((usual.share, usual.at), (1.0, Vignette::SIDES));
    is_near(usual.from, 1.0 - 1.0 / (44.0 * 0.04));
    is_near(usual.to, 1.0);
    is_near(usual.corners, 0.6);
    let other = of(&[set("Roundness", 1), set("Size", 0.25), set("Softness", 0.5)]);
    is_near(other.from, 0.75 - 1.0 / 22.0);
    is_near(other.to, 0.75);
    is_near(other.corners, 2.0);
    // These take all of it away, or nearly all.
    for (name, value) in [("Roundness", 0.0), ("Softness", 1.0)] {
        let (element, notes) = with(&[effect("Vignette", 0.5, &[set(name, value)])]);
        assert!(notes.is_empty());
        let dark = element.paint.vignette.unwrap();
        assert!(dark.corners > 0.0 && dark.from < dark.to, "{dark:?}");
        assert_eq!(dark.share, 0.5);
    }
}

#[test]
fn the_edge_of_a_dark_picture_stays_where_its_frame_was() {
    let dark = || effect("Vignette", 1.0, &[]);
    let right_half = || effect("Crop", 1.0, &[set("Left", 100)]);
    let moved = |settings: &[String]| pass("TransformEffect", settings);
    let sides = |effects: &[String]| with(effects).0.paint.vignette.unwrap().at;
    // What is cut after that is a part of it, and a mirror changes its sides.
    let (cut, mirror) = (right_half(), effect("Flip", 1.0, &[]));
    assert_eq!(sides(&[dark(), cut.clone()]), [-1.0, 0.0, 1.0, 1.0]);
    let mirrored = [0.0, 0.0, 2.0, 1.0];
    assert_eq!(sides(&[dark(), cut.clone(), mirror.clone()]), mirrored);
    assert_eq!(sides(&[mirror, dark(), cut]), [-1.0, 0.0, 1.0, 1.0]);
    // What is cut before is not of the frame either: that is as large as the clip.
    assert_eq!(sides(&[right_half(), dark()]), [-1.0, 0.0, 1.0, 1.0]);
    // Then the frame is the whole composition.
    let right = moved(&[set("Position X", 100)]);
    assert_eq!(sides(&[right, dark()]), [-2.5, -1.5, 2.5, 2.5]);
    let quarter = moved(&[set("Rotation Z", 90), set("Position Y", 50)]);
    assert_eq!(sides(&[quarter, dark()]), [-0.75, -4.5, 1.25, 5.5]);
    // Not along the picture, or not always: then it is that of the picture.
    let turned = moved(&[set("Rotation Z", 30)]);
    assert_eq!(sides(&[turned, dark()]), Vignette::SIDES);
    let goes = moved(&[moving("Position X", [0.0, 100.0], 3.0)]);
    assert_eq!(sides(&[goes, dark()]), Vignette::SIDES);
}

#[test]
fn a_light_goes_round_the_middle_of_its_frame() {
    let radar = |settings: &[String]| effect("Radar", 1.0, settings);
    let (element, notes) = with(&[radar(&[])]);
    assert!(notes.is_empty() && element.moves.is_empty());
    let usual = Sweep {
        at: 0.0,
        trail: 0.75,
        least: 0.1,
        around: Sweep::MIDDLE,
    };
    assert_eq!(element.paint.sweep, Some(usual));
    // All around, when nothing is said of from where to where.
    let goes = moving("Angle", [0.0, 0.0], 5.0);
    let (begin, _) = goes.split_once("<ValueRange").unwrap();
    let goes = format!("{begin}</ParamRange>");
    let goes = radar(&[goes, set("Trail Length", 0.9), set("Fade", 0.5)]);
    let (element, notes) = with(&[goes]);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(element.moves, [way(Of::SweepTurn, 0.0, 360.0, 5.0)]);
    let other = Sweep {
        trail: 0.9,
        least: 0.5,
        ..usual
    };
    assert_eq!(element.paint.sweep, Some(other));
    let sweep = |effects: &[String]| painted(effects).sweep.unwrap();
    assert_eq!(sweep(&[radar(&[set("Angle", 0.25)])]).at, 90.0);
    // It goes from where it stands.
    let (element, _) = with(&[radar(&[moving("Angle", [0.25, 0.75], 5.0)])]);
    assert_eq!(element.paint.sweep.unwrap().at, 90.0);
    assert_eq!(element.moves, [way(Of::SweepTurn, 0.0, 180.0, 5.0)]);
    // What is cut after that is a part of it, and what is cut before is not of its frame either.
    let right_half = || effect("Crop", 1.0, &[set("Left", 100)]);
    let after = sweep(&[radar(&[]), right_half()]);
    assert_eq!((after.at, after.around), (0.0, [0.0, 0.5]));
    assert_eq!(sweep(&[right_half(), radar(&[])]).around, [0.0, 0.5]);
    // A picture that is turned in the frame has the edge where the frame has it.
    let turned = pass(
        "TransformEffect",
        &[set("Rotation Z", 30), set("Position X", 100)],
    );
    let inside = sweep(&[turned.clone(), radar(&[])]);
    is_near(inside.at, -30.0);
    is_near(
        inside.around[0],
        0.5 - 100.0 * 30_f32.to_radians().cos() / 200.0,
    );
    is_near(
        inside.around[1],
        0.5 + 100.0 * 30_f32.to_radians().sin() / 100.0,
    );
    assert_eq!(sweep(&[radar(&[]), turned]), usual);
}

#[test]
fn a_shadow_falls_where_it_did() {
    let of = |settings: &[String]| {
        let all = [&[set("Color", 0xff00_0000_u32)], settings].concat();
        effect("DropShadow", 1.0, &all)
    };
    let found = |effects: &[String]| painted(effects).shadow.unwrap();
    let near = |one: Shadow, [right, down, blur]: [f32; 3]| {
        is_near(one.right, right);
        is_near(one.down, down);
        is_near(one.blur, blur);
        assert_eq!((one.colour, one.share), (Colour([0; 3]), 1.0));
    };
    // To the right and up by half of a right angle, when nothing is said.
    let far = 10.0 / 2.0_f32.sqrt();
    let blur = 2.5 * 0.001_25 * (200.0 * 100.0 * 8.0_f32).sqrt();
    near(found(&[of(&[])]), [far, -far, blur]);
    let down = [
        set("Angle", -90),
        set("Distance", 20),
        set("Spread", 0.01),
        set("Strength", 2),
    ];
    near(found(&[of(&down)]), [0.0, 20.0, 5.0]);
    // It goes with its picture, also into a mirror.
    let shifted = |settings: &[String]| pass("TransformEffect", settings);
    let side = [set("Angle", 0), set("Spread", 0)];
    let large = shifted(&[set("Scale", 200)]);
    near(found(&[of(&side), large]), [20.0, 0.0, 0.0]);
    let turned = shifted(&[set("Rotation Z", 90)]);
    near(found(&[of(&side), turned]), [0.0, 10.0, 0.0]);
    let across = effect("Flip", 1.0, &[]);
    near(found(&[of(&side), across.clone()]), [-10.0, 0.0, 0.0]);
    let below = [set("Angle", -90), set("Spread", 0)];
    near(found(&[of(&below), across]), [0.0, 10.0, 0.0]);
    let over = effect("Flip", 1.0, &[set("Horizontal", 0), set("Vertical", 1)]);
    near(found(&[of(&below), over.clone()]), [0.0, -10.0, 0.0]);
    // One that is turned already is turned back by a mirror.
    let turned = shifted(&[set("Rotation Z", 30)]);
    let [right, low] = [30.0_f32.to_radians().cos() * 10.0, 5.0];
    near(found(&[of(&side), turned.clone()]), [right, low, 0.0]);
    near(
        found(&[of(&side), turned.clone(), over]),
        [right, -low, 0.0],
    );
    // And what is done after it has come counts only from there.
    let small = shifted(&[set("Scale", 50)]);
    let smaller = of(&[set("Angle", 0), set("Spread", 0)]);
    near(
        found(&[small.clone(), smaller, small.clone()]),
        [5.0, 0.0, 0.0],
    );
    let aslant = of(&[set("Angle", -45), set("Spread", 0)]);
    let quarter = shifted(&[set("Rotation Z", 90)]);
    near(found(&[turned, aslant, quarter]), [-far, far, 0.0]);

    // One that lies behind its picture and has sharp edges is not seen.
    let hidden = [set("Distance", 0.4), set("Spread", 0)];
    assert_eq!(painted(&[of(&hidden)]).shadow, None);
    // Half a point is seen.
    let least = [set("Distance", 0.5), set("Spread", 0)];
    assert!(painted(&[of(&least)]).shadow.is_some());
    let soft = [set("Distance", 0.4), set("Spread", 0.01)];
    assert!(painted(&[of(&soft)]).shadow.is_some());
    let clear = effect("DropShadow", 1.0, &[set("Color", 0)]);
    assert_eq!(painted(&[clear]).shadow, None);
    let half = effect("DropShadow", 0.5, &[set("Color", RED)]);
    let half = painted(&[half]).shadow.unwrap();
    assert_eq!((half.share, half.colour), (0.5, Colour([255, 0, 0])));
    // The second one is that of its picture with the first one, and goes with it too.
    let other = effect("DropShadow", 1.0, &[set("Color", RED), side[0].clone()]);
    let both = painted(&[of(&below), other.clone(), shifted(&[set("Scale", 200)])]);
    near(both.shadow.unwrap(), [0.0, 20.0, 0.0]);
    let second = both.second_shadow.unwrap();
    assert_eq!(second.colour, Colour([255, 0, 0]));
    assert_eq!([second.right, second.down], [20.0, 0.0]);
    is_near(second.blur, 2.0 * blur);
    assert_eq!(
        told(&[of(&[]), other, of(&[])]),
        ["má tri tiene, prevzaté sú prvé dva"]
    );
    let goes_round = of(&[moving("Angle", [0.0, 180.0], 3.0)]);
    let (element, notes) = with(&[of(&[]), goes_round]);
    assert!(element.moves.is_empty() && element.paint.second_shadow.is_some());
    assert_eq!(notes, ["má druhý tieň, ktorý chodí okolo, prevzatý stojí"]);
    // Its colour goes round.
    let hue = params(&[moving("Hue", [0.5, 0.75], 4.0)]);
    let green = format!(r#"<ParamColor name="Color" value="{GREEN}">{hue}</ParamColor>"#);
    let glows = effect("DropShadow", 1.0, &[green]);
    let (element, notes) = with(&[of(&[]), glows]);
    assert!(notes.is_empty(), "{notes:?}");
    let [hue] = &element.moves[..] else {
        panic!("{element:?}");
    };
    assert_eq!(
        (hue.of, hue.to, hue.time),
        (Of::SecondShadowHue, 150.0, 4.0)
    );
    is_near(hue.from, 60.0);
    let spreads = of(&[moving("Spread", [0.0, 0.01], 3.0), set("Distance", 0.1)]);
    assert_eq!(
        told(&[spreads]),
        ["má tieň, ktorý sa rozširuje, prevzatý stojí"]
    );
    let goes_round = of(&[moving("Angle", [0.0, 180.0], 3.0)]);
    let (element, _) = with(&[goes_round]);
    assert_eq!(element.moves, [way(Of::ShadowTurn, 0.0, -180.0, 3.0)]);
    // All around, when nothing is said of from where to where.
    let around = moving("Angle", [0.0, 0.0], 3.0);
    let (begin, _) = around.split_once("<ValueRange").unwrap();
    let around = of(&[format!("{begin}</ParamRange>")]);
    let (element, _) = with(&[around]);
    assert_eq!(element.moves, [way(Of::ShadowTurn, 0.0, -360.0, 3.0)]);
}

#[test]
fn a_picture_lies_where_a_transform_takes_it() {
    let of = |settings: &[String]| {
        let (element, notes) = with(&[pass("TransformEffect", settings)]);
        (element, notes)
    };
    let (moved, _) = of(&[
        set("Position X", 30),
        set("Position Y", -20),
        set("Scale", 200),
        set("Scale W", 50),
        set("Rotation Z", 90),
    ]);
    let place = Place {
        turn: 90.0,
        ..Place::from([430.0, 80.0, 200.0, 200.0])
    };
    assert_eq!((moved.place, moved.fit), (Some(place), Fit::Stretch));
    let (away, _) = of(&[set("Anchor X", 10), set("Anchor Y", 5)]);
    assert_eq!(away.place, Some(Place::from([410.0, 155.0, 200.0, 100.0])));
    // Half a turn out of the wall is a mirror.
    let (mirror, notes) = of(&[set("Rotation Y", 180)]);
    assert_eq!((mirror.flip, notes.len()), (Flip::Across, 0));
    let (mirror, _) = of(&[set("Rotation X", -180)]);
    assert_eq!(mirror.flip, Flip::Down);
    let (same, notes) = of(&[set("Rotation X", 360)]);
    assert_eq!((same.flip, notes.len()), (Flip::None, 0));
    let (_, notes) = of(&[set("Rotation X", 20)]);
    assert_eq!(notes, ["je otočený do priestoru, prevzatý je rovno"]);
    let (_, notes) = of(&[moving("Rotation Y", [0.0, 360.0], 3.0)]);
    assert_eq!(notes, ["je otočený do priestoru, prevzatý je rovno"]);
    let (goes, _) = of(&[
        moving("Position X", [0.0, 100.0], 3.0),
        moving("Scale", [100.0, 50.0], 4.0),
    ]);
    assert_eq!(
        goes.moves,
        [
            way(Of::Right, 0.0, 100.0, 3.0),
            way(Of::Size, 1.0, 0.5, 4.0)
        ]
    );
}

/// Recorded in Arena (#77): which of two sides is called the first one does not matter.
#[test]
fn a_crop_with_its_sides_changed_is_the_same() {
    let crop = |[left, top, right, bottom]: [u32; 4]| {
        let sides = [
            ("Left", left),
            ("Top", top),
            ("Right", right),
            ("Bottom", bottom),
        ];
        let (element, notes) = with(&[effect("Crop", 1.0, &sides.map(|(name, at)| set(name, at)))]);
        assert!(notes.is_empty());
        (element.place, element.crop)
    };
    let usual = crop([50, 20, 150, 80]);
    assert_eq!(usual.1, [0.25, 0.2, 0.25, 0.2]);
    for sides in [[150, 20, 50, 80], [50, 80, 150, 20], [150, 80, 50, 20]] {
        assert_eq!(crop(sides), usual, "{sides:?}");
    }
}

#[test]
fn a_hole_and_a_crop_that_moves_are_told() {
    let hole = effect("Crop", 1.0, &[set("Invert", 1), set("Left", 50)]);
    let (element, notes) = with(&[hole]);
    assert_eq!(
        element.place,
        Some(Place::from([400.0, 150.0, 200.0, 100.0]))
    );
    assert_eq!(notes, ["má v obraze dieru, je bez nej"]);
    let moves = effect("Crop", 1.0, &[moving("Right", [200.0, 100.0], 3.0)]);
    assert_eq!(told(&[moves]), ["má výrez, ktorý sa hýbe, prevzatý stojí"]);
}

#[test]
fn a_mask_is_taken_over_when_it_lies_over_all_of_its_picture() {
    let of = |settings: &[String]| {
        let all = [&[set("Image", r"D:\m\maska.png")], settings].concat();
        effect("Mask", 1.0, &all)
    };
    let mask = |fit, by| {
        Some(Mask {
            file: "maska.png".into(),
            fit,
            by,
            inverted: false,
        })
    };
    let (element, notes) = with(&[of(&[])]);
    assert_eq!(element.mask, mask(Fit::Stretch, MaskBy::Light));
    assert!(notes.is_empty());
    let whole = [set("Resize", 2), set("Channel", 5)];
    assert_eq!(with(&[of(&whole)]).0.mask, mask(Fit::Whole, MaskBy::Cover));
    for channel in [2, 3, 4] {
        let (element, notes) = with(&[of(&[set("Channel", channel)])]);
        assert_eq!(element.mask, mask(Fit::Stretch, MaskBy::Light));
        assert_eq!(
            notes,
            ["má masku podľa jednej farby, prevzatá je podľa svetla"]
        );
    }
    let (element, notes) = with(&[of(&[]), of(&whole)]);
    assert_eq!(element.mask, mask(Fit::Stretch, MaskBy::Light));
    assert_eq!(notes, ["má dve masky, prevzatá je prvá"]);
    // What of it goes beyond its frame was not seen anyway.
    let large = effect("TransformEffect", 1.0, &[set("Scale", 200)]);
    let (element, notes) = with(&[large, of(&[])]);
    assert_eq!(element.mask, mask(Fit::Stretch, MaskBy::Light));
    assert_eq!(
        element.place,
        Some(Place::from([400.0, 150.0, 200.0, 100.0]))
    );
    assert!(notes.is_empty(), "{notes:?}");
    let small = pass("TransformEffect", &[set("Position X", 20)]);
    let (element, notes) = with(&[small, of(&[])]);
    assert_eq!(element.mask, None);
    assert_eq!(notes, ["má masku cez celú plochu, je bez nej"]);
    assert_eq!(
        with(&[effect("Mask", 1.0, &[set("Image", "")])]).0.mask,
        None
    );
}

#[test]
fn each_effect_that_is_not_taken_over_has_its_name() {
    for (kind, name) in [
        ("WaveWarp", "má efekt Wave Warp, je bez neho"),
        ("MetaShape", "má efekt Shaper, je bez neho"),
        ("WireEffect", "má efekt Wire, je bez neho"),
        ("ShiftGlitch", "má efekt Shift, je bez neho"),
        ("Snow", "má zriedkavý efekt, je bez neho"),
    ] {
        let (element, notes) = with(&[effect(kind, 0.5, &[])]);
        assert_eq!(element.paint, Paint::default());
        assert_eq!(notes, [name]);
    }
}

#[test]
fn a_grey_over_a_picture_makes_it_paler_and_another_colour_is_told() {
    let painted = |share, settings: &[String]| with(&[effect("SolidColorEffect", share, settings)]);
    let none: [String; 0] = [];
    for (share, grey, colour) in [(0.5, 1.0, 0xffff_ffff_u32), (0.25, 0.2, 0xff33_3333)] {
        let (element, notes) = painted(share, &[set("Color", colour)]);
        assert_eq!(notes, none);
        for point in [0.0, 0.5, 1.0] {
            let Paint {
                brightness,
                contrast,
                ..
            } = element.paint;
            let ours = ((point - 0.5) * contrast + 0.5) * brightness;
            is_near(ours, point + (grey - point) * share);
        }
    }
    let plain = |share, settings: &[String], name: &str| {
        let (element, notes) = painted(share, settings);
        assert_eq!(element.paint, Paint::default());
        assert_eq!(notes, [name]);
    };
    plain(0.5, &[], "je zafarbený efektom Solid Color, je bez neho");
    plain(
        1.0,
        &[set("Show Image", 1)],
        "má pod obrazom farbu, je bez nej",
    );
    // Nobody sees it under a film that has nothing clear.
    for path in ["a.mp4", "b.JPG", "c.jpeg", "a.mp4.mov"] {
        let mut clip = Clip::new([0, 0], "a", file(path, [200, 100]));
        clip.effects = vec![effect("SolidColorEffect", 1.0, &[set("Show Image", 1)])];
        let (element, deck) = element(clip);
        assert_eq!((element.paint, deck.notes), (Paint::default(), vec![]));
    }
}

/// How much is seen of an effect does not say all: Arena has as many mixtures for it as for two layers.
#[test]
fn an_effect_that_is_mixed_in_another_way_is_told() {
    let name = "má efekt primiešaný inak, ako sa tu dá, je bez neho";
    let of = |kind, mode, share, settings: &[String]| with(&[mixed(kind, mode, share, settings)]);
    let inverted = |share| of("InvertRGB", "Add", share, &[]);
    for (kind, mode, share) in [
        ("HueRotate", "Add", 0.5),
        ("InvertRGB", "Lighten", 0.5),
        ("InvertRGB", "Add", 0.4),
        ("InvertRGB", "Add", 0.6),
        ("HueRotate", "Add", 0.995),
    ] {
        let (element, notes) = of(kind, mode, share, &[set("Hue Rotate", 0.5)]);
        assert_eq!(element.paint, Paint::default());
        assert_eq!(notes, [name]);
    }
    // All of it is the same in every mixture.
    let (element, notes) = inverted(1.0);
    assert_eq!((element.paint.invert, notes.len()), ([1.0; 3], 0));
    let (element, notes) = of("InvertRGB", "Alpha", 0.5, &[]);
    assert_eq!((element.paint.invert, notes.len()), ([0.5; 3], 0));
}

#[test]
fn a_picture_and_its_opposite_are_white_together() {
    let is_white = |before: &[String], sides: &[String]| {
        let all = [before, &[mixed("InvertRGB", "Add", 0.5, sides)]].concat();
        let (element, notes) = with(&all);
        let Paint {
            brightness,
            contrast,
            ..
        } = element.paint;
        let black = 0.5 * (1.0 - contrast) * brightness;
        black >= 0.999 && notes.is_empty()
    };
    assert!(is_white(&[], &[]));
    // Blue stays as it is, twice: that is white only when it is light already.
    let blue = [set("B", 0)];
    assert!(!is_white(&[], &blue));
    let paler = |share| effect("SolidColorEffect", share, &[set("Color", 0xffff_ffff_u32)]);
    assert!(is_white(&[paler(0.6)], &blue));
    assert!(!is_white(&[paler(0.4)], &blue));
}

/// Measured in Arena: what is left of the line is what is as far to the right of it.
#[test]
fn a_mirror_in_a_picture_makes_two_of_it() {
    let of = |effects: &[String]| {
        let mut clip = Clip::new([0, 0], "a", file("a.mov", [200, 100]));
        clip.effects = effects.to_vec();
        let (scenes, deck) = scenes(&[clip]);
        (scenes[0].elements.clone(), deck.notes)
    };
    let mirror = |at: f32| effect("Mirror", 1.0, &[set("X", at)]);
    let (both, notes) = of(&[mirror(0.4)]);
    assert!(notes.is_empty(), "{notes:?}");
    let [left, right] = &both[..] else {
        panic!("{both:?}");
    };
    assert_eq!(left.place, Some(Place::from([400.0, 150.0, 81.0, 100.0])));
    assert_eq!(right.place, Some(Place::from([480.0, 150.0, 120.0, 100.0])));
    assert_eq!([left.flip, right.flip], [Flip::Across, Flip::None]);
    // From 0.8 down to the line at 0.4, and the one point below the other half.
    let crops = [
        (left, [0.395, 0.0, 0.2, 0.0]),
        (right, [0.4, 0.0, 0.0, 0.0]),
    ];
    for (half, wanted) in crops {
        (0..4).for_each(|side| is_near(half.crop[side], wanted[side]));
    }
    assert_eq!(left.source, right.source);
    let none: [String; 0] = [];
    let (plain, notes) = of(&[mirror(0.0)]);
    assert_eq!((plain.len(), &notes[..]), (1, &none[..]));
    for other in [mirror(0.6), effect("Mirror", 0.5, &[set("X", 0.4)])] {
        let (one, notes) = of(&[other]);
        assert_eq!(one.len(), 1);
        assert_eq!(notes, ["má efekt Mirror, je bez neho: „a“ v scéne „a“"]);
    }
}

/// A text of its own in a clip as large as the composition.
fn text(
    name: &'static str,
    kind: &str,
    settings: &[String],
) -> (Element, wall_arena::Letters, Vec<String>) {
    let mut clip = Clip::new([0, 0], name, draws(kind, settings));
    clip.size = SIZE;
    let (element, deck) = element(clip);
    let letters = deck.letters[element.style.as_ref().unwrap()].clone();
    (element, letters, deck.notes)
}

#[test]
fn letters_have_their_size_their_colours_and_their_place() {
    let words = set("Text", "Ahoj\nsvet");
    let (usual, letters, notes) = text("nápis", "BlockTextGenerator", std::slice::from_ref(&words));
    assert!(notes.is_empty());
    assert_eq!(usual.source, Source::Text("Ahoj\nsvet".into()));
    assert_eq!(usual.name, "nápis");
    // As wide as the composition.
    assert_eq!(usual.place, Some(Place::from([0.0, 0.0, 1000.0, 400.0])));
    assert_eq!(usual.style.as_deref(), Some("Arial Bold 128"));
    assert_eq!(
        (letters.font.as_str(), letters.face.as_str()),
        ("Arial", "Bold")
    );
    assert_eq!((letters.size, letters.gap), (128.0, 0.0));
    assert_eq!((letters.colour, letters.outline), (Colour([255; 3]), None));
    assert_eq!(
        (letters.across, letters.down),
        (Across::Middle, Down::Middle)
    );
    let (other, letters, _) = text(
        "nápis",
        "BlockTextGenerator",
        &[
            words.clone(),
            set("Font", "Anton"),
            set("Style", "Regular"),
            set("Size", 0.5),
            set("Scale", 2),
            set("Spacing Y", 20),
            set("Spacing X", -8),
            set("Alignment", 0),
            set("AlignmentVertically", 0),
            set("Color", 0x8000_ff00_u32),
            set("Outline Color", RED),
            set("Outline Width", 0.5),
            set("Position X", 30),
            set("Position Y", 40),
            set("Line Width", 600),
            set("Rotation", std::f32::consts::FRAC_PI_2),
            set("Opacity", 0.5),
        ],
    );
    let red = Outline {
        width: 3.0,
        colour: Colour([255, 0, 0]),
    };
    assert_eq!(
        (letters.font.as_str(), letters.face.as_str()),
        ("Anton", "Regular")
    );
    assert_eq!((letters.size, letters.gap), (128.0, 0.2));
    assert_eq!(letters.spacing, -0.0625);
    assert_eq!(
        (letters.colour, letters.outline),
        (Colour([0, 255, 0]), Some(red))
    );
    assert_eq!((letters.across, letters.down), (Across::Left, Down::Top));
    is_near(other.paint.share, 0.502 * 0.5);
    let place = other.place.unwrap();
    is_near(place.turn, 90.0);
    assert_eq!([place.width, place.height], [600.0, 400.0]);
    // It turns around the middle of its clip, not around its own.
    is_near(place.left + 300.0, 500.0 - 40.0);
    is_near(place.top + 200.0, 200.0 + 30.0);
    let right = [
        words.clone(),
        set("Alignment", 2),
        set("AlignmentVertically", 2),
    ];
    let (_, letters, _) = text("nápis", "BlockTextGenerator", &right);
    assert_eq!(
        (letters.across, letters.down),
        (Across::Right, Down::Bottom)
    );
    // The plain generator has all of its lines in the middle of its clip.
    let (plain, letters, _) = text("nápis", "TextGenerator", &right);
    assert_eq!(
        (letters.across, letters.down),
        (Across::Middle, Down::Middle)
    );
    assert_eq!(plain.place, Some(Place::from([0.0, 0.0, 1000.0, 400.0])));
    // An outline that nobody sees is none.
    for none in [set("Outline Width", 0.01), set("Outline Color", 0)] {
        let wide = set("Outline Width", 1);
        let (_, letters, _) = text("a", "BlockTextGenerator", &[words.clone(), none, wide]);
        assert_eq!(letters.outline, None);
    }
}

#[test]
fn a_text_keeps_its_empty_lines() {
    for written in ["A", "\n\nA", "A\n\n", "  A\n B  "] {
        let (element, _, _) = text("a", "BlockTextGenerator", &[set("Text", written)]);
        assert_eq!(element.source, Source::Text(written.into()));
        assert_eq!(element.place.unwrap().top, 0.0);
    }
    let all = [set("Text", "\n\nA")];
    let (element, _, _) = text("#timer", "BlockTextGenerator", &all);
    assert_eq!(element.place.unwrap().top, 0.0);
}

#[test]
fn what_letters_do_that_ours_do_not_is_told() {
    let notes = |more: &[String]| {
        let all = [&[set("Text", "A")], more].concat();
        text("a", "BlockTextGenerator", &all).2
    };
    let comes = "má písmená, ktoré sa hýbu po jednom, prevzaté stoja";
    let comes = [format!("{comes}: „a“ v scéne „a“")];
    let is_on = set("Animated", 1);
    let sways = moving("Animated Position X", [-10.0, 10.0], 1.0);
    assert_eq!(notes(&[is_on.clone(), sways.clone()]), comes);
    let grows = moving("Scale", [1.0, 1.5], 1.0);
    assert_eq!(notes(&[is_on.clone(), grows]), comes);
    // Nothing moves them when it is off, or when nothing is set to go anywhere.
    let none: [String; 0] = [];
    assert_eq!(notes(&[set("Animated", 0), sways]), none);
    assert_eq!(notes(&[is_on, moving("Scale", [1.0; 2], 1.0)]), none);
}

#[test]
fn letters_that_stopped_on_their_way_lie_beside_their_place() {
    let place = |more: &[String]| {
        let all = [&[set("Text", "A"), set("Position X", 20)], more].concat();
        let (element, _, notes) = text("a", "BlockTextGenerator", &all);
        assert!(notes.is_empty(), "{notes:?}");
        let place = element.place.unwrap();
        [place.left, place.top]
    };
    let aside = [
        set("Animated Position X", -3.5),
        set("Animated Position Y", 2),
    ];
    let [left, top] = place(&aside);
    assert_eq!(place(&[]), [left, top]);
    let all = [&aside[..], &[set("Animated", 1)]].concat();
    assert_eq!(place(&all), [left - 3.5, top + 2.0]);
}
