//! Compositions as Arena writes them, but with less around.

use wall_arena::{Deck, Slices, deck};
use wall_core::{Element, Layout, Scene};

/// As large as all compositions here.
pub const SIZE: [f32; 2] = [1000.0, 400.0];

pub fn set(name: &str, value: impl std::fmt::Display) -> String {
    format!(r#"<ParamRange name="{name}" default="7" value="{value}"/>"#)
}

pub fn params(all: &[String]) -> String {
    format!("<Params>{}</Params>", all.concat())
}

/// A number that goes from one to another in so many seconds, again and again.
pub fn moving(name: &str, [from, to]: [f32; 2], time: f32) -> String {
    let most = set("Max Distance", 10);
    format!(
        r#"<ParamRange name="{name}" value="{from}"><DurationSource userDuration="{time}"/>
        <PhaseSourceTimeline><Params>{most}</Params></PhaseSourceTimeline><ValueRange name="startStop" min="{from}" max="{to}"/></ParamRange>"#
    )
}

pub fn pass(kind: &str, settings: &[String]) -> String {
    let settings = params(settings);
    format!(r#"<RenderPass type="{kind}">{settings}</RenderPass>"#)
}

/// An effect in the box that Arena puts around most of them, with how much of it is seen.
pub fn effect(kind: &str, share: f32, settings: &[String]) -> String {
    let (pass, share) = (pass(kind, settings), set("Opacity", share));
    format!(r#"<RenderPass type="DryWetEffect"><Params>{share}</Params>{pass}</RenderPass>"#)
}

/// The same, mixed in another way with what was there.
pub fn mixed(kind: &str, mode: &str, share: f32, settings: &[String]) -> String {
    let mixer = format!(
        r#"<ChoosableMixer name="Blend Mode"><RenderPass type="{mode}"/></ChoosableMixer>"#
    );
    let end = "</RenderPass>";
    let effect = effect(kind, share, settings);
    format!("{}{mixer}{end}", effect.strip_suffix(end).unwrap())
}

/// The effect that puts a picture into slices.
pub fn onto(ids: &[&str], scaling: u32) -> String {
    let layers = ids
        .iter()
        .map(|id| format!(r#"<Layer uniqueId="{id}"/>"#))
        .collect::<String>();
    let all = format!("<ParamScreenLayers><Layers>{layers}</Layers></ParamScreenLayers>");
    effect("ScreenLayerTransform", 1.0, &[set("Scaling", scaling), all])
}

pub fn file(path: &str, [width, height]: [u32; 2]) -> String {
    format!(
        r#"<VideoSource type="VideoFormatReaderSource" width="{width}" height="{height}">
        <VideoFormatReaderSource fileName="{path}"/></VideoSource>"#
    )
}

pub fn draws(kind: &str, settings: &[String]) -> String {
    let pass = pass(kind, settings);
    format!(r#"<VideoSource type="GeneratorVideoSource">{pass}</VideoSource>"#)
}

/// Shows a group, `1:` and its number, or a layer, `3:` and its number.
pub fn router(input: &str) -> String {
    let input = params(&[set("Input", input)]);
    format!(
        r#"<VideoSource type="CompositionRouterVideoSource" width="1000" height="400">{input}
        </VideoSource>"#
    )
}

#[derive(Clone)]
pub struct Clip {
    pub at: [usize; 2],
    pub name: &'static str,
    /// As large as its frame is.
    pub size: [f32; 2],
    pub source: String,
    pub effects: Vec<String>,
    pub blend: Option<&'static str>,
    /// What else is set of its picture.
    pub more: Vec<String>,
    pub transport: String,
}

impl Clip {
    /// In this layer and this column.
    pub fn new(at: [usize; 2], name: &'static str, source: String) -> Clip {
        Clip {
            at,
            name,
            size: [200.0, 100.0],
            source,
            effects: Vec::new(),
            blend: None,
            more: Vec::new(),
            transport: String::new(),
        }
    }

    fn written(&self) -> String {
        let [layer, column] = self.at;
        let [width, height] = self.size;
        let mut all = vec![set("Width", width), set("Height", height)];
        all.extend(self.more.clone());
        let (name, all) = (params(&[set("Name", self.name)]), params(&all));
        let blend = self.blend.map(blend).unwrap_or_default();
        let (source, effects) = (&self.source, self.effects.concat());
        format!(
            r#"<Clip layerIndex="{layer}" columnIndex="{column}">{name}
            <Transport>{}</Transport><VideoTrack>{all}{blend}<PrimarySource>{source}</PrimarySource>
            <RenderPass>{effects}</RenderPass></VideoTrack></Clip>"#,
            self.transport
        )
    }
}

fn blend(kind: &str) -> String {
    format!(r#"<ChoosableMixer name="Blend"><RenderPass type="{kind}"/></ChoosableMixer>"#)
}

pub struct Layer {
    pub name: &'static str,
    pub group: Option<usize>,
    pub share: f32,
    pub fade: f32,
    pub blend: Option<&'static str>,
    pub effects: Vec<String>,
    /// What else is set of it, and of its picture.
    pub more: String,
    pub track: Vec<String>,
}

impl Layer {
    pub fn new(name: &'static str, group: Option<usize>) -> Layer {
        Layer {
            name,
            group,
            share: 1.0,
            fade: 1.0,
            blend: None,
            effects: Vec::new(),
            more: String::new(),
            track: Vec::new(),
        }
    }

    fn written(&self) -> String {
        let group = self.group.map(|at| format!(r#"layerGroup="{at}""#));
        let group = group.unwrap_or_default();
        let all = params(&[set("Name", self.name), set("Master", self.share)]);
        let fade = params(&[set("Duration", self.fade)]);
        let blend = self.blend.map(blend).unwrap_or_default();
        let (track, effects) = (params(&self.track), self.effects.concat());
        format!(
            r#"<Layer {group}>{all}{}<ClipTransition>{fade}</ClipTransition>
            <VideoTrack>{track}{blend}<RenderPass>{effects}</RenderPass></VideoTrack></Layer>"#,
            self.more
        )
    }
}

pub fn group(name: &str, share: f32, effects: &[String]) -> String {
    let (all, effects) = (
        params(&[set("Name", name), set("Master", share)]),
        effects.concat(),
    );
    format!("<Group>{all}<VideoTrack><RenderPass>{effects}</RenderPass></VideoTrack></Group>")
}

/// The name of a column, of one group or of all.
pub fn column(at: usize, group: Option<usize>, name: &str) -> String {
    let group = group.map(|at| format!(r#"groupIndex="{at}""#));
    let (group, name) = (group.unwrap_or_default(), params(&[set("Name", name)]));
    format!(r#"<Column columnIndex="{at}" {group}>{name}</Column>"#)
}

pub fn composition(
    groups: &[String],
    layers: &[Layer],
    columns: &[String],
    clips: &[Clip],
) -> String {
    let layers: String = layers.iter().map(Layer::written).collect();
    let clips: String = clips.iter().map(Clip::written).collect();
    let (groups, columns) = (groups.concat(), columns.concat());
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><Composition><CompositionInfo width="1000" height="400">
        <DeckInfo name="Koncert"/><DeckInfo name="Druhý"/></CompositionInfo>{groups}{layers}
        <Deck>{columns}{clips}</Deck><Deck></Deck></Composition>"#
    )
}

pub fn read(text: &str) -> Deck {
    deck(text, 0, &Slices::default(), None).unwrap()
}

/// What these clips of one layer are, each a scene of its own.
pub fn scenes(clips: &[Clip]) -> (Vec<Scene>, Deck) {
    let text = composition(&[], &[Layer::new("Vrstva", None)], &[], clips);
    sorted(read(&text))
}

pub fn sorted(deck: Deck) -> (Vec<Scene>, Deck) {
    let mut all: Vec<Scene> = deck.show.scenes.values().cloned().collect();
    all.sort_by_key(|one| one.order);
    (all, deck)
}

/// The one thing that a clip is.
pub fn element(clip: Clip) -> (Element, Deck) {
    on_stage(clip, &Slices::default(), None)
}

pub fn on_stage(clip: Clip, slices: &Slices, stage: Option<&Layout>) -> (Element, Deck) {
    let text = composition(&[], &[Layer::new("Vrstva", None)], &[], &[clip]);
    let deck = deck(&text, 0, slices, stage).unwrap();
    let scenes: Vec<&Scene> = deck.show.scenes.values().collect();
    let [scene] = scenes[..] else {
        panic!("{scenes:?}");
    };
    let [element] = &scene.elements[..] else {
        panic!("{scene:?}");
    };
    (element.clone(), deck.clone())
}
