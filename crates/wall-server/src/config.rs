//! What the computer is, and what belongs to it: the file `config.toml` beside the folder of the wall.
//! What people prepare is in the folder itself.

use anyhow::{Context, anyhow};
use rig_service::Machine;
use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use wall_api::PORT;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub port: u16,
    /// A part of the name of the graphics card, where there are more.
    pub card: Option<String>,
    /// The program that makes films into DXV, from version 8 on.
    pub ffmpeg: PathBuf,
    /// Without it nothing is sent.
    pub ndi: Option<Ndi>,
    /// As the whole rig calls it, for dcontroller.
    pub machine: Option<Machine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ndi {
    /// Of the source.
    pub name: String,
    /// The file of the library that sends it.
    pub library: PathBuf,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            port: PORT,
            card: None,
            ffmpeg: "ffmpeg".into(),
            ndi: None,
            machine: None,
        }
    }
}

impl Config {
    /// Without the file everything is as in the default.
    pub fn read(file: &Path) -> anyhow::Result<Config> {
        let name = || file.display().to_string();
        match std::fs::read_to_string(file) {
            // The mistake has its line in it.
            Ok(text) => toml::from_str(&text).map_err(|why| anyhow!("{}: {why}", name())),
            Err(why) if why.kind() == ErrorKind::NotFound => Ok(Config::default()),
            Err(why) => Err(why).with_context(name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Config, String> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        std::fs::write(&file, text).unwrap();
        Config::read(&file).map_err(|why| format!("{why:#}"))
    }

    #[test]
    fn all_that_is_written_is_taken() {
        let config = read(
            r#"
port = 18930
card = "4060"
ffmpeg = 'C:\f\ffmpeg.exe'

[ndi]
name = "wall"
library = 'C:\n\nstack.dll'

[machine]
name = "songs-snv"
addresses = ["10.77.9.26"]
"#,
        );
        let wanted = Config {
            port: 18930,
            card: Some("4060".into()),
            ffmpeg: r"C:\f\ffmpeg.exe".into(),
            ndi: Some(Ndi {
                name: "wall".into(),
                library: r"C:\n\nstack.dll".into(),
            }),
            machine: Some(Machine {
                name: "songs-snv".into(),
                addresses: vec!["10.77.9.26".into()],
            }),
        };
        assert_eq!(config.unwrap(), wanted);
    }

    /// The one that the installer puts there says in remarks how it is without it.
    #[test]
    fn the_file_of_the_installer_says_how_it_is_without_it() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/config.toml");
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(read(&text).unwrap(), Config::default());
        // And what is in the remarks is right.
        let lines = text.lines().map(|line| {
            let key = line.strip_prefix("# ");
            key.filter(|key| key.starts_with('[') || key.contains(" = "))
                .unwrap_or("")
        });
        let all = read(&lines.collect::<Vec<_>>().join("\n")).unwrap();
        assert!(all.ndi.is_some() && all.machine.is_some() && all.card.is_some());
        assert_eq!(all.port, PORT);
    }

    #[test]
    fn a_mistake_is_told_with_its_line() {
        for (text, what) in [
            ("port = 1\nprot = 2", "prot"),
            ("\nport = \"x\"", "line 2"),
            ("[ndi]\nname = \"wall\"", "library"),
        ] {
            let why = read(text).unwrap_err();
            assert!(why.contains(what) && why.contains("config.toml"), "{why}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Config::read(&dir.path().join("none")).unwrap(),
            Config::default()
        );
        // It is a folder.
        assert!(Config::read(dir.path()).is_err());
    }
}
