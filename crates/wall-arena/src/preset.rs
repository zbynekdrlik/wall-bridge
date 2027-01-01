//! A preset of Arena's Advanced Output as a stage.
//!
//! In Arena a slice is a part of the composition and a place in an output. Where the panels hang it does
//! not know, so people who need to see that make a screen of it for themselves, with the same slices once
//! more at their real places: here such a screen is the view, and the places of the panels come from it.
//! Without one the composition is the stage. The slices of a screen without a device only name places.

use crate::ArenaError;
use roxmltree::{Document, Node};
use std::collections::BTreeSet;
use wall_core::{Layout, Output, Panel, Place, Spot, To};

/// What a slice shows when it shows the composition, and not one of its layers.
const COMPOSITION: &str = "0:1";
/// An SDI card has no size in the file.
const USUAL: [u32; 2] = [1920, 1080];
/// Slices that show the same were laid by hand, so they differ by so many points at most.
const NEAR: f32 = 2.0;

/// The stage of a preset.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub layout: Layout,
    /// What of the preset is not in it, or is not surely as it was. In Slovak, for people.
    pub notes: Vec<String>,
}

struct Screen {
    name: String,
    /// The name of the device, and its size when that is known. None when it has no device.
    device: Option<(String, Option<[u32; 2]>)>,
    slices: Vec<Slice>,
}

#[derive(Clone)]
struct Slice {
    name: String,
    from: Place,
    to: Place,
    brightness: f32,
    shape: Vec<Vec<[f32; 2]>>,
}

/// Reads a file from `Documents/Resolume Arena/Presets/Advanced Output`.
pub fn stage(text: &str) -> Result<Stage, ArenaError> {
    let document = Document::parse(text)?;
    let mut notes = Vec::new();
    let screens = document
        .descendants()
        .filter(|one| one.has_tag_name("Screen"));
    let mut screens: Vec<Screen> = screens.map(|one| screen(one, &mut notes)).collect();
    // Panels call their output by name.
    only_once(screens.iter_mut().map(|one| &mut one.name), &mut notes);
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
        .iter()
        .filter_map(|one| output(one, &mut notes))
        .collect();
    if let Some(view) = view
        && let Some((_, size)) = view.device
    {
        outputs.push(Output {
            name: view.name,
            size: size.unwrap_or(USUAL),
            overview: true,
        });
    }
    let spots = screens.iter().filter(|one| one.device.is_none());
    let spots = spots.flat_map(|one| &one.slices).map(|slice| Spot {
        name: slice.name.clone(),
        place: (!is_placed).then_some(slice.from),
        map: is_placed.then_some(slice.from),
    });
    let mut layout = Layout {
        size: size(&panels),
        outputs,
        panels,
        spots: spots.collect(),
        groups: Default::default(),
    };
    let names = (layout.panels.iter_mut().map(|one| &mut one.name))
        .chain(layout.spots.iter_mut().map(|one| &mut one.name));
    only_once(names, &mut notes);
    Ok(Stage { layout, notes })
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|one| one.has_tag_name(name))
}

/// A setting of a screen or a slice.
fn param<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    let all = node.children().filter(|one| one.has_tag_name("Params"));
    let mut ones = all.flat_map(|all| all.children());
    let one = ones.find(|one| one.attribute("name") == Some(name))?;
    one.attribute("value")
}

fn number(node: Node, name: &str) -> Option<f32> {
    param(node, name)?.parse().ok()
}

fn points(node: Node) -> Vec<[f32; 2]> {
    let side = |one: &Node, name| one.attribute(name)?.parse::<f32>().ok();
    let ones = node.children().filter(|one| one.has_tag_name("v"));
    ones.filter_map(|one| Some([side(&one, "x")?, side(&one, "y")?]))
        .collect()
}

/// The box around the corners, and whether they are a box that stands straight.
fn rect(corners: &[[f32; 2]]) -> Option<(Place, bool)> {
    let &[one, two, three, four] = corners else {
        return None;
    };
    let side = |side: usize| {
        let all = [one, two, three, four].map(|corner| corner[side]);
        let first = all.into_iter().fold(f32::INFINITY, f32::min);
        [first, all.into_iter().fold(f32::NEG_INFINITY, f32::max)]
    };
    let ([left, right], [top, bottom]) = (side(0), side(1));
    let straight = [[left, top], [right, top], [right, bottom], [left, bottom]];
    let is_near = |one: [f32; 2], other: [f32; 2]| {
        (one[0] - other[0]).abs() < 1.0 && (one[1] - other[1]).abs() < 1.0
    };
    let mut both = [one, two, three, four].into_iter().zip(straight);
    let is_straight = both.all(|(one, other)| is_near(one, other));
    Some((
        Place::from([left, top, right - left, bottom - top]),
        is_straight,
    ))
}

fn screen(node: Node, notes: &mut Vec<String>) -> Screen {
    let name = param(node, "Name")
        .or(node.attribute("name"))
        .unwrap_or("výstup");
    let device = child(node, "OutputDevice").and_then(|one| one.first_element_child());
    let device = device.filter(|one| !one.has_tag_name("OutputDeviceVirtual"));
    let device = device.map(|one| {
        let side = |name: &str| {
            let side = number(one, name).or_else(|| one.attribute(name)?.parse().ok());
            side.filter(|side| *side >= 1.0)
                .map(|side| side.round() as u32)
        };
        let size = side("Width")
            .or(side("width"))
            .zip(side("Height").or(side("height")));
        let device = one.attribute("name").unwrap_or_default().to_string();
        (device, size.map(|(width, height)| [width, height]))
    });
    for (setting, usual) in [
        ("Opacity", 1.0),
        ("Brightness", 0.0),
        ("Contrast", 0.0),
        ("Red", 0.0),
        ("Green", 0.0),
        ("Blue", 0.0),
    ] {
        if number(node, setting).is_some_and(|is| (is - usual).abs() > 1e-3) {
            notes.push(format!("výstup „{name}“ mal v Arene zmenené {setting}"));
        }
    }
    let layers = child(node, "layers")
        .into_iter()
        .flat_map(|all| all.children());
    let layers = layers.filter(|one| one.is_element());
    Screen {
        name: name.into(),
        device,
        slices: layers.filter_map(|one| slice(one, name, notes)).collect(),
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
    let (Some((from, is_straight)), Some((to, is_whole))) = (side("InputRect"), side("OutputRect"))
    else {
        note("nemá miesto a nie je prevzatý");
        return None;
    };
    if !(is_straight && is_whole) {
        note("je otočený alebo skosený, prevzatý je rovno");
    }
    if number(node, "Brightness").is_some_and(|is| is > 1e-3) {
        note("mal v Arene väčší jas, prevzatý je bez neho");
    }
    for setting in ["Contrast", "Red", "Green", "Blue"] {
        if number(node, setting).is_some_and(|is| is.abs() > 1e-3) {
            note(&format!("mal v Arene zmenené {setting}"));
        }
    }
    let warp = child(node, "Warper").and_then(|one| child(one, "BezierWarper"));
    if warp
        .and_then(|one| child(one, "vertices"))
        .is_some_and(|one| is_bent(&points(one), &to))
    {
        note("je v Arene ohnutý, prevzatý je rovno");
    }
    Some(Slice {
        name: name.into(),
        from: rounded(from, 10.0),
        to,
        // It goes from -1 to 1 there.
        brightness: (1.0 + number(node, "Brightness").unwrap_or(0.0)).clamp(0.0, 1.0),
        shape: node
            .children()
            .filter(|one| one.has_tag_name("SliceMask"))
            .flat_map(shape)
            .collect(),
    })
}

/// A net that is not as even as the box it is in.
fn is_bent(net: &[[f32; 2]], place: &Place) -> bool {
    let side = (net.len() as f32).sqrt().round() as usize;
    if side < 2 || side * side != net.len() {
        return !net.is_empty();
    }
    net.iter().enumerate().any(|(index, point)| {
        let part = [index % side, index / side].map(|step| step as f32 / (side - 1) as f32);
        let even = [
            place.left + part[0] * place.width,
            place.top + part[1] * place.height,
        ];
        (point[0] - even[0]).abs() > NEAR || (point[1] - even[1]).abs() > NEAR
    })
}

/// The outlines of what is seen through a mask, in parts of the slice.
fn shape(mask: Node) -> Vec<Vec<[f32; 2]>> {
    if param(mask, "Enabled") == Some("0") {
        return Vec::new();
    }
    let object = child(mask, "ShapeObject");
    let whole = object
        .and_then(|one| child(one, "Rect"))
        .and_then(|one| rect(&points(one)));
    let Some((whole, _)) = whole.filter(|(whole, _)| whole.width > 0.0 && whole.height > 0.0)
    else {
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

fn is_near(one: &Place, other: &Place) -> bool {
    let sides = |is: &Place| [is.left, is.top, is.left + is.width, is.top + is.height];
    let mut both = sides(one).into_iter().zip(sides(other));
    both.all(|(one, other)| (one - other).abs() <= NEAR)
}

/// The screen that shows people the stage: all that it has is on other screens with a device too, and it
/// is not as large here as it is there.
fn view(screens: &[Screen]) -> Option<usize> {
    let is_view = |(index, screen): &(usize, &Screen)| {
        let others = screens
            .iter()
            .enumerate()
            .filter(|(other, _)| other != index);
        let others = others.filter(|(_, other)| other.device.is_some());
        let others: Vec<&Slice> = others.flat_map(|(_, other)| &other.slices).collect();
        let is_again = |one: &Slice| others.iter().any(|other| is_near(&one.from, &other.from));
        let is_same = |one: &Slice| {
            (one.from.width - one.to.width).abs() <= NEAR
                && (one.from.height - one.to.height).abs() <= NEAR
        };
        let slices = &screen.slices;
        !slices.is_empty() && slices.iter().all(|one| is_again(one) && !is_same(one))
    };
    let views = screens.iter().enumerate().filter(is_view);
    views
        .max_by_key(|(_, screen)| screen.slices.len())
        .map(|(index, _)| index)
}

/// A slice with the same name that shows the same on several screens is one panel.
fn panels(screens: &[Screen]) -> Vec<Panel> {
    let mut panels: Vec<Panel> = Vec::new();
    for screen in screens.iter().filter(|one| one.device.is_some()) {
        for slice in &screen.slices {
            let to = To {
                output: screen.name.clone(),
                at: rounded(slice.to, 1.0),
            };
            let is_it =
                |one: &&mut Panel| one.name == slice.name && is_near(&one.place, &slice.from);
            if let Some(panel) = panels.iter_mut().find(is_it) {
                panel.to.push(to);
                continue;
            }
            panels.push(Panel {
                name: slice.name.clone(),
                place: slice.from,
                map: None,
                to: vec![to],
                brightness: (slice.brightness * 1000.0).round() / 1000.0,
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
            .filter(|one| is_near(&one.from, &panel.place));
        let alike: Vec<&Slice> = alike.collect();
        // Those that show the same get one after the other, and what is too much hangs where the last is.
        let before = panels[..index]
            .iter()
            .filter(|one| is_near(&one.place, &panel.place));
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

/// None for a screen without a device.
fn output(screen: &Screen, notes: &mut Vec<String>) -> Option<Output> {
    let (device, size) = screen.device.as_ref()?;
    let size = size.unwrap_or_else(|| {
        let name = &screen.name;
        notes.push(format!(
            "výstup „{name}“ išiel cez „{device}“, jeho rozmer v súbore nie je"
        ));
        USUAL
    });
    // A card shows no more than its size, but the slices are what the panels need.
    let reach = |from: fn(&Place) -> f32, least: u32| {
        let ends = screen.slices.iter().map(|one| from(&rounded(one.to, 1.0)));
        ends.fold(least as f32, f32::max) as u32
    };
    Some(Output {
        name: screen.name.clone(),
        size: [
            reach(|to| to.left + to.width, size[0]),
            reach(|to| to.top + to.height, size[1]),
        ],
        overview: false,
    })
}

/// Gives a number to each name that was there before.
fn only_once<'a>(names: impl Iterator<Item = &'a mut String>, notes: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for name in names {
        let old = name.clone();
        let mut number = 2;
        while !seen.insert(name.clone()) {
            *name = format!("{old} {number}");
            number += 1;
        }
        if *name != old {
            notes.push(format!(
                "„{old}“ je v súbore viackrát, tento sa volá „{name}“"
            ));
        }
    }
}
