//! The files of a small Resolume Arena, for the tests and for looking at the page.

use std::fs;
use std::path::Path;
use wall_server::config::Arena;

/// As large as the stage of the hall.
const SIZE: [u32; 2] = [2580, 360];

fn set(name: &str, value: impl std::fmt::Display) -> String {
    format!(r#"<ParamRange name="{name}" default="7" value="{value}"/>"#)
}

fn params(all: &[String]) -> String {
    format!("<Params>{}</Params>", all.concat())
}

/// A clip that is as large as the composition, in this layer and this column.
fn clip([layer, column]: [usize; 2], name: &str, source: &str, slices: &[u32]) -> String {
    let [width, height] = SIZE;
    let size = params(&[set("Width", width), set("Height", height)]);
    let onto = slices
        .iter()
        .map(|id| format!(r#"<Layer uniqueId="{id}"/>"#));
    let onto: String = onto.collect();
    let onto = format!(
        r#"<RenderPass type="ScreenLayerTransform"><Params>{}<ParamScreenLayers><Layers>{onto}</Layers>
        </ParamScreenLayers></Params></RenderPass>"#,
        set("Scaling", 1)
    );
    let onto = if slices.is_empty() { "" } else { &onto };
    format!(
        r#"<Clip layerIndex="{layer}" columnIndex="{column}">{}<VideoTrack>{size}
        <PrimarySource>{source}</PrimarySource><RenderPass>{onto}</RenderPass></VideoTrack></Clip>"#,
        params(&[set("Name", name)])
    )
}

fn film(path: &str) -> String {
    let [width, height] = SIZE;
    format!(
        r#"<VideoSource type="VideoFormatReaderSource" width="{width}" height="{height}">
        <VideoFormatReaderSource fileName="{path}"/></VideoSource>"#
    )
}

fn letters(text: &str, font: &str, face: &str) -> String {
    let all = params(&[
        set("Text", text),
        set("Font", font),
        set("Style", face),
        set("Line Width", SIZE[0]),
    ]);
    format!(
        r#"<VideoSource type="GeneratorVideoSource"><RenderPass type="BlockTextGenerator">{all}
        </RenderPass></VideoSource>"#
    )
}

fn composition() -> String {
    let [width, height] = SIZE;
    let column = |at, name| {
        format!(
            r#"<Column columnIndex="{at}">{}</Column>"#,
            params(&[set("Name", name)])
        )
    };
    let layer = |name| {
        let fade = params(&[set("Duration", 0.1)]);
        let (name, share) = (set("Name", name), set("Master", 1));
        format!(
            "<Layer>{}<ClipTransition>{fade}</ClipTransition><VideoTrack/></Layer>",
            params(&[name, share])
        )
    };
    let green = film(r"E:\Filmy\zelená.mov");
    let camera = r#"<VideoSource type="SpoutVideoSource" width="2580" height="360">
        <SpoutInfo serverName="Kamera 1"/></VideoSource>"#;
    let sunday = [
        column(0, "Pieseň"),
        column(1, "Koniec"),
        clip([0, 0], "lúka", &green, &[]),
        clip(
            [1, 0],
            "slová",
            &letters("HALELUJA", "Anton", "Regular"),
            &[],
        ),
        clip([0, 1], "preč", &film(r"E:\Filmy\nie je.mov"), &[]),
        clip([1, 1], "amen", &letters("AMEN", "Nexa", "Heavy"), &[]),
        clip([2, 1], "kamera", camera, &[]),
    ];
    let summer = [
        column(0, "Film"),
        clip([0, 0], "vľavo", &green, &[1]),
        clip([1, 0], "obe", &green, &[1, 2]),
    ];
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><Composition>
        <CompositionInfo width="{width}" height="{height}"><DeckInfo name="Nedeľa"/><DeckInfo name="Leto"/>
        </CompositionInfo>{}<Deck>{}</Deck><Deck>{}</Deck>{}</Composition>"#,
        ["Pozadie", "Text", "Kamera"].map(layer).concat(),
        sunday.concat(),
        summer.concat(),
        // All of it is darker, as in the hall.
        format_args!(
            r#"<VideoTrack><RenderPass><RenderPass type="BrightnessContrast">{}</RenderPass></RenderPass></VideoTrack>"#,
            params(&[set("Contrast", -0.25)])
        ),
    )
}

/// An output with these slices, each a third of the wall.
fn preset(slices: &[u32]) -> String {
    let [width, height] = SIZE;
    let slice = |id: &u32| {
        let (from, to) = ((id - 1) * 860, id * 860);
        let corners = [(from, 0), (to, 0), (to, height), (from, height)];
        let corners = corners.map(|(x, y)| format!(r#"<v x="{x}" y="{y}" />"#));
        let corners = corners.concat();
        format!(
            r#"<Slice uniqueId="{id}"><Params name="Common"><Param name="Name" value="diel {id}" /></Params>
            <Params name="Input"><ParamChoice name="Input Source" value="0:1" /></Params>
            <InputRect orientation="0">{corners}</InputRect>
            <OutputRect orientation="0">{corners}</OutputRect></Slice>"#
        )
    };
    let slices: String = slices.iter().map(slice).collect();
    format!(
        r#"<XmlState name="A"><ScreenSetup name="ScreenSetup">
        <CurrentCompositionTextureSize width="{width}" height="{height}" /><screens>
        <Screen name="LED"><OutputDevice><OutputDeviceCapture name="DeckLink_SDI 8" /></OutputDevice>
        <layers>{slices}</layers></Screen></screens></ScreenSetup></XmlState>"#
    )
}

/// Writes them into this folder. The films and the fonts of its disk `E:` are in a folder of their own.
pub fn arena(folder: &Path) -> Arena {
    let (own, disk) = (folder.join("Resolume Arena"), folder.join("disk"));
    let presets = own.join("Presets/Advanced Output");
    for folder in [
        &own.join("Compositions"),
        &presets,
        &disk.join("Filmy"),
        &disk.join("Fonts"),
    ] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(own.join("Compositions/Koncert.avc"), composition()).unwrap();
    fs::write(own.join("Compositions/Koncert.txt"), "no composition").unwrap();
    for (name, slices) in [
        ("Hala malá", &[1][..]),
        ("Hala", &[1, 2]),
        ("hala veľká", &[1, 2, 3]),
    ] {
        fs::write(presets.join(format!("{name}.xml")), preset(slices)).unwrap();
    }
    fs::write(presets.join("žiadny.xml"), "no preset").unwrap();
    Arena {
        folder: Some(own),
        films: vec![folder.join("iný disk"), disk],
    }
}
