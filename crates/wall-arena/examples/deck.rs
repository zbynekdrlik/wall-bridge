//! Writes a deck of a composition of Arena as the files of a show, without its letters:
//! `deck COMPOSITION.avc`, `deck COMPOSITION.avc NUMBER [PRESET.xml]`.

use wall_arena::{Slices, deck, decks, stage};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut given = std::env::args().skip(1);
    let usage = "deck COMPOSITION.avc [NUMBER [PRESET.xml]]";
    let text = std::fs::read_to_string(given.next().ok_or(usage)?)?;
    let Some(number) = given.next() else {
        for (number, deck) in decks(&text)?.iter().enumerate() {
            println!("{number} {}", deck.name);
        }
        return Ok(());
    };
    let preset = given.next().map(std::fs::read_to_string).transpose()?;
    let slices = preset.as_deref().map(Slices::read).transpose()?;
    let stage = preset.as_deref().map(stage).transpose()?;
    let stage = stage.map(|stage| stage.layout);
    let slices = slices.unwrap_or_default();
    let read = deck(&text, number.parse()?, &slices, stage.as_ref())?;
    for note in &read.notes {
        eprintln!("{note}");
    }
    println!("# {} {:?}", read.name, read.size);
    for layer in &read.show.layers {
        println!("# {layer:?}");
    }
    for (name, letters) in &read.letters {
        println!("# {name}: {letters:?}");
    }
    for (name, path) in &read.films {
        println!("# {name} = {path}");
    }
    for (key, scene) in &read.show.scenes {
        println!("\n# {key}\n{}", toml::to_string(scene)?);
    }
    Ok(())
}
