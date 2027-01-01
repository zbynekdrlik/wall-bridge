//! The lines to the programs that say what is to be read on the wall.
//!
//! Each of them tells everything that is on as soon as a line is open, and then every change. When a
//! line breaks, the wall keeps its words until there is a new one.

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::{Instant, interval, sleep, timeout, timeout_at};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::{Bytes, Message};
use tracing::{debug, info, warn};
use wall_core::{Said, Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Program {
    Presenter,
    SongPlayer,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::Presenter => "Presenter",
            Program::SongPlayer => "SongPlayer",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Program::Presenter => "presenter",
            Program::SongPlayer => "songplayer",
        }
    }

    /// For people.
    pub fn gives(self) -> &'static str {
        match self {
            Program::Presenter => "verše a odpočet",
            Program::SongPlayer => "názov piesne a titulky",
        }
    }

    /// What a message says, one text for each of the words that it is about.
    fn read(self, message: &str) -> serde_json::Result<Vec<(Words, String)>> {
        match self {
            Program::Presenter => serde_json::from_str(message).map(presenter),
            Program::SongPlayer => serde_json::from_str(message).map(songplayer),
        }
    }
}

/// How long is waited for what.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// A program is asked so often whether it is there: SongPlayer says nothing by itself.
    pub ask: Duration,
    /// Without any word, also as an answer. Then the line is dead.
    pub silence: Duration,
    /// Between two attempts to open a line.
    pub again: Duration,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace {
            ask: Duration::from_secs(2),
            silence: Duration::from_secs(5),
            again: Duration::from_secs(2),
        }
    }
}

/// What all programs say, and which of them cannot be heard.
#[derive(Debug, Default)]
pub struct Lines {
    pub said: watch::Sender<Said>,
    /// What is said may be from before the wall was off. Who draws says so when the wall is turned on, and
    /// takes nothing until who listens has thrown that away.
    pub is_old: AtomicBool,
    pub silent: watch::Sender<BTreeSet<Program>>,
}

impl Lines {
    /// All that is said, when who has `said` does not know it yet. Nothing as long as it may be old.
    pub fn news(&self, said: &mut watch::Receiver<Said>) -> Option<Said> {
        let is_old = self.is_old.load(Ordering::Acquire);
        let is_news = !is_old && said.has_changed().unwrap_or(false);
        // Who says it waits only as long as this copy takes.
        is_news.then(|| said.borrow_and_update().clone())
    }
}

/// Listens to a program until it is dropped.
pub async fn follow(
    program: Program,
    address: String,
    lines: Arc<Lines>,
    pace: Pace,
) -> Infallible {
    let mut line = Line {
        program,
        address,
        lines,
        pace,
        heard: Instant::now(),
        is_open: false,
    };
    let mut reasons = Reasons::default();
    loop {
        let Err(why) = line.listen().await;
        if std::mem::take(&mut line.is_open) {
            reasons = Reasons::default();
        }
        if reasons.is_new(&why) {
            warn!(program = program.name(), why, "the line is broken");
        }
        if line.heard.elapsed() >= pace.silence {
            let is_new = |silent: &mut BTreeSet<Program>| silent.insert(program);
            line.lines.silent.send_if_modified(is_new);
        }
        sleep(pace.again).await;
    }
}

/// For a log that does not say the same thing at every attempt.
#[derive(Default)]
struct Reasons(String);

impl Reasons {
    fn is_new(&mut self, why: &str) -> bool {
        let is_new = self.0 != why;
        self.0 = why.into();
        is_new
    }
}

struct Line {
    program: Program,
    address: String,
    lines: Arc<Lines>,
    pace: Pace,
    /// When the program was heard last.
    heard: Instant,
    /// It was open in this attempt.
    is_open: bool,
}

impl Line {
    async fn listen(&mut self) -> Result<Infallible, String> {
        let (program, silence) = (self.program.name(), self.pace.silence);
        let socket = timeout(silence, connect_async(&self.address)).await;
        let socket = socket.map_err(|_| "no answer")?;
        let (mut socket, _) = socket.map_err(|why| why.to_string())?;
        info!(program, "the line is open");
        (self.heard, self.is_open) = (Instant::now(), true);
        let is_there = |silent: &mut BTreeSet<Program>| silent.remove(&self.program);
        self.lines.silent.send_if_modified(is_there);

        let mut asks = interval(self.pace.ask);
        loop {
            let message = tokio::select! {
                message = timeout_at(self.heard + silence, socket.next()) => message,
                _ = asks.tick() => {
                    let asked = socket.send(Message::Ping(Bytes::new())).await;
                    asked.map_err(|why| why.to_string())?;
                    continue;
                }
            };
            let message = message.map_err(|_| "it went silent")?;
            let message = message.ok_or("it closed the line")?;
            let message = message.map_err(|why| why.to_string())?;
            self.heard = Instant::now();
            if let Message::Text(text) = message {
                match self.program.read(&text) {
                    Ok(news) => self.tell(&news),
                    // The next one may be right again.
                    Err(why) => warn!(program, %why, "a message cannot be read"),
                }
            }
        }
    }

    fn tell(&self, news: &[(Words, String)]) {
        let is_new = self.lines.said.send_if_modified(|said| {
            let before = said.clone();
            for (which, text) in news {
                said.set(*which, text);
            }
            *said != before
        });
        if is_new {
            debug!(program = self.program.name(), ?news, "says");
        }
    }
}

/// A message on `/live/ws`.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Presenter {
    Timers {
        overview: Timers,
    },
    BibleSlide {
        output: Slide,
    },
    BibleCleared,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Timers {
    countdown_to_start: Countdown,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Countdown {
    seconds_remaining: i64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Slide {
    main_text: String,
    main_reference: String,
    secondary_text: String,
    secondary_reference: String,
}

fn presenter(message: Presenter) -> Vec<(Words, String)> {
    let slide = match message {
        Presenter::Timers { overview } => {
            let left = overview.countdown_to_start.seconds_remaining;
            return vec![(Words::Countdown, countdown(left))];
        }
        Presenter::BibleSlide { output } => output,
        Presenter::BibleCleared => Slide::default(),
        Presenter::Other => return Vec::new(),
    };
    vec![
        (Words::Verse, slide.main_text),
        (Words::VersePlace, slide.main_reference),
        (Words::VerseEn, slide.secondary_text),
        (Words::VersePlaceEn, slide.secondary_reference),
    ]
}

/// As Presenter itself writes it: nothing any more ten seconds after the end.
fn countdown(left: i64) -> String {
    match left {
        ..-10 => String::new(),
        -10..=0 => "0".into(),
        1..60 => left.to_string(),
        60..3600 => format!("{:02}:{:02}", left / 60, left % 60),
        3600.. => format!("{}h {}m", left / 3600, left % 3600 / 60),
    }
}

/// A message on `/api/v1/wall/text/ws`: all of it, each time.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum SongPlayer {
    WallText {
        /// None when it is not to be seen now.
        title: Option<String>,
        line: String,
        next_line: String,
        line_sk: String,
        next_line_sk: String,
    },
    #[serde(other)]
    Other,
}

fn songplayer(message: SongPlayer) -> Vec<(Words, String)> {
    match message {
        SongPlayer::WallText {
            title,
            line,
            next_line,
            line_sk,
            next_line_sk,
        } => vec![
            (Words::Title, title.unwrap_or_default()),
            (Words::Line, line),
            (Words::NextLine, next_line),
            (Words::LineSk, line_sk),
            (Words::NextLineSk, next_line_sk),
        ],
        SongPlayer::Other => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_reason_is_new_only_once() {
        let mut reasons = Reasons::default();
        let found = ["a", "a", "b", "a"].map(|why| reasons.is_new(why));
        assert_eq!(found, [true, false, true, true]);
    }

    #[test]
    fn words_that_may_be_old_are_no_news() {
        let lines = Lines::default();
        let mut said = lines.said.subscribe();
        // As who draws does it when the wall is turned on.
        said.mark_changed();
        lines.is_old.store(true, Ordering::Release);
        assert_eq!(lines.news(&mut said), None);
        lines.is_old.store(false, Ordering::Release);
        assert_eq!(lines.news(&mut said), Some(Said::default()));
        assert_eq!(lines.news(&mut said), None);
        let verse = |said: &mut Said| said.set(Words::Verse, "POKOJ");
        lines.said.send_modify(verse);
        let news = lines.news(&mut said).unwrap();
        assert_eq!(news.get(Words::Verse), "POKOJ");
    }

    #[test]
    fn a_countdown_is_written_as_presenter_writes_it() {
        for (left, text) in [
            (-11, ""),
            (-10, "0"),
            (0, "0"),
            (1, "1"),
            (59, "59"),
            (60, "01:00"),
            (3599, "59:59"),
            (3600, "1h 0m"),
            (7384, "2h 3m"),
        ] {
            assert_eq!(countdown(left), text, "{left}");
        }
    }
}
