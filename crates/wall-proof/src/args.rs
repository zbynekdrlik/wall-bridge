//! What the program is told.

use std::path::PathBuf;
use std::time::Duration;

pub const USAGE: &str = "\
wall-proof [--film FILE] [--spout SENDER] [--text WORDS --font FILE] [--ndi NAME --library FILE]
           [--card PART_OF_ITS_NAME] [--seconds N] [--stop FILE] [--still FILE.png]

Draws the film over the whole wall, the picture of the Spout sender in the middle screen and the
words in the left one, 60 times a second, and says how long the pictures took. It ends after N
seconds, or when the file of --stop is there. Do not kill it: it could have the sender's lock, and
some senders never get over that (wall-bridge#20).";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub film: Option<PathBuf>,
    pub spout: Option<String>,
    pub text: Option<(String, PathBuf)>,
    /// The name of the source, and the library that sends it.
    pub ndi: Option<(String, PathBuf)>,
    pub card: Option<String>,
    pub time: Duration,
    /// It ends when this file is there.
    pub stop: Option<PathBuf>,
    /// Gets the last picture.
    pub still: Option<PathBuf>,
}

impl Args {
    pub fn read(given: impl IntoIterator<Item = String>) -> Result<Args, String> {
        let mut given = given.into_iter();
        let mut found: [Option<String>; 10] = Default::default();
        const NAMES: [&str; 10] = [
            "--film",
            "--spout",
            "--text",
            "--font",
            "--ndi",
            "--library",
            "--card",
            "--seconds",
            "--stop",
            "--still",
        ];
        while let Some(name) = given.next() {
            let at = NAMES.iter().position(|known| *known == name);
            let at = at.ok_or_else(|| format!("{name} is not known"))?;
            let value = given.next().ok_or_else(|| format!("{name} says nothing"))?;
            found[at] = Some(value);
        }
        let [
            film,
            spout,
            text,
            font,
            ndi,
            library,
            card,
            seconds,
            stop,
            still,
        ] = found;
        let both = |one: Option<String>, other: Option<String>, names: &str| match (one, other) {
            (Some(one), Some(other)) => Ok(Some((one, PathBuf::from(other)))),
            (None, None) => Ok(None),
            _ => Err(format!("{names} belong together")),
        };
        let seconds = seconds.map_or(Ok(60), |text| {
            let number = text.parse::<u64>();
            number.map_err(|_| format!("--seconds {text} is no number"))
        })?;
        Ok(Args {
            film: film.map(PathBuf::from),
            spout,
            text: both(text, font, "--text and --font")?,
            ndi: both(ndi, library, "--ndi and --library")?,
            card,
            time: Duration::from_secs(seconds),
            stop: stop.map(PathBuf::from),
            still: still.map(PathBuf::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(given: &str) -> Result<Args, String> {
        Args::read(given.split_whitespace().map(String::from))
    }

    #[test]
    fn everything_can_be_said_and_nothing_has_to_be() {
        let nothing = read("").unwrap();
        assert_eq!(nothing.time, Duration::from_secs(60));
        assert_eq!(
            (nothing.film, nothing.text, nothing.ndi),
            (None, None, None)
        );
        let all = read(
            "--film a.mov --spout SP --text WORDS --font b.ttf --ndi wall --library n.dll \
             --card RTX --seconds 7 --stop d --still c.png",
        );
        let all = all.unwrap();
        assert_eq!(all.film, Some("a.mov".into()));
        assert_eq!(all.spout.as_deref(), Some("SP"));
        assert_eq!(all.text, Some(("WORDS".into(), "b.ttf".into())));
        assert_eq!(all.ndi, Some(("wall".into(), "n.dll".into())));
        assert_eq!(all.card.as_deref(), Some("RTX"));
        assert_eq!(all.time, Duration::from_secs(7));
        assert_eq!(all.stop, Some("d".into()));
        assert_eq!(all.still, Some("c.png".into()));
    }

    #[test]
    fn what_makes_no_sense_is_told() {
        for (given, why) in [
            ("--films a.mov", "--films is not known"),
            ("--film", "--film says nothing"),
            ("--text A", "--text and --font belong together"),
            ("--library n.dll", "--ndi and --library belong together"),
            ("--seconds long", "--seconds long is no number"),
        ] {
            assert_eq!(read(given), Err(why.to_string()));
        }
    }
}
