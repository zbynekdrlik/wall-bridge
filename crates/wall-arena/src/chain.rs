//! What the effects of a clip, its layer and its group make of a picture, one after the other.

use crate::colour::{self, Ink};
use crate::deck::Effect;
use crate::place::{Lay, Shift};
use crate::preset::Slices;
use crate::value::Value;
use crate::xml::{child, children, number, param};
use roxmltree::Node;
use std::collections::BTreeSet;
use wall_core::{
    Bloom, COLOURS, Clear, Coarse, Colour, Fit, Grain, MaskBy, Move, Of, Paint, Shadow, Sweep,
    Vignette,
};

/// The most that a number of a look can be.
const MOST: f32 = 10.0;
/// Our soft edges end so many times as far as the curve that Arena has says.
const SOFT: f32 = 2.5;

/// How many times as much colour there is at a place of the slider, above its middle.
const SATURATION: [(f32, f32); 10] = [
    (0.5, 1.0),
    (0.6, 1.255),
    (0.65, 1.447),
    (0.7, 1.716),
    (0.753, 2.136),
    (0.8, 2.712),
    (0.85, 3.703),
    (0.903, 5.588),
    (0.95, 8.8),
    (1.0, 15.97),
];

/// How far a bloom goes with its gaussian.
const GLOW: [(f32, f32); 4] = [(0.0, 0.1), (0.1, 0.25), (0.5, 1.0), (1.0, 1.2)];

/// A picture with all that was done to it.
#[derive(Debug, Clone)]
pub struct Seen {
    pub lay: Lay,
    pub paint: Paint,
    /// What of it goes by itself, without its place.
    pub moves: Vec<Move>,
    pub mask: Option<Masked>,
}

/// The file of a mask, as Arena knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Masked {
    pub file: String,
    pub fit: Fit,
    pub by: MaskBy,
}

/// What cannot be taken over.
pub type Troubles = BTreeSet<&'static str>;

impl Seen {
    pub fn new(lay: Lay) -> Seen {
        Seen {
            lay,
            paint: Paint::default(),
            moves: Vec::new(),
            mask: None,
        }
    }
}

/// The effect that puts a picture into slices.
const ONTO: &str = "ScreenLayerTransform";

/// Does to this picture what the effects say. Arena can show one picture in several slices, and then there
/// are as many.
pub fn through(
    seen: Seen,
    effects: &[Effect],
    slices: &Slices,
    troubles: &mut Troubles,
) -> Vec<Seen> {
    let mut all = vec![seen];
    for effect in effects {
        let mut next = Vec::new();
        for seen in all {
            match effect.kind {
                ONTO => onto(seen, effect.node, slices, troubles, &mut next),
                "Mirror" => folded(seen, effect, troubles, &mut next),
                _ => next.push(one(seen, effect, troubles)),
            }
        }
        all = next;
    }
    all.retain(|seen| !seen.lay.is_gone);
    all
}

fn note(troubles: &mut Troubles, what: impl Into<Option<&'static str>>) {
    if let Some(what) = what.into() {
        troubles.insert(what);
    }
}

/// A colour that is only seen where the picture is clear.
pub fn is_under(effect: &Effect) -> bool {
    effect.kind == "SolidColorEffect" && number(effect.node, "Show Image") == Some(1.0)
}

/// The slices that an effect names.
pub fn named<'a>(node: Node<'a, 'a>) -> impl Iterator<Item = &'a str> {
    let named = children(node, "Params").flat_map(|all| children(all, "ParamScreenLayers"));
    let named = named.filter_map(|one| child(one, "Layers"));
    let named = named.flat_map(|one| children(one, "Layer"));
    named.filter_map(|one| one.attribute("uniqueId"))
}

/// Once in each slice that the effect names and the stage has.
fn onto(seen: Seen, node: Node, slices: &Slices, troubles: &mut Troubles, all: &mut Vec<Seen>) {
    let named: Vec<usize> = named(node).filter_map(|id| slices.find(id)).collect();
    // So Arena does it too.
    if named.is_empty() {
        all.push(seen);
        return;
    }
    let scaling = number(node, "Scaling").unwrap_or(2.0) as u32;
    if scaling == 5 {
        note(troubles, "má v obraze dieru v tvare výrezu, je bez nej");
        all.push(seen);
        return;
    }
    for at in named {
        let mut seen = seen.clone();
        let place = slices.parts[at].place;
        let trouble = with_its_lengths(&mut seen, |lay| lay.onto(at, &place, scaling));
        note(troubles, trouble);
        all.push(seen);
    }
}

/// Twice, when a mirror stands in it.
fn folded(seen: Seen, effect: &Effect, troubles: &mut Troubles, all: &mut Vec<Seen>) {
    let share = effect.share.and_then(|one| number(one, "Opacity"));
    let at = number(effect.node, "X").unwrap_or(0.0);
    let halves = match at {
        0.0 => return all.push(seen),
        0.0..=0.5 if share.is_none_or(|share| share == 1.0) => seen.lay.clone().folded(at),
        _ => Err("má efekt Mirror, je bez neho"),
    };
    match halves {
        Ok(halves) => all.extend(halves.map(|lay| Seen {
            lay,
            ..seen.clone()
        })),
        Err(what) => {
            note(troubles, what);
            all.push(seen);
        }
    }
}

/// Its blur and its shadows were as long as they are in its frame, and go with it.
fn with_its_lengths<T>(seen: &mut Seen, change: impl FnOnce(&mut Lay) -> T) -> T {
    let before = (seen.lay.long, seen.lay.place().turn, seen.lay.flip());
    let done = change(&mut seen.lay);
    let by = seen.lay.long / before.0;
    let flip = seen.lay.flip();
    longer(&mut seen.paint, by);
    let is_mirrored = [
        flip.across() != before.2.across(),
        flip.down() != before.2.down(),
    ];
    let mirrored = |side: usize, by: f32| if is_mirrored[side] { -by } else { by };
    let turned = match is_mirrored[0] != is_mirrored[1] {
        true => seen.lay.place().turn + before.1,
        false => seen.lay.place().turn - before.1,
    };
    let (sin, cos) = turned.to_radians().sin_cos();
    let paint = &mut seen.paint;
    for shadow in paint.shadow.iter_mut().chain(&mut paint.second_shadow) {
        let [right, low] = [mirrored(0, shadow.right), mirrored(1, shadow.down)];
        shadow.right = right * cos - low * sin;
        shadow.down = right * sin + low * cos;
    }
    done
}

/// Makes all lengths in it so many times as long.
pub fn longer(paint: &mut Paint, by: f32) {
    let Paint {
        blur,
        bloom,
        coarse,
        grain,
        shadow,
        second_shadow,
        ..
    } = paint;
    let mut all = vec![blur];
    all.extend(bloom.iter_mut().map(|one| &mut one.blur));
    let coarse = coarse.iter_mut();
    all.extend(coarse.flat_map(|one| [&mut one.across, &mut one.down, &mut one.step]));
    let grain = grain.iter_mut();
    all.extend(grain.flat_map(|one| [&mut one.across, &mut one.down]));
    let shadows = shadow.iter_mut().chain(second_shadow);
    all.extend(shadows.flat_map(|one| [&mut one.right, &mut one.down, &mut one.blur]));
    all.into_iter().for_each(|one| *one *= by);
}

fn one(mut seen: Seen, effect: &Effect, troubles: &mut Troubles) -> Seen {
    let node = effect.node;
    let share = match effect.share {
        Some(share) => Value::read(share, "Opacity", 1.0, [0.0, 1.0]),
        None => Value::of(1.0),
    };
    if share.ends().iter().all(|end| *end <= 0.0) {
        return seen;
    }
    // All of an effect is the same in every mixture, and what draws something is an element of its own.
    let is_all = share.ends().iter().all(|end| *end > 0.995);
    if effect.mode.is_some() && !is_all && !["TextBlock", "Shaper"].contains(&effect.kind) {
        if !is_white(&seen.paint, effect, &share) {
            note(
                troubles,
                "má efekt primiešaný inak, ako sa tu dá, je bez neho",
            );
            return seen;
        }
        bright(&mut seen.paint, 0.0, 1.0);
        return seen;
    }
    let read = |name, usual| Value::read(node, name, usual, [0.0, 1.0]);
    let of = |name, usual: f32| number(node, name).unwrap_or(usual);
    let paint = &mut seen.paint;
    if ["Blur", "PixelBlur", "Bloom"].contains(&effect.kind) {
        // Arena has only what is in the frame then, and what fills it ends there. What moves in it stays whole.
        let _ = seen.lay.cut_by_its_frame();
        paint.spills |= !seen.lay.fills_its_frame();
    }
    let mut only_all = true;
    match effect.kind {
        "TransformEffect" => {
            let is_own = effect.share.is_none();
            let found = transform(&mut seen, node);
            found.into_iter().for_each(|what| note(troubles, what));
            if is_own {
                seen.lay.open();
            }
        }
        "Flip" => with_its_lengths(&mut seen, |lay| {
            for (side, name, usual) in [(0, "Horizontal", 1.0), (1, "Vertical", 0.0)] {
                if of(name, usual) == 1.0 {
                    lay.mirror(side);
                }
            }
        }),
        "Crop" => {
            if of("Invert", 0.0) == 1.0 {
                note(troubles, "má v obraze dieru, je bez nej");
                return seen;
            }
            let [width, height] = seen.lay.frame();
            let [left, top] = [of("Left", 0.0), of("Top", 0.0)];
            // Without a number it goes to the end, whatever the file says is usual.
            let [right, bottom] = [of("Right", width), of("Bottom", height)];
            let from = |side: f32, all: f32| side - all / 2.0;
            // Any two sides are between which it is seen, also when they are changed.
            let to = [
                from(left.min(right), width),
                from(top.min(bottom), height),
                from(left.max(right), width),
                from(top.max(bottom), height),
            ];
            note(troubles, seen.lay.cut(to).err());
            if ["Left", "Top", "Right", "Bottom"]
                .iter()
                .any(|name| read(name, 0.0).goes.is_some())
            {
                note(troubles, "má výrez, ktorý sa hýbe, prevzatý stojí");
            }
        }
        "Mask" => mask(&mut seen, node, troubles),
        "DropShadow" => {
            only_all = false;
            shadow(&mut seen, node, &share, troubles);
        }
        "InvertRGB" => {
            only_all = false;
            let sides = ["R", "G", "B"].map(|name| of(name, 1.0));
            let now = share.rest();
            // What moves is the same for all three.
            let by = if share.goes.is_some() { 0.0 } else { now };
            for (one, side) in paint.invert.iter_mut().zip(sides) {
                let by = by * side;
                *one = *one + by - 2.0 * *one * by;
            }
            seen.moves.extend(share.moves(Of::Invert, |share| share));
        }
        "HueRotate" => {
            let turn = read("Hue Rotate", 0.0).times(360.0);
            paint.hue += turn.rest();
            seen.moves
                .extend(turn.moves(Of::Hue, |to| to - turn.rest()));
            paint.vivid = (paint.vivid * 2.0 * of("Sat. Scale", 0.5)).min(MOST);
        }
        "Vibrance" => {
            paint.vibrance = (paint.vibrance + of("Vibrance", 0.0)).clamp(-1.0, 1.0);
        }
        "Saturation" => {
            paint.saturation = (paint.saturation * saturation(of("Saturation", 0.5))).min(MOST);
        }
        "BrightnessContrast" => {
            let [times, more] = lighter(node);
            bright(paint, times, more);
        }
        "Colorize" => colorize(&mut seen, node, troubles),
        "Blur" => {
            let [width, height] = seen.lay.frame();
            let sides = [("Blur X Distance", width), ("Blur Y Distance", height)];
            let [x, y] = sides.map(|(name, side)| 0.0485 * side * of(name, 0.05));
            let by = (of("Gaussian", 0.2) / 0.2).powf(0.8);
            paint.blur = paint.blur.hypot(SOFT * (x * y).sqrt() * by);
        }
        "PixelBlur" => {
            paint.coarse = Some(Coarse {
                across: of("Distance X", 20.0),
                down: of("Distance Y", 20.0),
                step: of("Interval", 2.0).max(1.0),
                width: of("Gaussian", 0.2).clamp(0.0, 1.0),
            });
        }
        "NoisyEffect" => {
            only_all = false;
            let [width, height] = seen.lay.frame();
            let strong = of("Noise", 0.125) * share.rest();
            paint.grain = Some(Grain {
                across: strong * of("Noise X", 1.0) / 2.0 * width,
                down: strong * of("Noise Y", 1.0) / 2.0 * height,
                grey: strong.clamp(0.0, 1.0),
                light: 2.0 * strong * of("Noise C", 0.0),
            });
        }
        "AutoMask" => {
            only_all = false;
            paint.clear = Some(clear(node, share.rest()));
        }
        "Bloom" => {
            only_all = false;
            bloom(&mut seen, node, share.rest());
        }
        "Vignette" => {
            only_all = false;
            // With x and y from -1 to 1 in its frame so much is seen of it, from 0 to 1:
            // 44 (1 - Softness) (((1 - x^2) (1 - y^2)) ^ (2 Roundness) - Size).
            let steep = 44.0 * (1.0 - of("Softness", 0.96));
            let to = 1.0 - of("Size", 0.0);
            paint.vignette = Some(Vignette {
                from: to - 1.0 / steep.max(0.01),
                to,
                share: share.rest(),
                clears: true,
                corners: (2.0 * of("Roundness", 0.3)).max(0.001),
                at: seen.lay.framed(),
            });
        }
        "Radar" => {
            // It goes round in its frame, and ours on the picture, which may be turned in there.
            let turn = read("Angle", 0.0).times(360.0);
            paint.sweep = Some(Sweep {
                at: turn.rest() - seen.lay.place().turn,
                trail: of("Trail Length", 0.75).clamp(0.0, 1.0),
                least: of("Fade", 0.1).clamp(0.0, 1.0),
                around: seen.lay.middle(),
            });
            seen.moves
                .extend(turn.moves(Of::SweepTurn, |to| to - turn.rest()));
        }
        "SolidColorEffect" => {
            only_all = false;
            let ink = Ink::read(node, "Color", [255, 0, 0]);
            if of("Show Image", 0.0) == 1.0 {
                note(troubles, "má pod obrazom farbu, je bez nej");
            } else if ink.is_grey() {
                let share = share.rest();
                let grey = f32::from(ink.colour.0[0]) / 255.0;
                bright(paint, 1.0 - share, share * grey);
            } else {
                note(troubles, "je zafarbený efektom Solid Color, je bez neho");
            }
        }
        // What they write or draw is an element of its own.
        "TextBlock" | "Shaper" => only_all = false,
        kind => {
            only_all = false;
            note(troubles, unknown(kind));
        }
    }
    if only_all && !share.ends().iter().all(|end| (0.95..).contains(end)) {
        note(troubles, "má efekt len sčasti, prevzatý je celý");
    }
    seen
}

/// Arena mixes an effect with what was there as it mixes two pictures: at a half both are there as the mixture
/// has them, before it that comes, and after it what was there goes. So a picture and its opposite are white,
/// and what is light already is white with itself.
fn is_white(paint: &Paint, effect: &Effect, share: &Value) -> bool {
    let darkest = paint.brightness * (1.0 - paint.contrast) / 2.0;
    let is_opposite = |side| number(effect.node, side).unwrap_or(1.0) == 1.0;
    effect.kind == "InvertRGB"
        && effect.mode == Some("Add")
        && share.ends().iter().all(|end| (0.49..0.51).contains(end))
        && (["R", "G", "B"].into_iter()).all(|side| is_opposite(side) || darkest >= 0.5)
}

/// What people call the effects that are not taken over.
fn unknown(kind: &str) -> &'static str {
    match kind {
        "WaveWarp" => "má efekt Wave Warp, je bez neho",
        "MetaShape" => "má efekt Shaper, je bez neho",
        "WireEffect" => "má efekt Wire, je bez neho",
        "ShiftRGB" | "ShiftGlitch" => "má efekt Shift, je bez neho",
        _ => "má zriedkavý efekt, je bez neho",
    }
}

fn transform(seen: &mut Seen, node: Node) -> Vec<&'static str> {
    let read = |name, usual| Value::read(node, name, usual, [0.0, 1.0]);
    let times = |name| read(name, 100.0).times(0.01);
    let shift = Shift {
        by: [read("Position X", 0.0), read("Position Y", 0.0)],
        size: times("Scale"),
        sides: [times("Scale W"), times("Scale H")],
        turn: read("Rotation Z", 0.0),
        anchor: [read("Anchor X", 0.0), read("Anchor Y", 0.0)],
    };
    // Out of the wall: half a turn is a mirror, and nothing else can be said of it here.
    let out = [(1, "Rotation X"), (0, "Rotation Y")].map(|(side, name)| (side, read(name, 0.0)));
    let mut troubles = Vec::new();
    for (side, turn) in out {
        let halves = turn.now / 180.0;
        let is_flat = (-0.01..=0.01).contains(&(halves - halves.round()));
        if turn.goes.is_some() || !is_flat {
            troubles.push("je otočený do priestoru, prevzatý je rovno");
        } else if halves.round() as i32 % 2 != 0 {
            with_its_lengths(seen, |lay| lay.mirror(side));
        }
    }
    troubles.extend(with_its_lengths(seen, |lay| lay.shift(&shift)));
    troubles
}

fn mask(seen: &mut Seen, node: Node, troubles: &mut Troubles) {
    let Some(file) = param(node, "Image").filter(|file| !file.is_empty()) else {
        return;
    };
    if seen.mask.is_some() {
        note(troubles, "má dve masky, prevzatá je prvá");
        return;
    }
    let [width, height] = seen.lay.frame().map(|side| side / 2.0);
    let is_cut = seen.lay.cut([-width, -height, width, height]).is_ok();
    if !is_cut || !seen.lay.fills_its_frame() {
        note(troubles, "má masku cez celú plochu, je bez nej");
        return;
    }
    let fit = match number(node, "Resize").unwrap_or(3.0) as u32 {
        2 => Fit::Whole,
        _ => Fit::Stretch,
    };
    let by = match number(node, "Channel").unwrap_or(1.0) as u32 {
        5 => MaskBy::Cover,
        one => {
            let is_one = (2..=4).contains(&one);
            note(
                troubles,
                is_one.then_some("má masku podľa jednej farby, prevzatá je podľa svetla"),
            );
            MaskBy::Light
        }
    };
    let file = file.into();
    seen.mask = Some(Masked { file, fit, by });
}

/// What is dark goes, or with Invert what is bright. When only a part of the effect counts, as much stays of
/// what would go.
fn clear(node: Node, share: f32) -> Clear {
    let contrast = number(node, "Contrast").unwrap_or(0.5);
    let steep = match contrast <= 0.5 {
        true => 2.0 * contrast,
        false => 1.0 + 10.0 * (contrast - 0.5),
    };
    let far = 1.0 / steep.max(0.01);
    let [from, to] = match number(node, "Invert") == Some(1.0) {
        true => [1.0, 1.0 - far],
        false => [0.0, far],
    };
    Clear {
        from: from - (to - from) * (1.0 - share) / share.max(0.01),
        to,
    }
}

/// What it has of Arena's is in the pictures of it that were measured, see vstack#232.
fn bloom(seen: &mut Seen, node: Node, share: f32) {
    let read = |name, usual| Value::read(node, name, usual, [0.0, 1.0]);
    let [threshold, knee] = [read("Threshold", 0.9), read("Knee", 0.1)];
    let rounds = read("Iterations", 2.0).rest();
    let amount = read("Amount", 1.0);
    let from = (threshold.rest() - knee.rest()).clamp(0.0, 0.99);
    let strong = |amount: f32| {
        let strong = 5.0 * amount.max(0.0) * rounds;
        0.85 * strong.powf(1.36) / (1.0 - from) * share
    };
    let [one, other] = amount.ends().map(strong);
    let most = one.max(other);
    if (..0.01).contains(&most) {
        return;
    }
    seen.moves
        .extend(amount.moves(Of::Bloom, |to| strong(to) / most));
    let [starts, ends] = [&threshold, &knee].map(Value::rest);
    let higher = threshold.moves(Of::BloomFrom, |to| to - starts);
    let lower = knee.moves(Of::BloomFrom, |to| ends - to);
    seen.moves.extend(higher.into_iter().chain(lower));
    let far = along(&GLOW, read("Gaussian", 0.5).rest());
    seen.paint.bloom = Some(Bloom {
        from,
        blur: 50.0 * read("Size", 0.25).rest() * 1.65_f32.powf(rounds - 1.0) * far,
        share: most,
    });
}

fn shadow(seen: &mut Seen, node: Node, share: &Value, troubles: &mut Troubles) {
    let of = |name, usual: f32| number(node, name).unwrap_or(usual);
    let ink = Ink::read(node, "Color", [0, 0, 0]);
    let share = (ink.alpha * share.rest()).clamp(0.0, 1.0);
    if share <= 0.0 {
        return;
    }
    let is_second = seen.paint.shadow.is_some();
    if seen.paint.second_shadow.is_some() {
        note(troubles, "má tri tiene, prevzaté sú prvé dva");
        return;
    }
    let spread = Value::read(node, "Spread", 0.001_25, [0.0, 1.0]);
    if spread.goes.is_some() {
        note(troubles, "má tieň, ktorý sa rozširuje, prevzatý stojí");
    }
    let [width, height] = seen.lay.frame();
    let blur = SOFT * spread.rest() * (width * height * of("Strength", 8.0)).sqrt();
    let far = of("Distance", 10.0);
    let angle = Value::read(node, "Angle", 45.0, [-180.0, 180.0]);
    let (sin, cos) = angle.rest().to_radians().sin_cos();
    // It would be all behind its picture.
    let is_little = |by: f32| (0.0..0.5).contains(&by);
    if is_little(far.abs()) && is_little(blur) {
        return;
    }
    let shadow = Shadow {
        right: far * cos,
        down: -far * sin,
        blur,
        colour: ink.colour,
        share,
    };
    let turn = angle.moves(Of::ShadowTurn, |to| angle.rest() - to);
    let turn = turn.filter(|_| !is_little(far.abs()));
    if is_second {
        seen.paint.second_shadow = Some(shadow);
        seen.moves.extend(ink.hue(Of::SecondShadowHue));
        note(
            troubles,
            turn.map(|_| "má druhý tieň, ktorý chodí okolo, prevzatý stojí"),
        );
    } else {
        seen.paint.shadow = Some(shadow);
        seen.moves.extend(ink.hue(Of::ShadowHue));
        seen.moves.extend(turn);
    }
}

fn colorize(seen: &mut Seen, node: Node, troubles: &mut Troubles) {
    let is_inverted = number(node, "Invert") == Some(1.0);
    let by = 5.0 * number(node, "Contrast").unwrap_or(0.2);
    if number(node, "Mode") == Some(1.0) {
        let mut palette = colour::palette(node, "Color");
        if !(2..=COLOURS).contains(&palette.len()) {
            note(troubles, "je ofarbený paletou, ktorá sa nedá prevziať");
            return;
        }
        if is_inverted {
            palette.reverse();
        }
        if !(0.99..=1.01).contains(&by) {
            note(troubles, "je ofarbený paletou s iným kontrastom");
        }
        seen.paint.palette = palette;
        return;
    }
    let ink = Ink::read(node, "Color", [255, 0, 0]);
    if is_inverted {
        seen.paint.palette = vec![ink.colour, Colour([0; 3])];
    } else {
        seen.paint.tint = Some(ink.colour);
        seen.moves.extend(ink.hue(Of::TintHue));
    }
    bright(&mut seen.paint, by, 0.0);
}

/// A `BrightnessContrast`: how many times itself every number of the picture becomes, and how much more.
fn lighter(node: Node) -> [f32; 2] {
    let [contrast, more] = ["Contrast", "Brightness"].map(|name| number(node, name).unwrap_or(0.0));
    let steep = 1.0 + contrast.min(0.0) + 5.0 * contrast.max(0.0);
    [steep, more * steep]
}

/// The same for an effect over all of a composition. None when it does something else.
pub fn over_all(effect: &Effect) -> Option<[f32; 2]> {
    let share = effect.share.and_then(|one| number(one, "Opacity"));
    let share = share.unwrap_or(1.0);
    let is_it = effect.kind == "BrightnessContrast" && effect.mode.is_none();
    is_it.then(|| {
        let [times, more] = lighter(effect.node);
        [1.0 + share * (times - 1.0), share * more]
    })
}

/// Every number of the picture becomes so many times itself and so much more, after what it became
/// before.
fn bright(paint: &mut Paint, times: f32, more: f32) {
    let was = paint.brightness * paint.contrast;
    let beside = (paint.brightness - was) / 2.0;
    let (times, more) = (times * was, times * beside + more);
    // As we say it: contrast around the middle, and then the brightness.
    let all = times + 2.0 * more;
    paint.brightness = all.clamp(0.0, MOST);
    paint.contrast = match (1e-3..).contains(&all) {
        true => (times / all).clamp(0.0, MOST),
        false => 1.0,
    };
}

fn saturation(at: f32) -> f32 {
    match at <= 0.5 {
        true => 2.0 * at.max(0.0),
        false => along(&SATURATION, at.min(1.0)),
    }
}

/// Between the numbers of a table it is straight.
fn along(table: &[(f32, f32)], at: f32) -> f32 {
    let after = table.iter().position(|(from, _)| *from >= at);
    let after = after.unwrap_or_default().max(1);
    let [(from, one), (to, other)] = [table[after - 1], table[after]];
    one + (other - one) * (at - from) / (to - from)
}
