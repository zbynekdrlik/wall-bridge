//! A preset of Arena's Advanced Output as a stage.
//!
//! In Arena a slice is a part of the composition and a place in an output. Where the panels hang it does
//! not know, so people who need to see that make a screen of it for themselves, with the same slices once
//! more at their real places: here such a screen is the view, and the places of the panels come from it.
//! Without one the composition is the stage. The slices of a screen without a device only name places, and
//! so do those that are switched off. When no screen has a device, the file is from a computer without the
//! card that it was made for.

use crate::ArenaError;
use crate::xml::{child, number, param};
use roxmltree::{Document, Node};
use std::collections::BTreeSet;
use wall_core::{Layout, Output, Panel, Place, Spot, To, Tone, Turn};

/// What a slice shows when it shows the composition, and not one of its layers.
const COMPOSITION: &str = "0:1";
/// An SDI card has no size in the file.
const USUAL: [u32; 2] = [1920, 1080];
/// Slices that show the same were laid by hand, so they differ by so many points at most.
const NEAR: f32 = 2.0;
/// And those that have the same name too by so many.
const NEAR_BY_NAME: f32 = 10.0;

/// The stage of a preset.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub layout: Layout,
    /// What of the preset is not in it, or is not surely as it was. In Slovak, for people.
    pub notes: Vec<String>,
}

struct Screen {
    name: String,
    /// The name of the device. None when it has none.
    device: Option<String>,
    size: Option<[u32; 2]>,
    is_on: bool,
    tone: Tone,
    /// Those that show something.
    slices: Vec<Slice>,
    /// Those that are switched off.
    off: Vec<Slice>,
    /// What is not as it was, if this one becomes an output.
    notes: Vec<String>,
}

impl Screen {
    fn goes_out(&self) -> bool {
        self.is_on && self.device.is_some()
    }
}

#[derive(Clone)]
struct Slice {
    name: String,
    from: Place,
    to: Place,
    turn: Turn,
    tone: Tone,
    shape: Vec<Vec<[f32; 2]>>,
}

/// Reads a file from `Documents/Resolume Arena/Presets/Advanced Output`.
pub fn stage(text: &str) -> Result<Stage, ArenaError> {
    let document = Document::parse(text)?;
    let mut notes = Vec::new();
    let screens = document
        .descendants()
        .filter(|one| one.has_tag_name("Screen"));
    let mut screens: Vec<Screen> = screens.map(screen).collect();
    // Panels call their output by name.
    only_once(screens.iter_mut().map(|one| &mut one.name), &mut notes);
    if !screens.iter().any(|one| one.device.is_some()) {
        let empty = |one: &Screen| one.slices.is_empty();
        if !screens.iter().all(empty) {
            notes.push("výstupy nemajú v súbore kartu, ich rozmery treba skontrolovať".into());
        }
        for one in &mut screens {
            one.device = Some(String::new());
        }
    }
    let view = view(&screens).map(|index| screens.remove(index));
    let mut panels = panels(&screens);
    if panels.is_empty() {
        return Err(ArenaError::Empty);
    }
    let is_placed = view.as_ref().is_some_and(|view| hang(&mut panels, view));
    if view.is_some() && !is_placed {
        notes.push(
            "na obrazovke s pohľadom na pódium nie sú všetky panely, preto ich miesta treba \
                    nastaviť"
                .into(),
        );
    }
    let mut outputs: Vec<Output> = screens
        .iter_mut()
        .filter_map(|one| output(one, &mut notes))
        .collect();
    if let Some(view) = &view
        && view.goes_out()
    {
        outputs.push(Output {
            name: view.name.clone(),
            size: view.size.unwrap_or(USUAL),
            overview: true,
            tone: Tone::USUAL,
        });
    }
    let mut layout = Layout {
        size: size(&panels),
        outputs,
        spots: spots(&screens, &panels, is_placed),
        panels,
        groups: Default::default(),
        arrangements: Vec::new(),
        backdrop: None,
    };
    let names = (layout.panels.iter_mut().map(|one| &mut one.name))
        .chain(layout.spots.iter_mut().map(|one| &mut one.name));
    only_once(names, &mut notes);
    Ok(Stage { layout, notes })
}

/// What the effects of a composition can take a picture to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slices {
    /// How many points the composition had that the preset is for.
    pub canvas: Option<[f32; 2]>,
    pub parts: Vec<Cutting>,
}

/// The part of the composition that a slice shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutting {
    /// The number by which an effect knows it. Names can be there twice.
    id: String,
    pub name: String,
    pub place: Place,
}

impl Slices {
    /// Reads them from the same file as a stage, those too that nobody sees.
    pub fn read(text: &str) -> Result<Slices, ArenaError> {
        let document = Document::parse(text)?;
        let mut all = document.descendants();
        let size = all.find(|one| one.has_tag_name("CurrentCompositionTextureSize"));
        let side = |name| size?.attribute(name)?.parse::<f32>().ok();
        let part = |one: Node| {
            let place = rect(&points(child(one, "InputRect")?))?.place;
            Some(Cutting {
                id: one.attribute("uniqueId")?.into(),
                name: param(one, "Name").unwrap_or("panel").trim().into(),
                place: rounded(place, 10.0),
            })
        };
        let canvas = side("width").zip(side("height"));
        Ok(Slices {
            canvas: canvas.map(|(width, height)| [width, height]),
            parts: document.descendants().filter_map(part).collect(),
        })
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.parts.iter().position(|one| one.id == id)
    }
}

/// The slices that only name a place. Those that are switched off on an output can have the name of a
/// panel, and then nothing is lost without them.
fn spots(screens: &[Screen], panels: &[Panel], is_mapped: bool) -> Vec<Spot> {
    let is_panel = |one: &&Slice| panels.iter().any(|panel| panel.name == one.name);
    let places = screens.iter().filter(|one| one.device.is_none());
    let places = places.flat_map(|one| one.slices.iter().chain(&one.off));
    let off = screens.iter().filter(|one| one.goes_out());
    let off = off.flat_map(|one| &one.off).filter(|one| !is_panel(one));
    let spots = places.chain(off).map(|slice| Spot {
        name: slice.name.clone(),
        place: (!is_mapped).then_some(slice.from),
        map: is_mapped.then_some(slice.from),
    });
    spots.collect()
}

fn points(node: Node) -> Vec<[f32; 2]> {
    let side = |one: &Node, name| one.attribute(name)?.parse::<f32>().ok();
    let ones = node.children().filter(|one| one.has_tag_name("v"));
    ones.filter_map(|one| Some([side(&one, "x")?, side(&one, "y")?]))
        .collect()
}

/// A box with its corners in the order in which Arena has them: from the top left one of the picture on,
/// with the clock.
struct Box4 {
    /// As it lies when it is turned back by what is less than a quarter.
    place: Place,
    /// In degrees, with the clock.
    turn: f32,
    /// It is a box, and not askew in itself.
    is_even: bool,
    is_mirrored: bool,
}

/// Arena keeps angles that were meant to be whole with so much beside them, in degrees.
const STRAIGHT: f32 = 0.05;

fn rect(corners: &[[f32; 2]]) -> Option<Box4> {
    let &[one, two, three, four] = corners else {
        return None;
    };
    let both = |[a, b]: [[f32; 2]; 2], [c, d]: [[f32; 2]; 2]| {
        [0, 1].map(|side| (b[side] - a[side] + d[side] - c[side]) / 2.0)
    };
    let across = both([one, two], [four, three]);
    let down = both([one, four], [two, three]);
    let middle = [0, 1].map(|side| (one[side] + two[side] + three[side] + four[side]) / 4.0);
    let [width, height] = [across, down].map(|[x, y]| x.hypot(y));
    let is_mirrored = across[0] * down[1] < across[1] * down[0];
    let [x, y] = across.map(|side| if is_mirrored { -side } else { side });
    let turn = y.atan2(x).to_degrees();
    let whole = (turn / 90.0).round() * 90.0;
    let turn = if (turn - whole).abs() <= STRAIGHT {
        whole
    } else {
        turn
    };
    let [wide, high] = Turn::new(turn)?.sides([width, height]);
    let wanted = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    let is_at = |(corner, [a, b]): (&[f32; 2], [f32; 2])| {
        [0, 1].into_iter().all(|side| {
            let wanted = middle[side] + across[side] * a + down[side] * b;
            (corner[side] - wanted).abs() < 1.0
        })
    };
    let lean = (across[0] * down[0] + across[1] * down[1]).abs();
    let is_even = lean <= width * height / 50.0 && corners.iter().zip(wanted).all(is_at);
    Some(Box4 {
        place: Place::from([middle[0] - wide / 2.0, middle[1] - high / 2.0, wide, high]),
        turn,
        is_even,
        is_mirrored,
    })
}

fn screen(node: Node) -> Screen {
    let name = param(node, "Name")
        .or(node.attribute("name"))
        .unwrap_or("výstup");
    let device = child(node, "OutputDevice").and_then(|one| one.first_element_child());
    let size = device.and_then(|one| {
        let side = |name: &str| {
            let side = number(one, name).or_else(|| one.attribute(name)?.parse().ok());
            side.filter(|side| *side >= 1.0)
                .map(|side| side.round() as u32)
        };
        let width = side("Width").or(side("width"));
        let height = side("Height").or(side("height"));
        width.zip(height).map(|(width, height)| [width, height])
    });
    let device = device.filter(|one| !one.has_tag_name("OutputDeviceVirtual"));
    let mut notes = Vec::new();
    if changed(node, "Opacity", 1.0).is_some() {
        notes.push(format!("výstup „{name}“ mal v Arene zmenené Opacity"));
    }
    let (mut slices, mut off) = (Vec::new(), Vec::new());
    let layers = child(node, "layers")
        .into_iter()
        .flat_map(|all| all.children());
    for one in layers.filter(|one| one.is_element()) {
        if param(one, "Enabled") == Some("0") {
            off.extend(slice(one, name, &mut Vec::new()));
        } else {
            slices.extend(slice(one, name, &mut notes));
        }
    }
    Screen {
        name: name.into(),
        device: device.map(|one| one.attribute("name").unwrap_or_default().to_string()),
        size,
        is_on: param(node, "Enabled") != Some("0"),
        tone: tone(node),
        slices,
        off,
        notes,
    }
}

/// Arena keeps what was set back to nothing with so much beside it.
const NOTHING: f32 = 1e-3;

/// By how much a setting is another one than usual.
fn changed(node: Node, name: &str, usual: f32) -> Option<f32> {
    let by = number(node, name)? - usual;
    (by.abs() > NOTHING).then_some(by)
}

/// Of a screen or a slice. All of it goes from -1 to 1 there, and is nothing when nothing is changed.
fn tone(node: Node) -> Tone {
    let more = |name: &str| {
        let by = changed(node, name, 0.0).unwrap_or(0.0);
        (by.clamp(-1.0, 1.0) * 1000.0).round() / 1000.0
    };
    Tone {
        brightness: 1.0 + more("Brightness"),
        contrast: 1.0 + more("Contrast"),
        colour: ["Red", "Green", "Blue"].map(more),
    }
}

fn slice(node: Node, screen: &str, notes: &mut Vec<String>) -> Option<Slice> {
    let name = param(node, "Name").unwrap_or("panel").trim();
    let mut note = |what: &str| notes.push(format!("„{name}“ na výstupe „{screen}“ {what}"));
    if !node.has_tag_name("Slice") {
        note("nie je obdĺžnik a nie je prevzatý");
        return None;
    }
    if param(node, "Input Source").is_some_and(|from| from != COMPOSITION) {
        note("ukazuje jednu vrstvu Areny a nie celý obraz, nie je prevzatý");
        return None;
    }
    let side = |name| child(node, name).and_then(|one| rect(&points(one)));
    let (Some(from), Some(mut to)) = (side("InputRect"), side("OutputRect")) else {
        note("nemá miesto a nie je prevzatý");
        return None;
    };
    let warp = child(node, "Warper").and_then(|one| child(one, "BezierWarper"));
    let net = warp.and_then(|one| child(one, "vertices")).map(points);
    match net.as_deref().map(corners) {
        // The box is only for the hand, and the net is what there was.
        Some(Some(net)) => to = rect(&net)?,
        Some(None) => note("je v Arene ohnutý, prevzatý je rovno"),
        None => {}
    }
    if !(from.is_even && to.is_even) {
        note("bol v Arene skosený, prevzatý je rovno");
    }
    let is_flipped = param(node, "Flip").is_some_and(|flip| flip != "0");
    if from.is_mirrored != to.is_mirrored || is_flipped {
        note("bol v Arene zrkadlovo obrátený, prevzatý je bez toho");
    }
    Some(Slice {
        name: name.into(),
        from: rounded(from.place, 10.0),
        to: to.place,
        turn: Turn::new(((from.turn - to.turn) * 100.0).round() / 100.0)?,
        tone: tone(node),
        shape: node
            .children()
            .filter(|one| one.has_tag_name("SliceMask"))
            .flat_map(shape)
            .collect(),
    })
}

/// The corners of a net, as those of a box. None when it is bent between them.
fn corners(net: &[[f32; 2]]) -> Option<[[f32; 2]; 4]> {
    let side = (net.len() as f32).sqrt().round() as usize;
    if side < 2 || side * side != net.len() {
        return None;
    }
    let [first, right, last, down] = [0, side - 1, net.len() - 1, net.len() - side];
    let corners = [first, right, last, down].map(|index| net[index]);
    let is_even = net.iter().enumerate().all(|(index, point)| {
        let [x, y] = [index % side, index / side].map(|step| step as f32 / (side - 1) as f32);
        [0, 1].into_iter().all(|axis| {
            let [one, two, three, four] = corners.map(|corner| corner[axis]);
            let upper = one + (two - one) * x;
            let lower = four + (three - four) * x;
            (point[axis] - upper - (lower - upper) * y).abs() <= NEAR
        })
    });
    is_even.then_some(corners)
}

/// The outlines of what is seen through a mask, in parts of the slice.
fn shape(mask: Node) -> Vec<Vec<[f32; 2]>> {
    if param(mask, "Enabled") == Some("0") {
        return Vec::new();
    }
    let object = child(mask, "ShapeObject");
    let whole = object
        .and_then(|one| child(one, "Rect"))
        .and_then(|one| rect(&points(one)))
        .map(|one| one.place);
    let Some(whole) = whole.filter(|whole| whole.width > 0.0 && whole.height > 0.0) else {
        return Vec::new();
    };
    let part = |[x, y]: [f32; 2]| {
        let part = [
            (x - whole.left) / whole.width,
            (y - whole.top) / whole.height,
        ];
        part.map(|part| part.clamp(0.0, 1.0))
    };
    let outlines = object.into_iter().flat_map(|one| one.descendants());
    let outlines = outlines.filter(|one| one.has_tag_name("points"));
    let outlines = outlines.map(|one| points(one).into_iter().map(part).collect::<Vec<_>>());
    let mut outlines: Vec<_> = outlines.filter(|line| line.len() >= 3).collect();
    // As Arena makes it the inside is seen. Turned round it is a hole in the whole slice.
    if param(mask, "Invert") == Some("0") && !outlines.is_empty() {
        outlines.insert(0, vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    }
    outlines
}

fn rounded(place: Place, parts: f32) -> Place {
    let round = |side: f32| (side * parts).round() / parts;
    let Place {
        left,
        top,
        width,
        height,
        ..
    } = place;
    Place::from([left, top, width, height].map(round))
}

fn is_near(one: &Place, other: &Place, by: f32) -> bool {
    let sides = |is: &Place| [is.left, is.top, is.left + is.width, is.top + is.height];
    let mut both = sides(one).into_iter().zip(sides(other));
    both.all(|(one, other)| (one - other).abs() <= by)
}

/// The screen that shows people the stage: all that it has is on other screens with a device too, and it
/// is not as large here as it is there. Nobody needs it on.
fn view(screens: &[Screen]) -> Option<usize> {
    let others = |index: usize| {
        let others = screens.iter().enumerate();
        others.filter(move |(other, _)| *other != index)
    };
    let is_view = |(index, screen): &(usize, &Screen)| {
        let others = others(*index).filter(|(_, other)| other.goes_out());
        let others: Vec<&Slice> = others.flat_map(|(_, other)| &other.slices).collect();
        let is_again = |one: &Slice| {
            let mut others = others.iter();
            others.any(|other| is_near(&one.from, &other.from, NEAR))
        };
        let is_same = |one: &Slice| {
            (one.from.width - one.to.width).abs() <= NEAR
                && (one.from.height - one.to.height).abs() <= NEAR
        };
        let slices = &screen.slices;
        !slices.is_empty() && slices.iter().all(|one| is_again(one) && !is_same(one))
    };
    let views = screens.iter().enumerate().filter(is_view);
    let views = views.map(|(index, screen)| {
        let others = others(index).map(|(_, other)| other);
        let has_all = hang(&mut panels(others), screen);
        ((has_all, screen.slices.len()), index)
    });
    // One panel that is on two outputs is no view of a stage with more of them.
    let views = views.filter(|((has_all, slices), _)| *has_all || *slices > 1);
    views.max().map(|(_, index)| index)
}

/// A slice with the same name that shows the same on several screens is one panel, when it is meant to
/// look the same there.
fn panels<'a>(screens: impl IntoIterator<Item = &'a Screen>) -> Vec<Panel> {
    let mut panels: Vec<Panel> = Vec::new();
    for screen in screens.into_iter().filter(|one| one.goes_out()) {
        for slice in &screen.slices {
            let to = To {
                output: screen.name.clone(),
                at: rounded(slice.to, 1.0),
                turn: slice.turn,
            };
            let is_it = |one: &&mut Panel| {
                one.name == slice.name
                    && one.tone == slice.tone
                    && is_near(&one.place, &slice.from, NEAR_BY_NAME)
            };
            if let Some(panel) = panels.iter_mut().find(is_it) {
                panel.to.push(to);
                continue;
            }
            panels.push(Panel {
                name: slice.name.clone(),
                place: slice.from,
                map: None,
                to: vec![to],
                tone: slice.tone,
                shape: slice.shape.clone(),
            });
        }
    }
    panels
}

/// Gives the panels their places from the view, when it has all of them.
fn hang(panels: &mut [Panel], view: &Screen) -> bool {
    let mut places = Vec::new();
    for (index, panel) in panels.iter().enumerate() {
        let alike = view
            .slices
            .iter()
            .filter(|one| is_near(&one.from, &panel.place, NEAR));
        let alike: Vec<&Slice> = alike.collect();
        // Those that show the same get one after the other, and what is too much hangs where the last is.
        let before = panels[..index]
            .iter()
            .filter(|one| is_near(&one.place, &panel.place, NEAR));
        let Some(last) = alike.len().checked_sub(1) else {
            return false;
        };
        places.push(alike[before.count().min(last)].to);
    }
    let first = |side: fn(&Place) -> f32| places.iter().map(side).fold(f32::INFINITY, f32::min);
    let (left, top) = (first(|one| one.left), first(|one| one.top));
    for (panel, place) in panels.iter_mut().zip(&places) {
        panel.map = Some(panel.place);
        let place = Place {
            left: place.left - left,
            top: place.top - top,
            ..*place
        };
        panel.place = rounded(place, 10.0);
    }
    true
}

/// Up to the last panel on the right and below.
fn size(panels: &[Panel]) -> [f32; 2] {
    let right = panels.iter().map(|one| one.place.left + one.place.width);
    let bottom = panels.iter().map(|one| one.place.top + one.place.height);
    [
        right.fold(1.0, f32::max).ceil(),
        bottom.fold(1.0, f32::max).ceil(),
    ]
}

/// None for a screen that shows nothing of the stage.
fn output(screen: &mut Screen, notes: &mut Vec<String>) -> Option<Output> {
    let device = screen.device.as_ref()?;
    let name = &screen.name;
    if !screen.is_on {
        notes.push(format!(
            "výstup „{name}“ bol v Arene vypnutý, nie je prevzatý"
        ));
        return None;
    }
    notes.append(&mut screen.notes);
    if screen.slices.is_empty() {
        notes.push(format!(
            "výstup „{name}“ nič z pódia neukazuje, nie je prevzatý"
        ));
        return None;
    }
    let size = match screen.size {
        Some(size) if !device.is_empty() => size,
        size => {
            if !device.is_empty() {
                notes.push(format!(
                    "výstup „{name}“ išiel cez „{device}“, jeho rozmer v súbore nie je"
                ));
            }
            let size = size.unwrap_or(USUAL);
            // It was at least as large as what somebody laid there, if not on purpose over both edges.
            let reach = |from: fn(&Place) -> [f32; 2], least: u32| {
                let sides = screen.slices.iter().map(|one| from(&rounded(one.to, 1.0)));
                let ends = sides.filter(|[begin, _]| *begin >= -NEAR);
                let ends = ends.map(|[begin, long]| begin + long);
                ends.fold(least as f32, f32::max) as u32
            };
            [
                reach(|to| [to.left, to.width], size[0]),
                reach(|to| [to.top, to.height], size[1]),
            ]
        }
    };
    Some(Output {
        name: name.clone(),
        size,
        overview: false,
        tone: screen.tone,
    })
}

/// Gives a number to each name that was there before.
fn only_once<'a>(names: impl Iterator<Item = &'a mut String>, notes: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for name in names {
        if seen.insert(name.clone()) {
            continue;
        }
        let mut others = (2..).map(|number| format!("{name} {number}"));
        if let Some(new) = others.find(|other| seen.insert(other.clone())) {
            notes.push(format!(
                "„{name}“ je v súbore viackrát, tento sa volá „{new}“"
            ));
            *name = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The corners of a box around (600, 400) that was turned so far with the clock.
    fn turned([width, height]: [f32; 2], degrees: f32) -> [[f32; 2]; 4] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|[a, b]| {
            let (x, y) = (a * width, b * height);
            [600.0 + x * cos - y * sin, 400.0 + x * sin + y * cos]
        })
    }

    #[test]
    fn a_box_is_known_by_the_order_of_its_corners() {
        let [left, right, top, bottom] = [10.0, 50.0, 20.0, 50.0];
        let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
        let all = [10.0, 20.0, 40.0, 30.0];
        for (order, turn, is_mirrored) in [
            ([0, 1, 2, 3], 0.0, false),
            ([1, 2, 3, 0], 90.0, false),
            ([2, 3, 0, 1], 180.0, false),
            ([3, 0, 1, 2], -90.0, false),
            ([1, 0, 3, 2], 0.0, true),
            ([0, 3, 2, 1], -90.0, true),
        ] {
            let found = rect(&order.map(|index| corners[index])).unwrap();
            assert_eq!(found.place, Place::from(all), "{order:?}");
            assert_eq!(
                (found.turn, found.is_mirrored, found.is_even),
                (turn, is_mirrored, true),
                "{order:?}"
            );
        }
        // One without a size was neither turned nor mirrored.
        let point = rect(&[[5.0, 6.0]; 4]).unwrap();
        assert_eq!(point.place, Place::from([5.0, 6.0, 0.0, 0.0]));
        assert_eq!((point.turn, point.is_mirrored), (0.0, false));
        assert!(rect(&corners[..3]).is_none());
    }

    #[test]
    fn an_angle_that_was_meant_to_be_whole_is_whole() {
        for (degrees, whole) in [(0.02, 0.0), (90.02, 90.0), (89.96, 90.0), (-90.03, -90.0)] {
            let found = rect(&turned([1000.0, 500.0], degrees)).unwrap();
            assert_eq!(found.turn, whole, "{degrees}");
        }
        for degrees in [0.1, 89.9, 90.1, 30.0] {
            let found = rect(&turned([1000.0, 500.0], degrees)).unwrap();
            assert!((found.turn - degrees).abs() < 0.01, "{}", found.turn);
        }
    }

    #[test]
    fn a_box_that_leans_or_has_a_corner_elsewhere_is_askew() {
        let is_even = |corners: [[f32; 2]; 4]| rect(&corners).unwrap().is_even;
        let [right, last, down] = [[1000.0, 0.0], [1000.0, 500.0], [0.0, 500.0]];
        // What one corner is beside its place, all four are by a quarter of that beside an even box.
        assert!(is_even([[3.0, 0.0], right, last, down]));
        assert!(!is_even([[4.0, 0.0], right, last, down]));
        assert!(!is_even([
            [0.0, 0.0],
            right,
            [1100.0, 500.0],
            [100.0, 500.0]
        ]));
    }

    #[test]
    fn a_net_has_as_many_rows_as_columns_and_four_corners() {
        let net = [[0.0, 0.0], [10.0, 1.0], [2.0, 5.0], [12.0, 6.0]];
        let [first, right, down, last] = net;
        assert_eq!(corners(&net), Some([first, right, last, down]));
        for points in [0, 1, 5] {
            assert_eq!(corners(&vec![[1.0; 2]; points]), None, "{points}");
        }
    }

    #[test]
    fn places_are_near_when_all_four_sides_are() {
        let one = Place::from([100.0, 50.0, 40.0, 30.0]);
        for (other, is) in [
            ([102.0, 48.0, 40.0, 30.0], true),
            ([103.0, 50.0, 40.0, 30.0], false),
            // Each of them is moved and larger by a little, and its end by too much.
            ([102.0, 50.0, 42.0, 30.0], false),
            ([100.0, 52.0, 40.0, 32.0], false),
        ] {
            assert_eq!(is_near(&one, &Place::from(other), 2.0), is, "{other:?}");
        }
    }

    #[test]
    fn a_name_that_is_there_already_gets_the_next_free_number() {
        let mut names = ["TV", "LED", "TV", "TV 2", "TV"].map(String::from);
        let mut notes = Vec::new();
        only_once(names.iter_mut(), &mut notes);
        assert_eq!(names, ["TV", "LED", "TV 2", "TV 2 2", "TV 3"]);
        assert_eq!(notes.len(), 3);
        assert!(notes[1].contains("„TV 2“ je") && notes[1].contains("volá „TV 2 2“"));
    }
}
