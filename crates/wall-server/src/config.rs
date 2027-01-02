//! What the computer is, and what belongs to it: the file `config.toml` beside the folder of the wall.
//! What people prepare is in the folder itself.

use anyhow::{Context, anyhow};
use ndi_stream::ports::PORTS;
use rig_service::Machine;
use serde::Deserialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use wall_api::PORT;
use wstack_https::is_public;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub port: u16,
    /// A part of the name of the graphics card, where there are more.
    pub card: Option<String>,
    /// The program that makes films into DXV, from version 8 on.
    pub ffmpeg: PathBuf,
    /// New films leave so much of the disk to the other programs.
    pub keep_free_gb: u32,
    /// Without it nothing is sent.
    pub ndi: Option<Ndi>,
    /// As the whole rig calls it, for dcontroller.
    pub machine: Option<Machine>,
    /// Without it there is only the page on its own port.
    pub tls: Option<Tls>,
    pub arena: Arena,
}

/// Where Resolume Arena has its files, for who makes a show out of a deck.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Arena {
    /// Without it the one that it has in the documents of who runs the program.
    pub folder: Option<PathBuf>,
    /// Films that are not where a composition says are looked for in these folders, each with its whole
    /// path but the letter of its disk. Fonts too, in `Fonts` and `Windows/Fonts`.
    pub films: Vec<PathBuf>,
}

/// The page over HTTPS under its public name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tls {
    pub name: String,
    /// Other programs of the computer may have their pages there too, each under its own name.
    #[serde(default = "https")]
    pub port: u16,
}

fn https() -> u16 {
    443
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ndi {
    /// Of the source.
    pub name: String,
    /// The file of the library that sends it.
    pub library: PathBuf,
    /// Who shows the wall looks for it here again after a restart. No other source of the computer may
    /// have the same one.
    #[serde(default = "own_port")]
    pub port: u16,
    /// The networks where it is not to appear, as nstack wants them: `10.77.7.0/24`.
    pub keep_off: Option<String>,
}

/// wall-songs has 5990 and 5995 on songs-snv, and Arena those from 5961 on.
fn own_port() -> u16 {
    6000
}

impl Ndi {
    /// The name and the port of the source for an output. The first one has them as they are written; each
    /// of the others has its own name behind that, and the next port. Beyond the ports that there are for
    /// this it takes any.
    pub fn source(&self, number: usize, output: &str) -> (String, Option<u16>) {
        if number == 0 {
            return (self.name.clone(), Some(self.port));
        }
        let port = u16::try_from(number).ok();
        let port = port.and_then(|number| self.port.checked_add(number));
        let port = port.filter(|port| PORTS.contains(port));
        (format!("{} {output}", self.name), port)
    }
}

impl Default for Config {
    fn default() -> Config {
        Config {
            port: PORT,
            card: None,
            ffmpeg: "ffmpeg".into(),
            keep_free_gb: 20,
            ndi: None,
            machine: None,
            tls: None,
            arena: Arena::default(),
        }
    }
}

impl Config {
    /// The file in this folder. Without it everything is as in the default.
    pub fn read(root: &Path) -> anyhow::Result<Config> {
        let file = root.join("config.toml");
        let name = || file.display().to_string();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(why) if why.kind() == ErrorKind::NotFound => String::new(),
            Err(why) => return Err(why).with_context(name),
        };
        // The mistake has its line in it.
        let config = toml::from_str(&text).map_err(|why| anyhow!("{}: {why}", name()));
        let mut config: Config = config?;
        config.ffmpeg = within(root, config.ffmpeg);
        if let Some(ndi) = &mut config.ndi {
            // Nobody looks for it anywhere else.
            ndi.library = std::path::absolute(root.join(&ndi.library)).with_context(name)?;
        }
        if let Some(Tls { name: of, port }) = &config.tls {
            if !is_public(of) {
                return Err(anyhow!("tls.name {of:?} is no name of the internet"))
                    .with_context(name);
            }
            if *port == config.port {
                return Err(anyhow!("tls.port: the page has {port} without HTTPS"))
                    .with_context(name);
            }
        }
        Ok(config)
    }
}

/// Where a file is that is written without its whole path. A name alone the system looks for.
fn within(root: &Path, file: PathBuf) -> PathBuf {
    if file.components().count() == 1 {
        return file;
    }
    root.join(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Config, String> {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("config.toml"), text).unwrap();
        Config::read(dir.path()).map_err(|why| format!("{why:#}"))
    }

    #[test]
    fn a_file_is_looked_for_in_the_folder_of_the_program() {
        let root = Path::new(if cfg!(windows) { r"C:\root" } else { "/root" });
        for (file, wanted) in [
            ("ffmpeg", PathBuf::from("ffmpeg")),
            ("ffmpeg/ffmpeg", root.join("ffmpeg/ffmpeg")),
            (root.to_str().unwrap(), root.into()),
        ] {
            assert_eq!(within(root, file.into()), wanted);
        }
    }

    #[test]
    fn all_that_is_written_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"
port = 18930
card = "4060"
ffmpeg = "ffmpeg8"
keep_free_gb = 50

[ndi]
name = "wall"
library = "nstack.dll"
port = 5999
keep_off = "10.77.7.0/24"

[machine]
name = "songs-snv"
addresses = ["10.77.9.26"]

[tls]
name = "wall.example.org"
port = 8443

[arena]
folder = "D:/Arena"
films = ["E:/Bridge SNV"]
"#;
        std::fs::write(dir.path().join("config.toml"), text).unwrap();
        let wanted = Config {
            port: 18930,
            card: Some("4060".into()),
            ffmpeg: "ffmpeg8".into(),
            keep_free_gb: 50,
            ndi: Some(Ndi {
                name: "wall".into(),
                library: dir.path().join("nstack.dll"),
                port: 5999,
                keep_off: Some("10.77.7.0/24".into()),
            }),
            machine: Some(Machine {
                name: "songs-snv".into(),
                addresses: vec!["10.77.9.26".into()],
            }),
            tls: Some(Tls {
                name: "wall.example.org".into(),
                port: 8443,
            }),
            arena: Arena {
                folder: Some("D:/Arena".into()),
                films: vec!["E:/Bridge SNV".into()],
            },
        };
        assert_eq!(Config::read(dir.path()).unwrap(), wanted);
    }

    #[test]
    fn every_output_has_a_source_that_is_found_again() {
        let ndi = Ndi {
            name: "wall-bridge".into(),
            library: "nstack.dll".into(),
            port: 6059,
            keep_off: None,
        };
        // Who shows the wall of the hall knows this one.
        assert_eq!(ndi.source(0, "stena"), ("wall-bridge".into(), Some(6059)));
        let wings = "wall-bridge krídla".to_string();
        assert_eq!(ndi.source(1, "krídla"), (wings.clone(), Some(6060)));
        assert_eq!(ndi.source(2, "krídla"), (wings, None));
    }

    /// The one that the installer puts there says in remarks how it is without it.
    #[test]
    fn the_file_of_the_installer_says_how_it_is_without_it() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/config.toml");
        let text = std::fs::read_to_string(&file).unwrap();
        let config = read(&text).unwrap();
        // That one the installer has brought.
        assert!(config.ffmpeg.ends_with("ffmpeg/ffmpeg.exe"));
        let ffmpeg = config.ffmpeg.clone();
        let usual = Config::default();
        assert_eq!(config, Config { ffmpeg, ..usual });
        // And what is in the remarks is right.
        let lines = text.lines().map(|line| {
            let key = line.strip_prefix("# ");
            key.filter(|key| key.starts_with('[') || key.contains(" = "))
                .unwrap_or("")
        });
        let all = read(&lines.collect::<Vec<_>>().join("\n")).unwrap();
        let ndi = all.ndi.unwrap();
        assert!(ndi.keep_off.is_some() && ndi.port == own_port());
        assert!(all.machine.is_some() && all.card.is_some());
        assert_eq!(all.tls.unwrap().port, https());
        assert_eq!(all.port, PORT);
    }

    #[test]
    fn a_mistake_is_told_with_its_line() {
        for (text, what) in [
            ("port = 1\nprot = 2", "prot"),
            ("\nport = \"x\"", "line 2"),
            ("[ndi]\nname = \"wall\"", "library"),
            ("[tls]\nname = \"10.77.9.26\"", "no name of the internet"),
            ("port = 443\n[tls]\nname = \"a.org\"", "the page has 443"),
        ] {
            let why = read(text).unwrap_err();
            assert!(why.contains(what) && why.contains("config.toml"), "{why}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_the_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::read(dir.path()).unwrap(), Config::default());
        // It is a folder.
        std::fs::create_dir(dir.path().join("config.toml")).unwrap();
        assert!(Config::read(dir.path()).is_err());
    }
}
