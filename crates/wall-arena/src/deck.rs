//! What there is in a composition, as Arena has it: decks with clips, which lie in layers, in groups.
//!
//! All decks have the same layers. A column is what people start at once.

use crate::xml::{child, children, number, param, said};
use roxmltree::Node;
use std::borrow::Cow;

/// An effect that Arena has put into a box of its own, with how much of it is seen.
const BOX: &str = "DryWetEffect";

pub struct Group<'a, 'i> {
    pub name: String,
    /// How much is seen of it: 0 when it is only there for others.
    pub share: f32,
    pub effects: Vec<Effect<'a, 'i>>,
}

pub struct Layer<'a, 'i> {
    pub name: String,
    pub group: Option<usize>,
    pub share: f32,
    /// How long it takes from one clip to the next, in seconds.
    pub fade: f32,
    /// The old clip goes before the new one comes, and both are larger the less they are seen.
    pub swells: bool,
    /// The old clip goes before the new one comes.
    pub by_turns: bool,
    /// Its first clip comes by itself.
    pub begins: bool,
    /// After so many seconds the next clip comes by itself.
    pub every: Option<f32>,
    /// Every clip becomes so large that it fills the composition.
    pub fills: bool,
    /// How it lies on what is under it.
    pub mode: Option<&'a str>,
    /// What is done with all that is in it.
    pub effects: Vec<Effect<'a, 'i>>,
}

pub struct Clip<'a, 'i> {
    pub layer: usize,
    pub column: usize,
    pub name: &'a str,
    /// Its picture, with all that is set there.
    pub track: Node<'a, 'i>,
    /// How its film goes on.
    pub transport: Option<Node<'a, 'i>>,
    /// How it lies on what is under it, when that is not as its layer says.
    pub mode: Option<&'a str>,
    pub effects: Vec<Effect<'a, 'i>>,
}

/// One thing that is done with a picture, in the order of the file.
#[derive(Clone, Copy)]
pub struct Effect<'a, 'i> {
    pub kind: &'a str,
    /// Where its settings are.
    pub node: Node<'a, 'i>,
    /// Where it says how much of it is seen. None when all of it always is.
    pub share: Option<Node<'a, 'i>>,
    /// How it is mixed with what was there when only a part of it is seen. None for the usual way.
    pub mode: Option<&'a str>,
}

/// Arena writes the lines of a text as they are into its file, and a reader of XML makes one line of them.
/// So they are marked before.
pub fn with_lines(text: &str) -> Cow<'_, str> {
    let mut kept = String::new();
    let mut from = 0;
    let mut quote = None;
    let mut is_in_tag = false;
    for (at, byte) in text.bytes().enumerate() {
        match (byte, quote) {
            (b'<', None) => is_in_tag = true,
            (b'>', None) => is_in_tag = false,
            (b'"' | b'\'', None) if is_in_tag => quote = Some(byte),
            (b'\n', Some(_)) => {
                kept.push_str(text[from..at].trim_end_matches('\r'));
                kept.push_str("&#10;");
                from = at + 1;
            }
            (_, Some(end)) if byte == end => quote = None,
            _ => {}
        }
    }
    if from == 0 {
        return text.into();
    }
    kept.push_str(&text[from..]);
    kept.into()
}

/// The names of all decks, in their order.
pub fn names<'a>(composition: Node<'a, '_>) -> Vec<&'a str> {
    let info = child(composition, "CompositionInfo").into_iter();
    let decks = info.flat_map(|info| children(info, "DeckInfo"));
    decks
        .map(|one| one.attribute("name").unwrap_or_default())
        .collect()
}

/// How many points the composition has now. A deck may be from another time.
pub fn size(composition: Node) -> Option<[f32; 2]> {
    let info = child(composition, "CompositionInfo")?;
    let side = |name| info.attribute(name)?.parse::<f32>().ok();
    Some([side("width")?, side("height")?])
}

/// Nothing when nobody sees it, whatever its fader says.
fn share(node: Node) -> f32 {
    let is_off = param(node, "Bypassed") == Some("1");
    let fader = number(node, "Master").unwrap_or(1.0);
    let seen = child(node, "VideoTrack").and_then(|track| number(track, "Opacity"));
    if is_off {
        0.0
    } else {
        fader * seen.unwrap_or(1.0)
    }
}

pub fn groups<'a, 'i>(composition: Node<'a, 'i>) -> Vec<Group<'a, 'i>> {
    let group = |one| Group {
        name: said(one, "Name").unwrap_or_default().into(),
        share: share(one),
        effects: child(one, "VideoTrack").map(effects).unwrap_or_default(),
    };
    children(composition, "Group").map(group).collect()
}

/// From back to front.
pub fn layers<'a, 'i>(composition: Node<'a, 'i>) -> Vec<Layer<'a, 'i>> {
    children(composition, "Layer").map(layer).collect()
}

fn layer<'a, 'i>(one: Node<'a, 'i>) -> Layer<'a, 'i> {
    let track = child(one, "VideoTrack");
    let change = child(one, "ClipTransition");
    let follows = |name| {
        let links = |one: Node| one.attribute("linkId") == Some("/transitionphase");
        let of = |one: Node| one.descendants().any(links);
        let track = track.into_iter();
        let mut settings = track.flat_map(|track| track.descendants());
        settings.any(|one| one.attribute("name") == Some(name) && of(one))
    };
    Layer {
        name: said(one, "Name").unwrap_or_default().into(),
        group: one.attribute("layerGroup").and_then(|at| at.parse().ok()),
        share: share(one),
        fade: change
            .and_then(|one| number(one, "Duration"))
            .unwrap_or(0.0),
        swells: follows("Opacity") && follows("Scale"),
        by_turns: follows("Opacity") && !follows("Scale"),
        begins: param(one, "Trigger first clip on load") == Some("1"),
        every: every(one),
        fills: track.is_some_and(|track| number(track, "Auto Size") == Some(1.0)),
        mode: track.and_then(mode),
        effects: track.map(effects).unwrap_or_default(),
    }
}

fn every(one: Node) -> Option<f32> {
    let goes_on = |one: &Node| one.attribute("name") == Some("AutoPilot");
    let all = children(one, "Params").find(goes_on)?;
    let of = |name| {
        all.children()
            .find(|one| one.attribute("name") == Some(name))
    };
    // Without one it stays.
    of("Target")?;
    of("Seconds")?.attribute("value")?.parse().ok()
}

/// The name that people gave to a column of a group, or else to that of all groups.
pub fn column<'a>(deck: Node<'a, '_>, group: Option<usize>, index: usize) -> Option<&'a str> {
    let at = |one: &Node, name| one.attribute(name).and_then(|at| at.parse::<usize>().ok());
    let named = |group: Option<usize>| {
        let mut columns = children(deck, "Column");
        let is_it =
            |one: &Node| at(one, "columnIndex") == Some(index) && at(one, "groupIndex") == group;
        // For the sign Arena shows its number. A column that nobody gave a name has only that.
        let name = said(columns.find(is_it)?, "Name")?.trim();
        let name = name.strip_suffix('#').unwrap_or(name).trim_end();
        (!name.is_empty() && name != "Column").then_some(name)
    };
    named(group).or_else(|| named(None))
}

/// The effects over all of it that change how it looks.
pub fn over_all<'a, 'i>(composition: Node<'a, 'i>) -> Vec<Effect<'a, 'i>> {
    let all = child(composition, "VideoTrack").map(effects);
    let all = all.into_iter().flatten();
    all.filter(|effect| !["TransformEffect", "ScreenLayerTransform"].contains(&effect.kind))
        .collect()
}

/// Those that show something.
pub fn clips<'a, 'i>(deck: Node<'a, 'i>) -> Vec<Clip<'a, 'i>> {
    children(deck, "Clip").filter_map(clip).collect()
}

fn clip<'a, 'i>(one: Node<'a, 'i>) -> Option<Clip<'a, 'i>> {
    let at = |name| one.attribute(name)?.parse().ok();
    let track = child(one, "VideoTrack")?;
    child(track, "PrimarySource").and_then(|one| child(one, "VideoSource"))?;
    Some(Clip {
        layer: at("layerIndex")?,
        column: at("columnIndex")?,
        name: said(one, "Name").unwrap_or_default().trim(),
        track,
        transport: child(one, "Transport"),
        mode: mode(track),
        effects: effects(track),
    })
}

fn mode<'a>(track: Node<'a, '_>) -> Option<&'a str> {
    let is_it = |one: &Node| one.attribute("name") == Some("Blend");
    let mixer = children(track, "ChoosableMixer").find(is_it)?;
    child(mixer, "RenderPass")?.attribute("type")
}

/// Those that are on.
fn effects<'a, 'i>(track: Node<'a, 'i>) -> Vec<Effect<'a, 'i>> {
    let chain = child(track, "RenderPass").into_iter();
    let all = chain.flat_map(|chain| children(chain, "RenderPass"));
    let is_on = |one: &Node| param(*one, "Bypassed") != Some("1");
    let effect = |one: Node<'a, 'i>| match one.attribute("type")? {
        BOX => {
            let node = child(one, "RenderPass")?;
            Some(Effect {
                kind: node.attribute("type")?,
                node,
                share: Some(one),
                mode: child(one, "ChoosableMixer")
                    .and_then(|mixer| child(mixer, "RenderPass")?.attribute("type"))
                    .filter(|mode| *mode != "Alpha"),
            })
        }
        kind => Some(Effect {
            kind,
            node: one,
            share: None,
            mode: None,
        }),
    };
    all.filter(is_on).filter_map(effect).collect()
}

#[cfg(test)]
mod tests {
    use super::with_lines;

    #[test]
    fn only_the_lines_of_a_setting_are_marked() {
        for stays in [
            "<a b=\"c\"\n d='e'>\n</a>",
            "<a>it's\nhere, \"isn't\nit</a>",
        ] {
            assert_eq!(with_lines(stays), stays);
        }
        assert_eq!(
            with_lines("<a b=\"it's\r\nhere\"\n c='\"\n'/>"),
            "<a b=\"it's&#10;here\"\n c='\"&#10;'/>"
        );
    }
}
