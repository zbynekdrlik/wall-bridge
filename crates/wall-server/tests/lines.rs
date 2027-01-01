//! The lines to Presenter and SongPlayer, with programs of the test at their other ends.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::future::pending;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};
use wall_core::{Said, Words};
use wall_server::lines::{Lines, Pace, Program, follow};

const SOON: Duration = Duration::from_secs(20);
const PACE: Pace = Pace {
    ask: Duration::from_millis(100),
    silence: Duration::from_millis(1000),
    again: Duration::from_millis(100),
};

/// The other end of a line.
struct Other(WebSocketStream<TcpStream>);

impl Other {
    async fn open(listener: &TcpListener) -> Other {
        let (stream, _) = timeout(SOON, listener.accept()).await.unwrap().unwrap();
        Other(accept_async(stream).await.unwrap())
    }

    async fn says(&mut self, message: Value) {
        self.says_text(&message.to_string()).await;
    }

    async fn says_text(&mut self, text: &str) {
        self.0.send(Message::text(text)).await.unwrap();
    }
}

fn listen(program: Program, address: SocketAddr) -> (Arc<Lines>, JoinHandle<()>) {
    let lines = Arc::new(Lines::default());
    let line = follow(program, format!("ws://{address}/x"), lines.clone(), PACE);
    let work = tokio::spawn(async {
        line.await;
    });
    (lines, work)
}

async fn until(lines: &Lines, is: impl FnMut(&Said) -> bool) -> Said {
    let mut said = lines.said.subscribe();
    let found = timeout(SOON, said.wait_for(is)).await;
    found.expect("it never said that").unwrap().clone()
}

async fn until_silent(lines: &Lines, is_silent: bool) {
    let mut silent = lines.silent.subscribe();
    let found = silent.wait_for(|silent| !silent.is_empty() == is_silent);
    timeout(SOON, found).await.expect("it never was").unwrap();
}

async fn listener() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    (listener, address)
}

fn verse(text: &str) -> Value {
    json!({"type": "bible_slide", "output": {
        "mainText": text, "mainReference": "Ján 3:16 (SEB)",
        "secondaryText": "For God", "secondaryReference": "John 3:16 (NIV)",
        "triggeredAt": "2027-01-01T10:00:00Z",
    }})
}

#[tokio::test(flavor = "multi_thread")]
async fn presenter_says_verses_and_the_countdown() {
    let (listener, address) = listener().await;
    let (lines, work) = listen(Program::Presenter, address);
    let mut presenter = Other::open(&listener).await;
    presenter
        .says(json!({"type": "timers", "overview": {
            "countdownToStart": {"state": "running", "secondsRemaining": 65},
            "preachTimer": {"state": "idle", "secondsElapsed": 7},
        }}))
        .await;
    presenter.says(verse("Lebo tak Boh\nmiloval svet")).await;
    let said = until(&lines, |said| !said.get(Words::Verse).is_empty()).await;
    for (which, text) in [
        (Words::Countdown, "01:05"),
        (Words::Verse, "Lebo tak Boh\nmiloval svet"),
        (Words::VersePlace, "Ján 3:16 (SEB)"),
        (Words::VerseEn, "For God"),
        (Words::VersePlaceEn, "John 3:16 (NIV)"),
        (Words::Title, ""),
    ] {
        assert_eq!(said.get(which), text, "{which:?}");
    }
    presenter.says(json!({"type": "bible_cleared"})).await;
    let said = until(&lines, |said| said.get(Words::Verse).is_empty()).await;
    assert_eq!(said.get(Words::VersePlace), "");
    assert_eq!(said.get(Words::Countdown), "01:05");
    work.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn songplayer_says_its_title_and_lines() {
    let (listener, address) = listener().await;
    let (lines, work) = listen(Program::SongPlayer, address);
    let mut songplayer = Other::open(&listener).await;
    let mut state = json!({
        "type": "wall_text", "v": 1, "title": "Way Maker - Sinach", "line": "You are here",
        "next_line": "I worship You", "line_sk": "Si tu", "next_line_sk": "Uctievam Ťa",
    });
    songplayer.says(state.clone()).await;
    let said = until(&lines, |said| !said.get(Words::Title).is_empty()).await;
    for (which, text) in [
        (Words::Title, "Way Maker - Sinach"),
        (Words::Line, "You are here"),
        (Words::NextLine, "I worship You"),
        (Words::LineSk, "Si tu"),
        (Words::NextLineSk, "Uctievam Ťa"),
    ] {
        assert_eq!(said.get(which), text, "{which:?}");
    }
    state["title"] = Value::Null;
    songplayer.says(state).await;
    let said = until(&lines, |said| said.get(Words::Title).is_empty()).await;
    assert_eq!(said.get(Words::Line), "You are here");
    work.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_cannot_be_read_does_no_harm() {
    let (listener, address) = listener().await;
    let (lines, work) = listen(Program::Presenter, address);
    let mut presenter = Other::open(&listener).await;
    presenter.says_text("nothing that").await;
    presenter.says(json!({"type": "bible_slide"})).await;
    presenter
        .says(json!({"type": "something_new", "x": 1}))
        .await;
    presenter.says(verse("Pokoj")).await;
    // On the same line.
    until(&lines, |said| said.get(Words::Verse) == "Pokoj").await;
    work.abort();
}

/// A program that starts again is not yet missed.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_is_silent_only_after_a_while() {
    let (listener, address) = listener().await;
    drop(listener);
    let began = Instant::now();
    let (lines, work) = listen(Program::Presenter, address);
    until_silent(&lines, true).await;
    assert!(began.elapsed() >= PACE.silence, "{:?}", began.elapsed());
    work.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_words_stay_until_the_program_is_back() {
    let (listener, address) = listener().await;
    let (lines, work) = listen(Program::Presenter, address);
    let mut presenter = Other::open(&listener).await;
    presenter.says(verse("Pokoj")).await;
    until(&lines, |said| said.get(Words::Verse) == "Pokoj").await;
    drop((presenter, listener));
    until_silent(&lines, true).await;
    assert_eq!(lines.said.borrow().get(Words::Verse), "Pokoj");

    // The same address, as when a program starts again.
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_reuseaddr(true).unwrap();
    socket.bind(address).unwrap();
    let listener = socket.listen(8).unwrap();
    let mut presenter = Other::open(&listener).await;
    presenter.says(json!({"type": "bible_cleared"})).await;
    until(&lines, |said| said.get(Words::Verse).is_empty()).await;
    until_silent(&lines, false).await;
    work.abort();
}

/// A computer that lost its network closes nothing. One that only has nothing to say answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_line_lives_as_long_as_somebody_answers() {
    let (listener, address) = listener().await;
    let (lines, work) = listen(Program::SongPlayer, address);
    let mut songplayer = Other::open(&listener).await;
    // Reading is what answers.
    let quiet = timeout(PACE.silence * 2, async {
        while let Some(Ok(message)) = songplayer.0.next().await {
            assert!(message.is_ping(), "{message:?}");
        }
    });
    assert!(quiet.await.is_err(), "the line was closed");
    assert!(lines.silent.borrow().is_empty());
    // Now it holds the line and does nothing.
    let dead = tokio::spawn(async move {
        let _songplayer = songplayer;
        pending::<()>().await;
    });
    let mut again = Other::open(&listener).await;
    again
        .says(json!({
            "type": "wall_text", "v": 1, "title": null, "line": "a",
            "next_line": "", "line_sk": "", "next_line_sk": "",
        }))
        .await;
    until(&lines, |said| said.get(Words::Line) == "a").await;
    dead.abort();
    work.abort();
}
