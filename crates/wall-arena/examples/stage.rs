//! Writes a preset of Arena's Advanced Output as the file of a stage: `stage PRESET.xml > stage.toml`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("stage PRESET.xml")?;
    let read = wall_arena::stage(&std::fs::read_to_string(path)?)?;
    for note in read.notes {
        eprintln!("{note}");
    }
    for wrong in read.layout.check() {
        eprintln!("! {wrong}");
    }
    print!("{}", toml::to_string(&read.layout)?);
    Ok(())
}
