//! A folder of scenes with films of its own, for the tests and for looking at the page.

use film_source::Kind;
use film_source::write::{Loop, alike, plain};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

pub const SCENE: &str = r##"
name = "Kázeň"
order = 20
fade = 0.1

[[element]]
name = "film"
file = "red.mov"
place = [0, 0, 2580, 360]
prepared = true

[[element]]
name = "nazov"
text = ""
style = "nadpis"
place = [860, 0, 860, 360]
prepared = true
"##;

const OTHER: &str = r##"
name = "Modrá"
order = 10
fade = 0.1

[[element]]
name = "film"
colour = "#0000ff"
place = [0, 0, 2580, 360]
"##;

const LOOK: &str = r##"
[style.nadpis]
font = "Anton-Regular.ttf"
size = 200
"##;

/// One that writes DXV well: version 8 or later. Ubuntu's is older, see CLAUDE.md.
pub fn ffmpeg() -> PathBuf {
    std::env::var_os("WALL_FFMPEG").map_or("ffmpeg".into(), PathBuf::from)
}

pub fn folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for folder in ["scenes", "media", "fonts"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    for (name, colour) in [("red.mov", 0b11111 << 11), ("green.mov", 0b111111 << 5)] {
        let size = [64, 32];
        let film = Loop {
            size,
            rate: 30,
            pictures: vec![plain(Kind::Bc1, &alike(size, colour)); 2],
        };
        film.save(&dir.path().join("media").join(name)).unwrap();
    }
    let font =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../wall-draw/tests/fonts/Anton-Regular.ttf");
    fs::copy(font, dir.path().join("fonts/Anton-Regular.ttf")).unwrap();
    fs::write(dir.path().join("scenes/kazen.toml"), SCENE).unwrap();
    fs::write(dir.path().join("scenes/modra.toml"), OTHER).unwrap();
    fs::write(dir.path().join("look.toml"), LOOK).unwrap();
    dir
}
