//! The whole program over the network, on the software card, with films of its own.

mod arena;
mod decks;
mod folder;
#[cfg(unix)]
mod ndi;
mod shows;
mod tools;

use film_source::Kind;
use film_source::write::{Loop, alike, plain};
use folder::{SCENE, folder};
use rcgen::{CertificateParams, KeyPair, date_time_ymd};
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc::{Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{JoinHandle, sleep};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::net::TcpListener as Listener;
use tokio::sync::oneshot;
use wall_server::config::{Config, Ndi, Tls};
use wall_server::{Settings, run};
use wstack_https::{Certificate, Store};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

const SOON: Duration = Duration::from_secs(20);
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const BLACK: [u8; 3] = [0; 3];

/// One program at a time: software cards fall over when several are at work.
struct Server {
    address: SocketAddr,
    stop: oneshot::Sender<()>,
    thread: JoinHandle<anyhow::Result<()>>,
    _one: MutexGuard<'static, ()>,
}

impl Server {
    fn start(folder: &Path) -> Server {
        Server::with(folder, None)
    }

    fn with(folder: &Path, ndi: Option<Ndi>) -> Server {
        Server::of(
            folder,
            Config {
                ndi,
                ..Config::default()
            },
        )
    }

    fn of(folder: &Path, config: Config) -> Server {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let settings = Settings {
            data: folder.into(),
            secrets: folder.join("tls"),
            config: Config {
                ffmpeg: folder::ffmpeg(),
                ..config
            },
            today: || "2027-01-02".parse().unwrap(),
        };
        let (stop, stopped) = oneshot::channel();
        let (tell, told) = channel();
        let thread = std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let listener = Listener::bind("127.0.0.1:0").await.unwrap();
                tell.send(listener.local_addr().unwrap()).unwrap();
                let stopped = async {
                    let _ = stopped.await;
                };
                run(settings, listener, stopped).await
            })
        });
        Server {
            address: told.recv().unwrap(),
            stop,
            thread,
            _one: one,
        }
    }

    fn end(self) {
        self.stop.send(()).unwrap();
        ends(self.thread);
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}/api/v1{path}", self.address)
    }

    /// What the icon beside the clock asks for.
    fn status(&self) -> Value {
        let url = format!("http://{}/api/status", self.address);
        let mut answer = ureq::get(url).call().unwrap();
        answer.body_mut().read_json().unwrap()
    }

    /// Who sends over NDI: the status and what was said.
    fn senders(&self) -> (u16, Value) {
        let agent = ureq::Agent::config_builder().http_status_as_error(false);
        let agent: ureq::Agent = agent.build().into();
        let mut answer = agent.get(self.url("/senders")).call().unwrap();
        let said = answer.body_mut().read_json().unwrap();
        (answer.status().as_u16(), said)
    }

    fn state(&self) -> Value {
        let mut answer = ureq::get(self.url("/state")).call().unwrap();
        answer.body_mut().read_json().unwrap()
    }

    /// The state as soon as it is like this.
    fn until(&self, is: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + SOON;
        loop {
            let state = self.state();
            if is(&state) {
                return state;
            }
            assert!(Instant::now() < end, "it never came: {state}");
            sleep(Duration::from_millis(20));
        }
    }

    fn ask(&self, name: &str, args: Value) -> (u16, Value) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let asked = agent.post(self.url("/command"));
        let mut answer = asked
            .send_json(json!({"name": name, "args": args}))
            .unwrap();
        let said = answer.body_mut().read_json().unwrap();
        (answer.status().as_u16(), said)
    }

    fn done(&self, name: &str, args: Value) {
        let (status, said) = self.ask(name, args);
        assert_eq!(status, 200, "{said}");
    }

    fn choose(&self, day: &str, element: &str, value: &str, was: Option<&str>) {
        let args = json!({
            "day": day, "scene": "kazen", "element": element, "value": value, "was": was,
        });
        self.done("choose", args);
    }

    /// A computer with much to do gives one later.
    fn picture(&self, path: &str) -> Picture {
        let end = Instant::now() + SOON;
        let mut answer = loop {
            match ureq::get(self.url(path)).call() {
                Err(ureq::Error::StatusCode(503)) if Instant::now() < end => {}
                answer => break answer.unwrap(),
            }
        };
        assert_eq!(answer.headers()["content-type"], "image/jpeg");
        Picture::open(answer.body_mut().read_to_vec().unwrap())
    }

    /// The wall, as soon as it has this colour at its left edge.
    fn wall(&self, colour: [u8; 3]) -> Picture {
        self.wall_with(colour, |_| true)
    }

    fn wall_with(&self, colour: [u8; 3], is: impl Fn(&Picture) -> bool) -> Picture {
        let end = Instant::now() + SOON;
        loop {
            let picture = self.picture("/wall.jpg");
            if picture.is(10, 10, colour) && is(&picture) {
                return picture;
            }
            let (found, letters) = (picture.at(10, 10), picture.letters());
            assert!(Instant::now() < end, "{found:?}, {letters} of letters");
            sleep(Duration::from_millis(50));
        }
    }
}

fn ends(thread: JoinHandle<anyhow::Result<()>>) {
    let end = Instant::now() + SOON;
    while !thread.is_finished() {
        assert!(Instant::now() < end, "it does not end");
        sleep(Duration::from_millis(10));
    }
    thread.join().unwrap().unwrap();
}

struct Picture(Vec<u8>);

impl Picture {
    fn open(packed: Vec<u8>) -> Picture {
        let mut decoder = JpegDecoder::new(ZCursor::new(packed));
        let rgb = decoder.decode().unwrap();
        let size = decoder.dimensions().unwrap();
        assert_eq!(size, (1290, 180));
        Picture(rgb)
    }

    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * 1290 + x) * 3;
        [0, 1, 2].map(|channel| self.0[at + channel])
    }

    fn is(&self, x: usize, y: usize, colour: [u8; 3]) -> bool {
        let found = self.at(x, y);
        found.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 12)
    }

    /// So many points of the middle screen are nearly white.
    fn letters(&self) -> usize {
        let points = (0..180).flat_map(|y| (430..860).map(move |x| (x, y)));
        points.filter(|(x, y)| self.is(*x, *y, [255; 3])).count()
    }
}

#[test]
fn what_is_prepared_is_in_the_still_and_on_the_wall_only_when_it_is_asked_for() {
    let dir = folder();
    let server = Server::start(dir.path());
    let state = server.state();
    let keys = state["scenes"].as_array().unwrap().iter();
    let keys: Vec<_> = keys.map(|scene| scene["key"].as_str().unwrap()).collect();
    assert_eq!(keys, ["modra", "kazen"]);
    assert_eq!(state["media"], json!(["green.mov", "red.mov"]));
    assert_eq!(
        (&state["on"], &state["troubles"]),
        (&Value::Null, &json!([]))
    );
    assert_eq!(state["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(state["fonts"], json!(["Anton-Regular.ttf"]));
    // Before the first picture the program says of itself that nothing is drawn yet.
    assert!(server.picture("/wall.jpg").is(600, 90, BLACK));
    let status = server.status();
    assert_eq!(status["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        (&status["health"], &status["problems"]),
        (&json!("ok"), &json!([]))
    );

    // The nearest day that was prepared is the one that counts.
    server.choose("2027-01-03", "nazov", "POKOJ", None);
    server.done("start", json!({"scene": "kazen"}));
    let state = server.until(|state| state["on"]["scene"] == "kazen");
    assert_eq!(
        state["on"],
        json!({"scene": "kazen", "day": "2027-01-03", "isBehind": false})
    );
    assert_eq!(state["coming"], Value::Null);
    sleep(Duration::from_millis(300));
    server.wall_with(RED, |wall| wall.letters() > 1000);

    server.choose("2027-01-03", "film", "green.mov", None);
    server.choose("2027-01-03", "nazov", "", Some("POKOJ"));
    let still = server.picture("/still/2027-01-03/kazen");
    assert!(still.is(10, 10, GREEN) && still.letters() == 0);
    assert!(server.picture("/media/green.mov").is(1280, 170, GREEN));
    // Another day has its own.
    assert!(server.picture("/still/2027-01-02/kazen").is(10, 10, RED));
    sleep(Duration::from_millis(500));
    let wall = server.picture("/wall.jpg");
    assert!(wall.is(10, 10, RED) && wall.letters() > 1000);
    assert_eq!(server.state()["on"]["isBehind"], true);

    server.done("again", json!({}));
    server.wall_with(GREEN, |wall| {
        wall.is(1280, 170, GREEN) && wall.letters() == 0
    });
    assert_eq!(server.state()["on"]["isBehind"], false);
    server.end();
}

#[test]
fn after_a_restart_the_same_scene_is_there_at_once() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.choose("2027-01-10", "film", "green.mov", None);
    server.done("start", json!({"scene": "modra", "day": "2027-01-02"}));
    server.wall(BLUE);
    server.done("start", json!({"scene": "kazen", "day": "2027-01-10"}));
    server.wall(GREEN);
    server.end();
    // It would come slowly if it came as it is written.
    let slow = SCENE.replace("fade = 0.1", "fade = 9.0");
    fs::write(dir.path().join("scenes/kazen.toml"), slow).unwrap();
    let server = Server::start(dir.path());
    let state = server.until(|state| state["on"] != Value::Null);
    assert_eq!(state["on"]["scene"], "kazen");
    assert_eq!(state["on"]["day"], "2027-01-10");
    // The first picture that is not dark has all of it.
    let end = Instant::now() + SOON;
    let first = loop {
        let picture = server.picture("/wall.jpg");
        if !picture.is(10, 10, BLACK) {
            break picture;
        }
        assert!(Instant::now() < end, "it stays dark");
    };
    assert!(first.is(10, 10, GREEN), "{:?}", first.at(10, 10));
    server.end();

    // A scene that is gone leaves the wall dark, and everything else works.
    fs::remove_file(dir.path().join("scenes/kazen.toml")).unwrap();
    let server = Server::start(dir.path());
    assert_eq!(server.state()["on"], Value::Null);
    server.done("start", json!({"scene": "modra"}));
    server.wall(BLUE);
    server.end();
}

/// As dcontroller does it. The time it took is that of the wall.
fn turn(server: &Server, body: &str) -> (u16, Value) {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let asked = agent.put(format!("http://{}/api/state", server.address));
    let mut answer = asked.send(body).unwrap();
    let said = answer.body_mut().read_json().unwrap();
    (answer.status().as_u16(), said)
}

#[test]
fn what_is_off_stays_off_until_it_is_turned_on() {
    const OFF: &str = r#"{"state": "off"}"#;
    const ON: &str = r#"{"state": "on"}"#;
    let dir = folder();
    let server = Server::start(dir.path());
    server.done("start", json!({"scene": "kazen"}));
    server.wall(RED);
    assert_eq!(server.state()["isOff"], false);

    let (status, told) = turn(&server, r#"{"state": "maybe"}"#);
    assert_eq!(status, 400);
    assert!(told["error"].as_str().unwrap().contains("state"), "{told}");

    for _ in 0..2 {
        let (status, told) = turn(&server, OFF);
        assert_eq!((status, &told["state"]), (202, &json!("off")), "{told}");
        assert_eq!(
            (&told["health"], &told["scene"]),
            (&json!("ok"), &json!(null))
        );
    }
    let state = server.state();
    assert_eq!(
        (&state["isOff"], &state["on"]),
        (&json!(true), &json!(null))
    );
    // The last picture is kept for a moment, for all who ask for it.
    let end = Instant::now() + SOON;
    while ureq::get(server.url("/wall.jpg")).call().is_ok() {
        assert!(Instant::now() < end, "there is still a picture");
        sleep(Duration::from_millis(50));
    }
    for (name, args) in [("start", json!({"scene": "modra"})), ("again", json!({}))] {
        let (status, why) = server.ask(name, args);
        assert_eq!((status, &why["error"]["code"]), (409, &json!("off")));
    }
    // What is prepared can be looked at and changed all the time.
    assert!(server.picture("/still/2027-01-03/kazen").is(10, 10, RED));
    server.choose("2027-01-02", "film", "green.mov", None);
    server.end();

    let server = Server::start(dir.path());
    assert_eq!(server.status()["state"], "off");
    assert_eq!(server.state()["isOff"], true);
    for _ in 0..2 {
        let (status, told) = turn(&server, ON);
        assert_eq!((status, &told["state"]), (202, &json!("on")), "{told}");
    }
    // The scene that was there, as it is prepared now.
    let state = server.until(|state| state["on"] != Value::Null);
    assert_eq!(
        (&state["isOff"], &state["on"]["scene"]),
        (&json!(false), &json!("kazen"))
    );
    server.wall(GREEN);
    server.end();
}

/// What the library of the tests can receive: each file is a source, and says what colour it has.
#[cfg(unix)]
fn sources() -> std::path::PathBuf {
    let sources = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sources");
    fs::create_dir_all(&sources).unwrap();
    sources
}

/// A process takes one library and no other one after it.
#[cfg(unix)]
fn library() -> std::path::PathBuf {
    static ONE: std::sync::Once = std::sync::Once::new();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let library = dir.join("ndi.so");
    ONE.call_once(|| {
        // The tests can be many processes, and another one may have it open.
        let new = dir.join(format!("ndi-{}.so", std::process::id()));
        ndi::build(&new, &sources());
        fs::rename(new, &library).unwrap();
    });
    library
}

#[cfg(unix)]
#[test]
fn what_is_drawn_goes_over_the_network_until_it_is_turned_off() {
    let dir = folder();
    let source = dir.path().join("source");
    let ndi = Ndi {
        name: source.display().to_string(),
        library: library(),
        port: 6060,
        keep_off: None,
    };
    let sent = || fs::read_to_string(&source).unwrap_or_default();
    let until = |is: &dyn Fn(&str) -> bool| {
        let end = Instant::now() + SOON;
        while !is(&sent()) {
            assert!(Instant::now() < end, "it never came: {}", sent());
            sleep(Duration::from_millis(20));
        }
    };

    let server = Server::with(dir.path(), Some(ndi));
    server.done("start", json!({"scene": "modra"}));
    // Blue, whole pictures, and that they are sixty a second is said with each.
    until(&|sent| sent.ends_with("2580x360 RGBX 60/1 kind 1 0,0,255\n"));
    assert!(!sent().contains("strange") && !sent().contains("end"));
    for _ in 0..10 {
        assert_eq!(turn(&server, r#"{"state": "off"}"#).1["state"], "off");
        assert!(sent().ends_with("\nend\n"));
        // The library is there for what still works in it.
        sleep(Duration::from_millis(50));
        assert!(sent().ends_with("\nend\n"));
        assert_eq!(turn(&server, r#"{"state": "on"}"#).1["state"], "on");
        until(&|sent| sent.ends_with(" 0,0,255\n"));
    }
    server.end();
    assert_eq!(sent().matches("end\n").count(), 11);
    assert!(sent().ends_with("end\n"));
}

#[cfg(unix)]
#[test]
fn a_camera_in_the_network_is_on_the_wall() {
    let dir = folder();
    // Other tests look into the same folder at the same time.
    let name = format!("KAMERA {} (stred)", std::process::id());
    let camera = sources().join(&name);
    let colour = |[red, green, blue]: [u8; 3]| {
        let new = dir.path().join("colour");
        fs::write(&new, format!("{red} {green} {blue}")).unwrap();
        fs::rename(new, &camera).unwrap();
    };
    let scene = format!(
        "name = \"Kamera\"\nfade = 0.1\n[[element]]\nname = \"kamera\"\nndi = \"{name}\"\n\
         place = [0, 0, 2580, 360]\n"
    );
    fs::write(dir.path().join("scenes/kamera.toml"), scene).unwrap();
    let ndi = Ndi {
        name: dir.path().join("source").display().to_string(),
        library: library(),
        port: 6060,
        keep_off: None,
    };
    let server = Server::with(dir.path(), Some(ndi));
    let troubles = |state: &Value| state["troubles"].to_string();
    // It is not there yet, which is told, and as soon as it is its picture is on the wall.
    server.done("start", json!({"scene": "kamera"}));
    server.until(|state| troubles(state).contains("neposiela obraz"));
    server.wall(BLACK);
    colour(GREEN);
    server.wall(GREEN);
    server.until(|state| !troubles(state).contains("neposiela obraz"));
    colour(RED);
    server.wall(RED);
    let senders = server.senders();
    assert_eq!(senders.0, 200);
    assert!(senders.1.as_array().unwrap().contains(&json!(name)));
    // Another scene and back: the picture is there from the first moment.
    server.done("start", json!({"scene": "modra"}));
    server.wall(BLUE);
    colour(GREEN);
    server.done("start", json!({"scene": "kamera"}));
    server.wall(GREEN);
    // When it goes its last picture stays for a while.
    fs::remove_file(&camera).unwrap();
    server.until(|state| troubles(state).contains("neposiela obraz"));
    server.wall(GREEN);
    server.end();
}

#[test]
fn a_computer_without_the_library_says_that_it_sees_no_cameras() {
    let dir = folder();
    let scene = "name = \"Kamera\"\nfade = 0\n[[element]]\nname = \"kamera\"\n\
        ndi = \"KAMERA (stred)\"\nplace = [0, 0, 2580, 360]\n";
    fs::write(dir.path().join("scenes/kamera.toml"), scene).unwrap();
    let server = Server::start(dir.path());
    let (status, said) = server.senders();
    assert_eq!(
        (status, &said["error"]["code"]),
        (503, &json!("unavailable"))
    );
    assert!(said["error"]["message"].as_str().unwrap().contains("[ndi]"));
    server.done("start", json!({"scene": "kamera"}));
    let state = server.until(|state| state["troubles"].to_string().contains("[ndi]"));
    assert_eq!(state["on"]["scene"], "kamera");
    server.end();
}

/// cam3 shows the last picture that it got until there is a new one.
#[cfg(unix)]
#[test]
fn after_a_restart_nothing_goes_out_before_the_scene_is_there() {
    let dir = folder();
    let source = dir.path().join("source");
    let ndi = || Ndi {
        name: source.display().to_string(),
        library: library(),
        port: 6060,
        keep_off: None,
    };
    let server = Server::with(dir.path(), Some(ndi()));
    server.done("start", json!({"scene": "kazen"}));
    server.wall(RED);
    server.end();
    fs::write(&source, "").unwrap();
    let server = Server::with(dir.path(), Some(ndi()));
    server.wall(RED);
    server.end();
    let sent = fs::read_to_string(&source).unwrap();
    let first = sent.lines().next().unwrap();
    assert!(first.ends_with(" 255,0,0"), "{first}");
}

#[cfg(unix)]
#[test]
fn when_no_picture_goes_out_any_more_the_rig_is_told() {
    let dir = folder();
    let source = dir.path().join("source");
    let ndi = Ndi {
        name: source.display().to_string(),
        library: library(),
        port: 6060,
        keep_off: None,
    };
    let server = Server::with(dir.path(), Some(ndi));
    let until = |health: &str| {
        let end = Instant::now() + SOON;
        loop {
            let status = server.status();
            if status["health"] == health {
                return status;
            }
            assert!(Instant::now() < end, "{status}");
            sleep(Duration::from_millis(50));
        }
    };
    until("ok");
    // The library does not come back from a call.
    let hang = dir.path().join("source.hang");
    fs::write(&hang, "").unwrap();
    let status = until("bad");
    assert_eq!(status["problems"], json!(["obraz sa zastavil"]));
    fs::remove_file(hang).unwrap();
    until("ok");
    server.end();
}

/// So the page shows the photo of the stage as it is behind the panels.
#[test]
fn a_photo_fills_a_place_of_any_shape() {
    let dir = folder();
    let server = Server::start(dir.path());
    let ask = |path: &str| match ureq::get(server.url(path)).call() {
        Ok(mut answer) => {
            let packed = answer.body_mut().read_to_vec().unwrap();
            let mut decoder = JpegDecoder::new(ZCursor::new(packed));
            let rgb = decoder.decode().unwrap();
            Ok((decoder.dimensions().unwrap(), rgb))
        }
        Err(ureq::Error::StatusCode(code)) => Err(code),
        Err(why) => panic!("{why}"),
    };
    for size in [(300, 400), (700, 20)] {
        let (width, height) = size;
        let (is, rgb) = ask(&format!("/fitted/{width}/{height}/green.mov")).unwrap();
        // As large as the page needs it, in this shape.
        let beside = (is.0 * height).abs_diff(is.1 * width);
        assert!(beside <= width + height, "{is:?} {size:?}");
        // Nothing of the place is left dark at the edges.
        let is_green = |rgb: &[u8]| rgb[0] < 12 && rgb[1] > 243 && rgb[2] < 12;
        assert!(rgb.chunks(3).all(is_green), "{size:?}");
    }
    for (path, code) in [
        ("/fitted/300/0/green.mov", 400),
        ("/fitted/0/300/green.mov", 400),
        ("/fitted/300/400/none.mov", 404),
    ] {
        assert_eq!(ask(path).unwrap_err(), code, "{path}");
    }
    server.end();
}

#[test]
fn a_film_and_a_font_that_come_later_are_taken_when_the_scene_is_asked_for_again() {
    let dir = folder();
    let files = ["media/red.mov", "fonts/Anton-Regular.ttf"].map(|file| {
        let path = dir.path().join(file);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        (path, bytes)
    });
    let server = Server::start(dir.path());
    server.choose("2027-01-02", "nazov", "AMEN", None);
    server.done("start", json!({"scene": "kazen"}));
    server.until(|state| state["troubles"].as_array().unwrap().len() == 2);
    for (path, bytes) in files {
        fs::write(path, bytes).unwrap();
    }
    server.done("again", json!({}));
    server.wall_with(RED, |wall| wall.letters() > 1000);
    server.until(|state| state["troubles"] == json!([]));
    server.end();
}

#[test]
fn a_film_that_is_damaged_further_on_is_told_and_stays_where_it_was() {
    let dir = folder();
    let path = dir.path().join("media/red.mov");
    let mut bytes = fs::read(&path).unwrap();
    // Each picture begins with the name of its kind.
    let mut begins = (0..bytes.len()).filter(|at| bytes[*at..].starts_with(b"1TXD"));
    let second = begins.nth(1).unwrap();
    bytes[second] = b'X';
    fs::write(path, bytes).unwrap();
    let server = Server::start(dir.path());
    server.done("start", json!({"scene": "kazen"}));
    let state = server.until(|state| state["troubles"] != json!([]));
    assert_eq!(state["troubles"][0]["place"], "film");
    server.wall(RED);
    server.end();
}

/// Nobody can choose a film that is not there, but it can be taken away afterwards.
fn missing_film(dir: &Path) {
    let day = "[kazen]\nfilm = \"nie.mov\"\n";
    fs::write(dir.join("days/2027-01-02.toml"), day).unwrap();
}

/// The film may still be on its way into the folder. A browser would keep what it got for a day.
#[test]
fn only_a_still_that_has_everything_is_kept_by_the_browser() {
    let dir = folder();
    let server = Server::start(dir.path());
    let kept = || {
        let still = ureq::get(server.url("/still/2027-01-02/kazen")).call();
        let headers = still.unwrap().into_parts().0.headers;
        headers["cache-control"].to_str().unwrap().to_owned()
    };
    assert!(kept().contains("max-age=86400"), "{}", kept());
    missing_film(dir.path());
    server.until(|state| state["days"]["2027-01-02"]["kazen"]["film"] == "nie.mov");
    assert_eq!(kept(), "no-store");
    server.end();
}

#[test]
fn what_cannot_be_done_says_why() {
    let dir = folder();
    let server = Server::start(dir.path());
    let code = |(status, said): (u16, Value)| {
        assert_eq!(said["ok"], false);
        let error = &said["error"];
        let text = |field: &str| error[field].as_str().unwrap().to_owned();
        (status, text("code"), text("message"))
    };
    let (status, why, text) = code(server.ask("start", json!({"scene": "nic"})));
    assert_eq!((status, &*why), (404, "not_found"));
    assert!(text.contains("nic"), "{text}");
    let (status, why, _) = code(server.ask("again", json!({})));
    assert_eq!((status, &*why), (404, "not_found"));

    server.choose("2027-01-03", "nazov", "PRVÝ", None);
    let late = json!({
        "day": "2027-01-03", "scene": "kazen", "element": "nazov", "value": "DRUHÝ", "was": null,
    });
    let (status, why, text) = code(server.ask("choose", late));
    assert_eq!((status, &*why), (409, "changed"));
    assert!(text.contains("PRVÝ"), "{text}");
    let strange = json!({
        "day": "2027-01-03", "scene": "modra", "element": "film", "value": "red.mov", "was": null,
    });
    let (status, why, _) = code(server.ask("choose", strange));
    assert_eq!((status, &*why), (404, "not_found"));
    let (status, why, _) = code(server.ask("explode", json!({})));
    assert_eq!((status, &*why), (400, "bad_request"));
    let was = server.state()["look"]["style"]["nadpis"].clone();
    let mut to = was.clone();
    to["size"] = json!(1e39);
    let endless = json!({"styles": {"nadpis": {"to": to, "was": was}}});
    let (status, why, _) = code(server.ask("change", endless));
    assert_eq!((status, &*why), (400, "bad_request"));
    let still = ureq::get(server.url("/still/2027-01-03/nic")).call();
    assert!(
        matches!(still, Err(ureq::Error::StatusCode(404))),
        "{still:?}"
    );
    server.end();
}

#[test]
fn a_style_is_changed_for_every_scene_and_waits_for_the_wall() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.choose("2027-01-02", "nazov", "AMEN", None);
    server.done("start", json!({"scene": "kazen"}));
    server.until(|state| state["on"]["isBehind"] == false);
    server.wall_with(RED, |wall| wall.letters() > 1000);
    sleep(Duration::from_millis(300));
    let large = server.picture("/wall.jpg").letters();
    let was = server.state()["look"]["style"]["nadpis"].clone();
    let mut to = was.clone();
    to["size"] = json!(60.0);
    server.done(
        "change",
        json!({"styles": {"nadpis": {"to": to, "was": was}}}),
    );
    let state = server.state();
    assert_eq!(state["look"]["style"]["nadpis"]["size"], 60.0);
    assert_eq!(state["on"]["isBehind"], true);
    let still = server.picture("/still/2027-01-02/kazen").letters();
    assert!(still * 4 < large, "{still} {large}");
    assert!(server.picture("/wall.jpg").letters() * 10 > large * 9);
    server.done("again", json!({}));
    server.until(|state| state["on"]["isBehind"] == false);
    server.wall_with(RED, |wall| (1..large / 4).contains(&wall.letters()));
    server.end();
}

#[test]
fn a_scene_is_drawn_before_it_is_saved_and_started_after_that() {
    let dir = folder();
    let server = Server::start(dir.path());
    let look = server.state()["look"].clone();
    let mut scene = json!({
        "name": "Krst",
        "element": [{"name": "farba", "colour": "#00ff00", "place": [0, 0, 860, 360]}],
    });
    let draw = |scene: &Value, look: &Value| {
        let draft = json!({"scene": scene, "look": look});
        let mut drawn = ureq::post(server.url("/draft")).send_json(draft).unwrap();
        assert_eq!(drawn.headers()["cache-control"], "no-store");
        Picture::open(drawn.body_mut().read_to_vec().unwrap())
    };
    let before = server.state();
    let drawn = draw(&scene, &look);
    assert!(drawn.is(200, 90, GREEN) && drawn.is(600, 90, [0; 3]));
    // Also on a stage that is not saved.
    let mut stage = before["stage"].clone();
    stage["panel"][0]["place"] = json!([0, 180, 860, 180]);
    let on = |stage: &Value| json!({"scene": scene, "look": look, "stage": stage});
    let draft = ureq::post(server.url("/draft")).send_json(on(&stage));
    let drawn = Picture::open(draft.unwrap().body_mut().read_to_vec().unwrap());
    assert!(drawn.is(200, 20, [0; 3]) && drawn.is(200, 140, GREEN));
    stage["size"] = json!([0, 360]);
    let refused = ureq::post(server.url("/draft"))
        .config()
        .http_status_as_error(false)
        .build()
        .send_json(on(&stage));
    assert_eq!(refused.unwrap().status(), 422);
    scene["element"][0]["place"] = json!([860, 0, 860, 360]);
    assert!(draw(&scene, &look).is(600, 90, GREEN));
    assert_eq!(server.state(), before);

    let change = json!({"scenes": {"krst": {"to": scene}}});
    server.done("change", change.clone());
    let state = server.state();
    let krst = state["scenes"].as_array().unwrap();
    let krst = krst.iter().find(|one| one["key"] == "krst").unwrap();
    assert_eq!(krst["scene"]["name"], "Krst");
    server.done("start", json!({"scene": "krst"}));
    server.wall_with(BLACK, |wall| wall.is(600, 90, GREEN));
    // It is changed while it is on the wall.
    let was = krst["scene"].clone();
    let mut to = was.clone();
    to["element"][0]["colour"] = json!("#ff0000");
    server.done(
        "change",
        json!({"scenes": {"krst": {"to": &to, "was": &was}}}),
    );
    server.until(|state| state["on"]["isBehind"] == true);
    server.done("again", json!({}));
    server.wall_with(BLACK, |wall| wall.is(600, 90, RED));
    let away = |was: &Value| json!({"scenes": {"krst": {"was": was}}});
    let (status, said) = server.ask("change", away(&was));
    assert_eq!((status, &said["error"]["code"]), (409, &json!("changed")));
    // With other outputs or after a restart the wall would be dark.
    let (status, said) = server.ask("change", away(&to));
    assert_eq!((status, &said["error"]["code"]), (422, &json!("unfit")));
    let why = said["error"]["message"].as_str().unwrap();
    assert!(why.contains("Krst") && why.contains("na stene"), "{why}");
    server.done("start", json!({"scene": "modra"}));
    server.until(|state| state["on"]["scene"] == "modra");
    server.done("change", away(&to));
    server.end();
}

#[test]
fn a_change_is_told_to_who_listens_and_nothing_else_is() {
    let dir = folder();
    let server = Server::start(dir.path());
    let url = format!("ws://{}/api/v1/ws", server.address);
    let (mut socket, _) = tungstenite::connect(url).unwrap();
    let (tell, told) = channel();
    // Who does not read is hung up on, so this happens all the time.
    std::thread::spawn(move || {
        while let Ok(message) = socket.read() {
            if message.is_text() {
                let text = message.to_text().unwrap();
                let message: Value = serde_json::from_str(text).unwrap();
                // The numbers of the last ten seconds come by themselves.
                if message["type"] != "alive" && message["set"]["output"].is_null() {
                    let _ = tell.send(message);
                }
            }
        }
    });
    let next = || told.recv_timeout(SOON).unwrap();
    let first = next();
    let rev = first["state"]["rev"].as_u64().unwrap();
    // The folder is looked at all the time. Only a change is told, here one by hand.
    sleep(Duration::from_secs(3));
    assert!(told.try_recv().is_err());
    fs::write(dir.path().join("scenes/nova.toml"), "name = \"Nová\"\n").unwrap();
    let change = next();
    assert_eq!(change["type"], "change");
    let set = change["set"].as_object().unwrap();
    assert_eq!(set.keys().collect::<Vec<_>>(), ["scenes"]);
    assert_eq!(set["scenes"][2]["key"], "nova");
    // At most the numbers came between them.
    let next_rev = change["rev"].as_u64().unwrap();
    assert!((rev + 1..=rev + 2).contains(&next_rev), "{rev} {next_rev}");
    // A film that is not there is told with its element.
    missing_film(dir.path());
    assert_eq!(
        next()["set"]["days"]["2027-01-02"]["kazen"]["film"],
        "nie.mov"
    );
    server.done("start", json!({"scene": "kazen"}));
    let state = server.until(|state| state["troubles"] != json!([]));
    assert_eq!(state["troubles"][0]["place"], "film");
    let status = server.status();
    assert_eq!(status["health"], "warn");
    assert!(
        status["problems"][0]
            .as_str()
            .unwrap()
            .starts_with("film: ")
    );
    server.end();
}

/// The system holds a small message back while the one before it is not confirmed, and a browser confirms
/// late when it has nothing to say: 40 ms on Linux (#71).
#[test]
fn that_something_is_done_is_told_right_after_the_change() {
    let dir = folder();
    let server = Server::start(dir.path());
    let url = format!("ws://{}/api/v1/ws", server.address);
    let (mut socket, _) = tungstenite::connect(url).unwrap();
    let mut was = None;
    let mut gaps = Vec::new();
    for id in 0..20 {
        let value = format!("Text {id}");
        let args = json!({
            "day": "2027-01-03", "scene": "kazen", "element": "nazov", "value": value, "was": was,
        });
        let command =
            json!({"type": "command", "id": id.to_string(), "name": "choose", "args": args});
        socket.send(command.to_string().into()).unwrap();
        let mut before = Instant::now();
        loop {
            let message = socket.read().unwrap();
            let now = Instant::now();
            if !message.is_text() {
                continue;
            }
            let message: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
            if message["type"] == "result" {
                assert_eq!(message["ok"], true, "{message}");
                gaps.push(now - before);
                break;
            }
            before = now;
        }
        was = Some(value);
    }
    gaps.sort_unstable();
    assert!(gaps[10] < Duration::from_millis(20), "{gaps:?}");
    server.end();
}

#[test]
fn the_numbers_of_ten_seconds_are_told() {
    let dir = folder();
    let server = Server::start(dir.path());
    let output = server.until(|state| state["output"]["pictures"] != 0)["output"].clone();
    let number = |field: &str| output[field].as_f64().unwrap();
    let all = number("pictures") + number("missed");
    assert!((590.0..=630.0).contains(&all), "{output}");
    assert!(
        number("p99Ms") > 0.0 && number("memoryMb") > 10.0,
        "{output}"
    );
    server.end();
}

#[test]
fn it_ends_when_the_same_computer_asks_for_it() {
    let dir = folder();
    let server = Server::start(dir.path());
    ureq::post(server.url("/stop")).send_empty().unwrap();
    ends(server.thread);
}

/// The number of the answer when somebody opens the page under this name, and which page asks.
fn answer(server: &Server, ask: &str, host: &str, page: Option<&str>) -> u16 {
    let stream = TcpStream::connect(server.address).unwrap();
    answer_over(stream, ask, host, page)
}

fn answer_over(mut stream: impl Read + Write, ask: &str, host: &str, page: Option<&str>) -> u16 {
    let origin = page.map_or(String::new(), |page| format!("Origin: {page}\r\n"));
    write!(
        stream,
        "{ask} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Content-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line.split(' ').nth(1).unwrap().parse().unwrap()
}

const PUBLIC: &str = "wbridgesnv.newlevel.media";

/// Over its public name the page comes through a tunnel, which ends on the same computer.
#[test]
fn under_its_public_name_there_is_only_what_the_page_needs() {
    let dir = folder();
    let server = Server::start(dir.path());
    let from = |page: &str| answer(&server, "GET /api/v1/ws", PUBLIC, Some(page));
    assert_eq!(from("https://wbridgesnv.newlevel.media"), 101);
    assert_eq!(from("https://example.com"), 403);
    assert_eq!(answer(&server, "GET /show/sala/", PUBLIC, None), 200);
    for host in [
        PUBLIC,
        "wbridgesnv.newlevel.media:443",
        "example.com",
        "lan.com",
    ] {
        for ask in ["POST /mcp", "GET /mcp", "POST /api/v1/stop"] {
            assert_eq!(answer(&server, ask, host, None), 404, "{ask} {host}");
        }
    }
    for host in [
        "songs-snv.lan:8930",
        "songs-snv",
        "SONGS-SNV.local",
        "10.77.9.26:8930",
        "[::1]:8930",
    ] {
        assert_ne!(answer(&server, "POST /mcp", host, None), 404, "{host}");
    }
    server.end();
}

/// In the hall it comes without the tunnel. The certificate is one of the test and is there before the
/// start, so nobody is asked for one.
#[test]
fn the_page_is_there_over_https_under_its_public_name() {
    // Another one than the domain that the door knows by itself.
    const PUBLIC: &str = "wall.example.org";
    let dir = folder();
    let mut wanted = CertificateParams::new([PUBLIC.to_string()]).unwrap();
    wanted.not_after = date_time_ymd(2090, 1, 1);
    let key = KeyPair::generate().unwrap();
    let made = wanted.self_signed(&key).unwrap();
    let whole = format!("{}{}", made.pem(), key.serialize_pem());
    Store::new(&dir.path().join("tls"))
        .keep_certificate(&Certificate::read(whole, PUBLIC).unwrap())
        .unwrap();
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let tls = Some(Tls {
        name: PUBLIC.into(),
        port,
    });
    let config = Config {
        tls,
        ..Config::default()
    };
    let server = Server::of(dir.path(), config);
    let end = Instant::now() + SOON;
    // The first of January 2090.
    while server.status()["https"]
        != json!({"name": PUBLIC, "until": 3_786_912_000_u64, "error": null})
    {
        assert!(Instant::now() < end, "{}", server.status());
        sleep(Duration::from_millis(50));
    }

    let mut trusted = RootCertStore::empty();
    trusted.add(made.der().clone()).unwrap();
    #[allow(deprecated)] // ring, as in the program
    let provider = rustls::crypto::ring::default_provider();
    let browser = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(trusted)
        .with_no_client_auth();
    let browser = Arc::new(browser);
    let answer = |ask: &str, page: Option<&str>| {
        let name = ServerName::try_from(PUBLIC).unwrap();
        let session = ClientConnection::new(browser.clone(), name).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        answer_over(StreamOwned::new(session, stream), ask, PUBLIC, page)
    };
    assert_eq!(answer("GET /show/sala/", None), 200);
    let ours = format!("https://{PUBLIC}");
    assert_eq!(answer("GET /api/v1/ws", Some(&ours)), 101);
    assert_eq!(answer("GET /api/v1/ws", Some("https://example.com")), 403);
    for ask in ["POST /mcp", "POST /api/v1/stop"] {
        assert_eq!(answer(ask, None), 404, "{ask}");
    }
    server.end();
}

#[test]
fn the_page_and_the_description_of_the_api_are_there() {
    let dir = folder();
    let server = Server::start(dir.path());
    let page = ureq::get(format!("http://{}/", server.address)).call();
    let page = page.unwrap().body_mut().read_to_string().unwrap();
    assert!(page.contains("<html"), "{page}");

    let about = ureq::get(server.url("/openapi.json")).call();
    let about: Value = about.unwrap().body_mut().read_json().unwrap();
    let info = &about["info"];
    assert_eq!(info["title"], "wall-bridge");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["description"].as_str().unwrap().contains("LED"));
    // Who prepares a scene with it has to know what an element can be.
    let element = &about["components"]["schemas"]["Element"]["properties"];
    for field in ["file", "text", "live", "words", "place"] {
        assert!(element[field].is_object(), "{field}: {element}");
    }
    server.end();
}

#[test]
fn a_film_comes_over_the_network() {
    let dir = folder();
    // A part may be larger than what axum takes without being told.
    let film = Loop {
        size: [1920, 1080],
        rate: 30,
        pictures: vec![plain(Kind::Bc1, &alike([1920, 1080], 0)); 5],
    };
    let path = dir.path().join("big.mov");
    film.save(&path).unwrap();
    let bytes = fs::read(path).unwrap();
    let half = bytes.len() / 2;
    assert!(half > 2 << 20, "{half}");
    let server = Server::start(dir.path());
    let put = |name: &str, from: usize, part: &[u8]| {
        let path = format!("/media/{name}/{from}/{}", bytes.len());
        match ureq::put(server.url(&path)).send(part) {
            Ok(_) => 200,
            Err(ureq::Error::StatusCode(code)) => code,
            Err(why) => panic!("{why}"),
        }
    };
    assert_eq!(put("nova.mov", half, &bytes[half..]), 409);
    assert_eq!(put("a%3Ab.mov", 0, &bytes[..half]), 400);
    assert_eq!(put("nova.mov", 0, &bytes[..half]), 200);
    let state = server.until(|state| state["arriving"] != json!([]));
    assert_eq!(state["arriving"][0]["file"], "nova.mov");
    assert_eq!(put("nova.mov", half, &bytes[half..]), 200);
    let all = json!(["green.mov", "nova.mov", "red.mov"]);
    server.until(|state| state["media"] == all && state["arriving"] == json!([]));
    server.end();
}

/// Who calls first. A wall that never calls fails the test and does not hold it.
fn called(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let end = Instant::now() + SOON;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                // On Windows it has this from the listener.
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(why) if why.kind() == ErrorKind::WouldBlock => {
                assert!(Instant::now() < end, "nobody has called");
                sleep(Duration::from_millis(20));
            }
            Err(why) => panic!("{why}"),
        }
    }
}

/// Presenter of the test. It says what it is given, and it is there until nobody can give it more.
fn presenter(stream: TcpStream) -> Sender<Value> {
    let (say, to_say) = channel::<Value>();
    std::thread::spawn(move || {
        let mut socket = tungstenite::accept(stream).unwrap();
        let wait = Some(Duration::from_millis(20));
        socket.get_ref().set_read_timeout(wait).unwrap();
        loop {
            match to_say.try_recv() {
                Ok(message) => {
                    let message = tungstenite::Message::text(message.to_string());
                    socket.send(message).unwrap();
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return,
            }
            // It answers when it is asked whether it is there.
            let _ = socket.read();
        }
    });
    say
}

fn verse(text: &str) -> Value {
    json!({"type": "bible_slide", "output": {
        "mainText": text, "mainReference": "", "secondaryText": "", "secondaryReference": "",
    }})
}

/// With the scene `modlitba`, which has the verse of Presenter at this address.
fn folder_with_a_verse(presenter: SocketAddr) -> TempDir {
    let dir = folder();
    let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
    write(
        "sources.toml",
        &format!("presenter = \"ws://{presenter}/live/ws\"\n"),
    );
    let scene = SCENE.replace("text = \"\"", "words = \"verse\"");
    let scene = scene.replacen("prepared = true\n\n", "\n", 1);
    write(
        "scenes/modlitba.toml",
        scene.strip_suffix("prepared = true\n").unwrap(),
    );
    dir
}

/// Presenter tells only what is on. While the wall was off nobody heard that the verse went.
#[test]
fn a_verse_from_before_it_was_turned_off_does_not_come_back() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dir = folder_with_a_verse(listener.local_addr().unwrap());
    let server = Server::start(dir.path());
    let before = presenter(called(&listener));
    before.send(verse("POKOJ")).unwrap();
    server.done("start", json!({"scene": "modlitba"}));
    server.wall_with(RED, |wall| wall.letters() > 1000);
    turn(&server, r#"{"state": "off"}"#);
    drop(before);
    // Whoever asks gets the last picture of the wall for 0.4 seconds, and in that one the verse is.
    sleep(Duration::from_millis(500));
    turn(&server, r#"{"state": "on"}"#);
    let _now = presenter(called(&listener));
    server.wall(RED);
    for _ in 0..20 {
        sleep(Duration::from_millis(100));
        assert_eq!(server.picture("/wall.jpg").letters(), 0);
    }
    server.end();
}

#[test]
fn a_verse_of_presenter_is_on_the_wall_until_it_goes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let dir = folder_with_a_verse(address);
    let server = Server::start(dir.path());
    let presenter = presenter(called(&listener));
    let says = |message: Value| presenter.send(message).unwrap();
    says(verse("POKOJ"));
    server.done("start", json!({"scene": "modlitba"}));
    server.wall_with(RED, |wall| wall.letters() > 1000);
    assert_eq!(server.state()["troubles"], json!([]));
    says(json!({"type": "bible_cleared"}));
    server.wall_with(RED, |wall| wall.letters() == 0);
    says(verse("AMEN"));
    server.wall_with(RED, |wall| wall.letters() > 1000);

    // Presenter ends: its verse stays, and the page says what is wrong.
    drop((presenter, listener));
    let state = server.until(|state| state["troubles"] != json!([]));
    assert_eq!(state["troubles"][0]["place"], "Presenter");
    server.wall_with(RED, |wall| wall.letters() > 1000);
    server.end();
}

const CLIP: &str = r#"
name = "Klip"
fade = 0.1

[[element]]
name = "klip"
live = "songplayer"
place = [0, 0, 2580, 360]

[[element]]
name = "iný"
live = "nikto"
place = [0, 0, 100, 100]
"#;

/// A wall with that scene on it, before anybody sends.
fn clip(dir: &Path) -> Server {
    fs::write(dir.join("scenes/klip.toml"), CLIP).unwrap();
    let sources = "[pictures]\nsongplayer = \"wall-test\"\n";
    fs::write(dir.join("sources.toml"), sources).unwrap();
    let server = Server::start(dir);
    server.done("start", json!({"scene": "klip"}));
    let state = server.until(|state| state["troubles"].as_array().unwrap().len() == 2);
    let troubles = [&state["troubles"][0], &state["troubles"][1]];
    assert_eq!(troubles.map(|one| &one["place"]), ["klip", "iný"]);
    let what = troubles.map(|one| one["what"].as_str().unwrap());
    assert!(what[0].contains("wall-test"), "{}", what[0]);
    assert!(what[1].contains("sources.toml"), "{}", what[1]);
    assert!(server.picture("/wall.jpg").is(10, 10, BLACK));
    server
}

#[test]
fn a_program_that_does_not_send_its_picture_is_told() {
    let dir = folder();
    clip(dir.path()).end();
}

/// The one that every Windows has.
#[cfg(windows)]
fn software_card() -> spout_out::windows::Win32::Graphics::Direct3D11::ID3D11Device {
    use spout_out::windows::Win32::Foundation::HMODULE;
    use spout_out::windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
    use spout_out::windows::Win32::Graphics::Direct3D11::{
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
    };
    let (kind, flags) = (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT);
    let (none, version) = (HMODULE::default(), D3D11_SDK_VERSION);
    let mut card = None;
    let to = Some(&raw mut card);
    // SAFETY: `card` lives as long as the call.
    unsafe { D3D11CreateDevice(None, kind, none, flags, None, version, to, None, None) }.unwrap();
    card.unwrap()
}

/// On Windows with its software card (CI windows-latest).
#[cfg(windows)]
#[test]
fn a_spout_sender_is_on_the_wall_and_its_end_is_told() {
    let dir = folder();
    let server = clip(dir.path());
    let troubles =
        |count| server.until(|state| state["troubles"].as_array().unwrap().len() == count);
    let [width, height] = [640, 360];
    let mut program = spout_out::Sender::on(&software_card(), "wall-test").unwrap();
    let picture = spout_out::Picture {
        width,
        height,
        stride: width as usize * 4,
        rgba: &[[200, 200, 200, 255]; 640 * 360].concat(),
    };
    program.send(picture).unwrap();
    server.wall([200; 3]);
    troubles(1);
    drop(program);
    troubles(2);
    server.wall([200; 3]);
    server.end();
}

/// Two panels far from each other, each with an output of its own.
#[cfg(unix)]
fn two_panels() -> Value {
    json!({
        "size": [2580, 360],
        "output": [{"name": "ľavá", "size": [400, 100]}, {"name": "pravá", "size": [300, 200]}],
        "panel": [
            {"name": "vľavo", "place": [0, 0, 800, 200], "to": [{"output": "ľavá", "at": [0, 0, 400, 100]}]},
            {"name": "vpravo", "place": [2280, 160, 300, 200], "to": [{"output": "pravá", "at": [0, 0, 300, 200]}]},
        ],
    })
}

#[cfg(unix)]
#[test]
fn every_output_of_a_stage_goes_out_on_its_own_and_the_page_sees_all_of_it() {
    let dir = folder();
    let source = dir.path().join("source");
    let ndi = Ndi {
        name: source.display().to_string(),
        library: library(),
        port: 6059,
        keep_off: None,
    };
    let server = Server::with(dir.path(), Some(ndi));
    let until = |output: &str, line: &str| {
        let source = dir.path().join(format!("source{output}"));
        let end = Instant::now() + SOON;
        loop {
            let sent = fs::read_to_string(&source).unwrap_or_default();
            if sent.ends_with(line) {
                break;
            }
            let last = sent.lines().last();
            assert!(Instant::now() < end, "{output}: {last:?} and not {line:?}");
            sleep(Duration::from_millis(20));
        }
    };
    server.done("start", json!({"scene": "kazen"}));
    until("", "2580x360 RGBX 60/1 kind 1 255,0,0\n");

    // The scene goes on, on another stage.
    let hall = server.state()["stage"].clone();
    server.done("stage", json!({"to": two_panels(), "was": hall}));
    until("", "400x100 RGBX 60/1 kind 1 255,0,0\n");
    until(" pravá", "300x200 RGBX 60/1 kind 1 255,0,0\n");
    let all = server.wall_with(RED, |wall| wall.is(1289, 179, RED));
    // People see each panel where it hangs, and nothing between them.
    assert!(all.is(395, 95, RED) && all.is(1145, 85, RED));
    for (x, y) in [(405, 10), (10, 105), (700, 90), (1200, 75), (1135, 120)] {
        assert!(all.is(x, y, BLACK), "{x} {y}: {:?}", all.at(x, y));
    }
    let still = server.picture("/still/2027-01-02/modra");
    assert!(still.is(10, 10, BLUE) && still.is(700, 90, BLACK));

    // A panel is moved under it, and nothing is opened anew for that.
    let mut moved = two_panels();
    moved["panel"][0]["place"][0] = json!(1000);
    let was = server.state()["stage"].clone();
    server.done("stage", json!({"to": moved, "was": was}));
    server.wall_with(BLACK, |wall| {
        wall.is(510, 10, RED) && wall.is(10, 10, BLACK)
    });
    let sent = fs::read_to_string(&source).unwrap();
    assert_eq!(sent.matches("end\n").count(), 1);

    // A panel that has another name shows what it showed, and the scene knows its name too.
    let was = moved.clone();
    moved["panel"][0]["name"] = json!("krídlo");
    let state = server.state();
    let named = |state: &Value| {
        let scenes = state["scenes"].as_array().unwrap();
        let kazen = scenes.iter().find(|one| one["key"] == "kazen").unwrap();
        kazen["scene"].clone()
    };
    let mut scene = named(&state);
    let before = scene.clone();
    scene["element"][0]["on"] = json!(["vľavo"]);
    server.done(
        "change",
        json!({"scenes": {"kazen": {"to": scene, "was": before}}}),
    );
    server.done("again", json!({}));
    server.wall_with(BLACK, |wall| {
        wall.is(510, 10, RED) && wall.is(1289, 179, BLACK)
    });
    server.done(
        "stage",
        json!({"to": moved, "was": was, "renamed": {"krídlo": "vľavo"}}),
    );
    let state = server.state();
    assert_eq!(named(&state)["element"][0]["on"], json!(["krídlo"]));
    assert_eq!(state["on"]["isBehind"], false);
    server.wall_with(BLACK, |wall| {
        wall.is(510, 10, RED) && wall.is(1289, 179, BLACK)
    });
    sleep(Duration::from_millis(500));
    assert!(server.picture("/wall.jpg").is(510, 10, RED));

    // What was seen before is not there any more, and what cannot be is refused.
    let late = server.ask("stage", json!({"to": two_panels(), "was": hall}));
    assert_eq!((late.0, &late.1["error"]["code"]), (409, &json!("changed")));
    let mut beside = moved.clone();
    beside["panel"][0]["to"][0]["at"][0] = json!(400);
    let (status, said) = server.ask("stage", json!({"to": beside, "was": moved}));
    assert_eq!((status, &said["error"]["code"]), (422, &json!("unfit")));
    let why = "panel „krídlo“ je celý mimo výstupu „ľavá“";
    assert_eq!(said["error"]["message"], why);
    server.end();

    // It is there again after a restart.
    fs::write(&source, "").unwrap();
    let server = Server::start(dir.path());
    assert_eq!(server.state()["stage"]["panel"][0]["place"][0], 1000.0);
    server.wall_with(BLACK, |wall| wall.is(510, 10, RED));
    server.end();
}

#[test]
fn a_stage_can_be_changed_while_the_wall_is_off() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.done("start", json!({"scene": "modra"}));
    server.wall(BLUE);
    server.done("turn", json!({"on": false}));
    let was = server.state()["stage"].clone();
    let mut to = was.clone();
    to["panel"][0]["place"] = json!([0, 0, 100, 100]);
    to["panel"][0]["to"][0]["at"] = json!([0, 0, 100, 100]);
    server.done("stage", json!({"to": to, "was": was}));
    server.until(|state| state["isOff"] == true);
    server.done("turn", json!({"on": true}));
    // The one before is kept for a moment for who asks.
    server.wall_with(BLUE, |wall| {
        wall.is(40, 40, BLUE) && wall.is(60, 60, BLACK) && wall.is(440, 60, BLUE)
    });
    server.end();
}

#[test]
fn every_panel_shows_which_one_it_is_until_a_scene_comes() {
    let dir = folder();
    let server = Server::start(dir.path());
    // The colour beside the name, on each of the three.
    let shades = |wall: &Picture| [15, 445, 875].map(|x| wall.at(x, 15));
    let is_pattern = |wall: &Picture| {
        let [left, middle, right] = shades(wall);
        let edges = [0, 430, 860].map(|x| wall.at(x, 50));
        edges.iter().all(|edge| edge.iter().all(|one| *one > 150))
            && left != middle
            && middle != right
            && wall.letters() > 300
    };
    let until = |is: &dyn Fn(&Picture) -> bool| {
        let end = Instant::now() + SOON;
        while !is(&server.picture("/wall.jpg")) {
            assert!(Instant::now() < end, "it never was there");
            sleep(Duration::from_millis(50));
        }
    };
    // With nothing on the wall before it, and then over a scene.
    for before in [None, Some("modra")] {
        if let Some(scene) = before {
            server.done("start", json!({"scene": scene}));
            server.until(|state| state["on"]["scene"] == scene);
        }
        server.done("test", json!({"on": true}));
        server.until(|state| state["isTest"] == true);
        until(&is_pattern);
        assert_eq!(server.state()["on"]["scene"], json!(before));
        // It is right also after a panel was moved.
        let was = server.state()["stage"].clone();
        let mut to = was.clone();
        to["panel"][0]["name"] = json!(format!("{}+", was["panel"][0]["name"].as_str().unwrap()));
        server.done("stage", json!({"to": to, "was": was}));
        assert_eq!(server.state()["isTest"], true);
        until(&is_pattern);
        server.done("test", json!({"on": false}));
        server.until(|state| state["isTest"] == false);
        let colour = if before.is_some() { BLUE } else { BLACK };
        server.wall_with(colour, |wall| {
            wall.is(430, 50, colour) && wall.is(640, 90, colour)
        });
    }
    server.done("test", json!({"on": true}));
    server.until(|state| state["isTest"] == true);
    server.done("start", json!({"scene": "modra"}));
    server.until(|state| state["isTest"] == false && state["on"]["scene"] == "modra");
    server.wall(BLUE);

    server.done("turn", json!({"on": false}));
    let (status, said) = server.ask("test", json!({"on": true}));
    assert_eq!((status, &said["error"]["code"]), (409, &json!("off")));
    server.end();
}

/// A scene of one colour over a part of the wall, in a layer.
fn coloured(layer: &str, name: &str, colour: &str, place: [u32; 4]) -> String {
    format!(
        "name = \"{name}\"\nlayer = \"{layer}\"\nfade = 0.1\n\
         [[element]]\nname = \"plocha\"\ncolour = \"{colour}\"\nplace = {place:?}\n"
    )
}

/// The left screen is green with the names, the right one red with the logos.
fn folder_with_layers() -> TempDir {
    let dir = folder();
    let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
    write(
        "show.toml",
        "[[layer]]\nkey = \"mena\"\nname = \"Mená\"\n[[layer]]\nkey = \"loga\"\nname = \"Logá\"\n",
    );
    let [left, right] = [[0, 0, 860, 360], [1720, 0, 860, 360]];
    write(
        "scenes/oksana.toml",
        &coloured("mena", "OKSANA", "#00ff00", left),
    );
    write(
        "scenes/tarzus.toml",
        &coloured("mena", "TARZUS", "#ff0000", left),
    );
    write(
        "scenes/logo.toml",
        &coloured("loga", "Logo", "#ff0000", right),
    );
    dir
}

/// What is on the left, in the middle and on the right, as soon as it is so.
fn until_it_is(server: &Server, colours: [[u8; 3]; 3]) {
    server.wall_with(colours[0], |wall| {
        wall.is(640, 90, colours[1]) && wall.is(1280, 90, colours[2])
    });
}

#[test]
fn every_layer_has_a_scene_of_its_own_and_a_fader() {
    let dir = folder_with_layers();
    let server = Server::start(dir.path());
    let empty = |key: &str, name: &str| json!({"key": key, "name": name, "on": null, "coming": null, "share": 1.0, "faded": {}});
    let layers = json!([empty("", ""), empty("mena", "Mená"), empty("loga", "Logá")]);
    assert_eq!(server.state()["layers"], layers);
    // All at once, as a key of the Stream Deck does it: none waits for another one.
    for scene in ["modra", "oksana", "logo"] {
        server.done("start", json!({"scene": scene}));
    }
    until_it_is(&server, [GREEN, BLUE, RED]);
    let on = |state: &Value| [0, 1, 2].map(|at| state["layers"][at]["on"]["scene"].clone());
    let state = server.state();
    assert_eq!(on(&state), ["modra", "oksana", "logo"]);
    assert_eq!(state["on"], state["layers"][0]["on"]);
    // Another name takes the place of the first, and nothing else moves.
    server.done("start", json!({"scene": "tarzus"}));
    until_it_is(&server, [RED, BLUE, RED]);
    assert_eq!(on(&server.state()), ["modra", "tarzus", "logo"]);

    server.done("fade", json!({"layer": "loga", "to": 0.0}));
    until_it_is(&server, [RED, BLUE, BLUE]);
    assert_eq!(server.state()["layers"][2]["share"], 0.0);
    server.done(
        "fade",
        json!({"layer": "mena", "element": "plocha", "to": 0.0, "time": 0.2}),
    );
    until_it_is(&server, [BLUE, BLUE, BLUE]);
    assert_eq!(server.state()["layers"][1]["faded"], json!({"plocha": 0.0}));
    // That of an element is gone with the next scene, also when that is the same.
    server.done("start", json!({"scene": "tarzus"}));
    until_it_is(&server, [RED, BLUE, BLUE]);
    assert_eq!(server.state()["layers"][1]["faded"], json!({}));

    server.done("clear", json!({"layer": "mena"}));
    until_it_is(&server, [BLUE, BLUE, BLUE]);
    assert_eq!(
        on(&server.state()),
        [json!("modra"), json!(null), json!("logo")]
    );
    server.done("clear", json!({"time": 0.0}));
    until_it_is(&server, [BLACK, BLACK, BLACK]);
    server.done("fade", json!({"layer": "loga", "to": 1.0}));
    until_it_is(&server, [BLACK, BLACK, RED]);

    for (name, args, wanted) in [
        ("fade", json!({"layer": "nie", "to": 1.0}), 404),
        ("clear", json!({"layer": "nie"}), 404),
        (
            "fade",
            json!({"layer": "loga", "element": "nie", "to": 1.0}),
            404,
        ),
        (
            "fade",
            json!({"layer": "mena", "element": "plocha", "to": 1.0}),
            404,
        ),
        ("fade", json!({"layer": "loga", "to": 1.5}), 400),
        (
            "fade",
            json!({"layer": "loga", "to": 1.0, "time": -1.0}),
            400,
        ),
        ("clear", json!({"layer": "loga", "time": 61.0}), 400),
    ] {
        let (status, said) = server.ask(name, args);
        assert_eq!(status, wanted, "{said}");
    }
    server.done("turn", json!({"on": false}));
    for (name, args) in [("fade", json!({"to": 1.0})), ("clear", json!({}))] {
        let (status, said) = server.ask(name, args);
        assert_eq!((status, &said["error"]["code"]), (409, &json!("off")));
    }
    server.end();
}

#[test]
fn after_a_restart_every_layer_is_as_it_was() {
    let dir = folder_with_layers();
    let server = Server::start(dir.path());
    for scene in ["modra", "oksana", "logo"] {
        server.done("start", json!({"scene": scene}));
    }
    until_it_is(&server, [GREEN, BLUE, RED]);
    server.done("clear", json!({"layer": "mena"}));
    server.done("fade", json!({"layer": "loga", "to": 0.0}));
    until_it_is(&server, [BLUE, BLUE, BLUE]);
    // A fader goes to the disk a moment later.
    let end = Instant::now() + SOON;
    let now = || fs::read_to_string(dir.path().join("now.toml")).unwrap();
    while !now().contains("share = 0.0") {
        assert!(Instant::now() < end, "{}", now());
        sleep(Duration::from_millis(50));
    }
    server.end();
    let server = Server::start(dir.path());
    let state = server.until(|state| {
        state["layers"][2]["on"]["scene"] == "logo" && state["on"]["scene"] == "modra"
    });
    assert_eq!(state["layers"][1]["on"], Value::Null);
    until_it_is(&server, [BLUE, BLUE, BLUE]);
    assert_eq!(server.state()["layers"][2]["share"], 0.0);
    // The same when it is only turned off and on.
    server.done("turn", json!({"on": false}));
    server.until(|state| state["layers"][0]["on"] == Value::Null);
    server.done("turn", json!({"on": true}));
    server.until(|state| state["layers"][2]["on"]["scene"] == "logo");
    until_it_is(&server, [BLUE, BLUE, BLUE]);
    server.done("fade", json!({"layer": "loga", "to": 1.0}));
    until_it_is(&server, [BLUE, BLUE, RED]);
    server.end();
}

#[test]
fn a_scene_goes_to_its_new_layer_and_a_layer_in_use_stays() {
    let dir = folder_with_layers();
    let server = Server::start(dir.path());
    for scene in ["modra", "oksana"] {
        server.done("start", json!({"scene": scene}));
    }
    until_it_is(&server, [GREEN, BLUE, BLUE]);
    let state = server.state();
    let scenes = state["scenes"].as_array().unwrap();
    let was = scenes.iter().find(|one| one["key"] == "oksana").unwrap()["scene"].clone();
    let mut to = was.clone();
    to["layer"] = json!("loga");
    let scenes = json!({"oksana": {"to": to, "was": was}});
    server.done("change", json!({"scenes": scenes}));
    server.until(|state| state["layers"][1]["on"]["isBehind"] == true);
    server.done("again", json!({}));
    let state = server.until(|state| state["layers"][2]["on"]["scene"] == "oksana");
    assert_eq!(state["layers"][2]["on"]["isBehind"], false);
    server.until(|state| state["layers"][1]["on"] == Value::Null);
    until_it_is(&server, [GREEN, BLUE, BLUE]);

    let [names, logos] =
        [("mena", "Mená"), ("loga", "Logá")].map(|(key, name)| json!({"key": key, "name": name}));
    let all = json!([names, logos]);
    let without = |to: Value| json!({"layers": {"to": to, "was": all}});
    let (status, said) = server.ask("change", without(json!([names])));
    assert_eq!(status, 422, "{said}");
    let why = said["error"]["message"].as_str().unwrap();
    assert!(why.contains("Logá"), "{why}");
    // The other one is free. Its scenes are under all then, which is told.
    let (status, said) = server.ask("change", without(json!([logos])));
    assert_eq!(status, 422, "{said}");
    fs::remove_file(dir.path().join("scenes/tarzus.toml")).unwrap();
    server.until(|state| state["scenes"].as_array().unwrap().len() == 4);
    server.done("change", without(json!([logos])));
    let state = server.state();
    assert_eq!(state["layers"].as_array().unwrap().len(), 2);
    assert_eq!(state["layers"][1]["on"]["scene"], "oksana");
    until_it_is(&server, [GREEN, BLUE, BLUE]);

    // One that is made while others are on the wall has a place of its own there.
    let front = json!({"key": "vpredu", "name": "Vpredu"});
    let change = json!({"layers": {"to": [logos, front], "was": [logos]}});
    server.done("change", change);
    let right = coloured("vpredu", "Vpravo", "#ff0000", [1720, 0, 860, 360]);
    fs::write(dir.path().join("scenes/vpravo.toml"), right).unwrap();
    server.until(|state| state["scenes"].as_array().unwrap().len() == 5);
    server.done("start", json!({"scene": "vpravo"}));
    until_it_is(&server, [GREEN, BLUE, RED]);
    server.done(
        "change",
        json!({"layers": {"to": [front, logos], "was": [logos, front]}}),
    );
    server.end();
    // What is known of the layers that stay is not lost when they change.
    let server = Server::start(dir.path());
    until_it_is(&server, [GREEN, BLUE, RED]);
    server.end();
}

#[test]
fn a_fader_that_somebody_pulls_goes_to_the_disk_now_and_then() {
    let dir = folder_with_layers();
    let server = Server::start(dir.path());
    server.done("start", json!({"scene": "logo"}));
    until_it_is(&server, [BLACK, BLACK, RED]);
    let began = Instant::now();
    let mut seen = std::collections::BTreeSet::new();
    for step in 1..=30 {
        let to = f64::from(step) / 100.0;
        server.done("fade", json!({"layer": "loga", "to": to}));
        sleep(Duration::from_millis(20));
        seen.insert(fs::read_to_string(dir.path().join("now.toml")).unwrap());
    }
    // As it was before, and once in each second.
    let most = 2 + began.elapsed().as_secs() as usize;
    assert!(seen.len() <= most, "{} of {most}", seen.len());
    server.end();
}

#[test]
fn a_layer_that_no_panel_shows_is_seen_through_an_element_of_another_one() {
    let dir = folder_with_layers();
    let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
    let shows = |part: &str| {
        format!(
            "name = \"Kópia\"\nlayer = \"loga\"\nfade = 0.1\n[[element]]\nname = \"mená\"\n\
             layer = {{ key = \"mena\"{part} }}\nplace = [860, 0, 860, 360]\n"
        )
    };
    write("scenes/kopia.toml", &shows(", part = [0, 0, 860, 360]"));
    let server = Server::start(dir.path());
    for scene in ["oksana", "kopia"] {
        server.done("start", json!({"scene": scene}));
    }
    until_it_is(&server, [GREEN, GREEN, BLACK]);

    // Nobody takes it from the panels while something is in it.
    let layers = |aside: bool| {
        let mut names = json!({"key": "mena", "name": "Mená"});
        if aside {
            names["aside"] = json!(true);
        }
        json!([names, {"key": "loga", "name": "Logá"}])
    };
    let put = |to: bool, was: bool| json!({"layers": {"to": layers(to), "was": layers(was)}});
    let (status, said) = server.ask("change", put(true, false));
    assert_eq!(status, 422, "{said}");
    let why = said["error"]["message"].as_str().unwrap();
    assert!(why.contains("Mená") && why.contains("na paneloch"), "{why}");
    server.done("clear", json!({"layer": "mena", "time": 0.0}));
    until_it_is(&server, [BLACK, BLACK, BLACK]);
    server.done("change", put(true, false));
    assert_eq!(server.state()["layers"][1]["aside"], true);
    server.done("start", json!({"scene": "oksana"}));
    until_it_is(&server, [BLACK, GREEN, BLACK]);
    let (status, said) = server.ask("change", put(false, true));
    assert_eq!(status, 422, "{said}");

    // Its picture for the page has the first scene of that layer, which is not the one on the wall.
    let first = server.state()["scenes"].clone();
    let first = first.as_array().unwrap().iter();
    let first = first
        .map(|one| &one["scene"])
        .find(|one| one["layer"] == "mena");
    assert_eq!(first.unwrap()["name"], "OKSANA");
    let still = server.picture("/still/2027-01-03/kopia");
    assert!(still.is(640, 90, GREEN) && still.is(200, 90, BLACK));

    // It cannot lie behind what it shows.
    let scenes = server.state()["scenes"].clone();
    let was = scenes.as_array().unwrap().iter();
    let was = was.clone().find(|one| one["key"] == "kopia").unwrap()["scene"].clone();
    let mut to = was.clone();
    to["layer"] = json!("mena");
    let change = json!({"scenes": {"kopia": {"to": to, "was": was}}});
    let (status, said) = server.ask("change", change);
    assert_eq!(status, 422, "{said}");
    server.end();

    // After a restart the same.
    let server = Server::start(dir.path());
    until_it_is(&server, [BLACK, GREEN, BLACK]);
    server.end();
}

/// What makes darker does that with what is under it in its layer. Alone there is nothing, and it is what it is,
/// as it is on the wall.
#[test]
fn the_picture_of_a_scene_is_as_its_layer_mixes() {
    for (mixes, colour) in [
        ("", BLACK),
        ("apart = true\n", RED),
        ("aside = true\n", RED),
    ] {
        let dir = folder_with_layers();
        let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
        write(
            "show.toml",
            &format!("[[layer]]\nkey = \"mena\"\nname = \"Mená\"\n{mixes}"),
        );
        let darker = coloured("mena", "TARZUS", "#ff0000", [0, 0, 860, 360]);
        write(
            "scenes/tarzus.toml",
            &format!("{darker}blend = \"multiply\"\n"),
        );
        fs::remove_file(dir.path().join("scenes/logo.toml")).unwrap();
        let server = Server::start(dir.path());
        let still = server.picture("/still/2027-01-03/tarzus");
        assert!(still.is(200, 90, colour), "{mixes}");
        server.end();
    }
}

#[test]
fn a_layer_begins_by_itself_and_goes_on_to_its_next_scene() {
    let dir = folder_with_layers();
    let show = "[[layer]]\nkey = \"mena\"\nname = \"Mená\"\nbegins = true\nevery = 1\n\
         [[layer]]\nkey = \"loga\"\nname = \"Logá\"\n";
    fs::write(dir.path().join("show.toml"), show).unwrap();
    let mut server = Server::start(dir.path());
    let mena = |server: &Server| server.state()["layers"][1].clone();
    // Nobody has turned the wall off or on: on a new computer the program begins with it.
    until_it_is(&server, [GREEN, BLACK, BLACK]);
    let now = mena(&server);
    assert_eq!((&now["begins"], &now["every"]), (&json!(true), &json!(1)));
    // One after the other, and after the last one the first. The other layer waits for somebody.
    for colour in [RED, GREEN] {
        until_it_is(&server, [colour, BLACK, BLACK]);
    }
    // What somebody has put out stays so, also when the program begins again.
    server.done("clear", json!({"layer": "mena", "time": 0.0}));
    for _ in 0..2 {
        until_it_is(&server, [BLACK, BLACK, BLACK]);
        sleep(Duration::from_millis(1500));
        let now = mena(&server);
        assert_eq!((&now["on"], &now["coming"]), (&json!(null), &json!(null)));
        server.end();
        server = Server::start(dir.path());
    }
    for on in [false, true] {
        server.done("turn", json!({"on": on}));
    }
    until_it_is(&server, [GREEN, BLACK, BLACK]);
    server.end();
}

/// What the program of before has written of the wall says nothing of layers, which it did not know.
#[test]
fn a_layer_that_is_new_begins_when_the_program_does() {
    let dir = folder_with_layers();
    let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
    write(
        "show.toml",
        "[[layer]]\nkey = \"mena\"\nname = \"Mená\"\nbegins = true\n\
         [[layer]]\nkey = \"loga\"\nname = \"Logá\"\n",
    );
    write("now.toml", "scene = \"uvitanie\"\nday = \"2027-01-03\"\n");
    let server = Server::start(dir.path());
    until_it_is(&server, [GREEN, BLACK, BLACK]);
    assert_eq!(server.state()["layers"][2]["on"], json!(null));
    server.end();
}

#[test]
fn what_begins_by_itself_is_there_at_once_and_what_somebody_starts_stays_its_time() {
    let dir = folder_with_layers();
    let show = "[[layer]]\nkey = \"mena\"\nname = \"Mená\"\nbegins = true\nevery = 3\n";
    fs::write(dir.path().join("show.toml"), show).unwrap();
    // It would come slowly if it came as it is written.
    let first = dir.path().join("scenes/oksana.toml");
    let slow = fs::read_to_string(&first).unwrap();
    fs::write(&first, slow.replace("fade = 0.1", "fade = 9.0")).unwrap();
    let server = Server::start(dir.path());
    for on in [false, true] {
        server.done("turn", json!({"on": on}));
    }
    until_it_is(&server, [GREEN, BLACK, BLACK]);
    sleep(Duration::from_secs(1));
    server.done("start", json!({"scene": "tarzus"}));
    until_it_is(&server, [RED, BLACK, BLACK]);
    // The three seconds of the one before it are over, its own are not.
    sleep(Duration::from_secs(2));
    let mena = server.state()["layers"][1].clone();
    assert_eq!(mena["on"]["scene"], "tarzus", "{mena}");
    server.end();
}

/// Somebody took the layer away in a file, so the scene is under all layers.
#[test]
fn a_scene_of_a_layer_that_is_gone_is_in_the_picture_of_those_in_none() {
    let dir = folder_with_layers();
    let write = |file: &str, text: &str| fs::write(dir.path().join(file), text).unwrap();
    let first = "name = \"Stará\"\nlayer = \"zmazana\"\norder = 0\n[[element]]\nname = \"farba\"\n\
         colour = \"#00ff00\"\nplace = [0, 0, 860, 360]\n";
    write("scenes/a-stara.toml", first);
    let shows = "name = \"Kópia\"\nlayer = \"loga\"\n[[element]]\nname = \"pod\"\n\
         layer = { key = \"\", part = [0, 0, 860, 360] }\nplace = [860, 0, 860, 360]\n";
    write("scenes/kopia.toml", shows);
    let server = Server::start(dir.path());
    let still = server.picture("/still/2027-01-03/kopia");
    assert!(still.is(640, 90, GREEN) && still.is(200, 90, BLACK));
    server.end();
}

#[test]
fn a_preset_of_arena_is_read_and_changes_nothing() {
    let dir = folder();
    let server = Server::start(dir.path());
    let before = server.state();
    let corners = |right: u32, bottom: u32| {
        let corners = [(0, 0), (right, 0), (right, bottom), (0, bottom)];
        let corners = corners.map(|(x, y)| format!(r#"<v x="{x}" y="{y}" />"#));
        corners.concat()
    };
    let (from, to) = (corners(640, 360), corners(1280, 720));
    let preset = format!(
        r#"<XmlState name="A"><ScreenSetup name="ScreenSetup">
        <CurrentCompositionTextureSize width="640" height="360" /><screens>
        <Screen name="LED"><OutputDevice><OutputDeviceCapture name="DeckLink_SDI 8" /></OutputDevice>
        <layers><Slice uniqueId="1"><Params name="Common"><Param name="Name" value="stred" /></Params>
        <Params name="Input"><ParamChoice name="Input Source" value="0:1" /></Params>
        <InputRect orientation="0">{from}</InputRect><OutputRect orientation="0">{to}</OutputRect>
        </Slice></layers></Screen></screens></ScreenSetup></XmlState>"#
    );
    let ask = |text: &str| {
        let agent = ureq::Agent::config_builder().http_status_as_error(false);
        let agent: ureq::Agent = agent.build().into();
        let mut answer = agent.post(server.url("/preset")).send(text).unwrap();
        let said: Value = answer.body_mut().read_json().unwrap();
        (answer.status().as_u16(), said)
    };
    let (status, said) = ask(&preset);
    assert_eq!(status, 200, "{said}");
    assert_eq!(said["stage"]["size"], json!([640.0, 360.0]));
    let place = json!([0.0, 0.0, 1280.0, 720.0]);
    let to = json!([{"output": "LED", "at": place}]);
    assert_eq!(said["stage"]["panel"][0]["to"], to);
    let note = "výstup „LED“ išiel cez „DeckLink_SDI 8“, jeho rozmer v súbore nie je";
    assert_eq!(said["notes"], json!([note]));
    let (status, said) = ask("<XmlState></XmlState>");
    assert_eq!((status, &said["error"]["code"]), (422, &json!("unfit")));
    assert_eq!(server.state()["stage"], before["stage"]);
    server.end();
}

/// The stage of the hall, and a television beside it that has an output of its own.
fn with_a_television() -> Value {
    let screen = |name: &str, left: u32| {
        let at = [left, 0, 860, 360];
        json!({"name": name, "place": at, "to": [{"output": "stena", "at": at}]})
    };
    json!({
        "size": [2580, 360],
        "output": [{"name": "televízor", "size": [960, 1080]}, {"name": "stena", "size": [2580, 360]}],
        "panel": [screen("vľavo", 0), screen("stred", 860), screen("vpravo", 1720)],
    })
}

/// The output `stena` before and after the stage got another one under a scene that is on the wall. It is
/// the whole stage, so `/wall.jpg` is cut out of the picture of the card where its stream cuts it out.
fn stena(stage: &Value, how: impl Fn(&mut Value)) -> [[u8; 3]; 2] {
    let dir = folder();
    let server = Server::start(dir.path());
    let hall = server.state()["stage"].clone();
    server.done("stage", json!({"to": stage, "was": hall}));
    // As after a start of the program: everything is opened for this stage.
    for on in [false, true] {
        server.done("turn", json!({"on": on}));
        server.until(|state| state["isOff"] == !on);
    }
    server.done("start", json!({"scene": "kazen"}));
    let before = server.wall(RED).at(600, 90);
    let was = server.state()["stage"].clone();
    let mut to = was.clone();
    how(&mut to);
    server.done("stage", json!({"to": to, "was": was}));
    sleep(Duration::from_millis(1500));
    let after = server.picture("/wall.jpg").at(600, 90);
    server.end();
    [before, after]
}

/// `Order::Stand` is for the same outputs, but a photo brings one more into the picture of the card, and the
/// others move in it. Who sends still takes them from where they were.
#[test]
fn review_the_led_goes_on_when_somebody_saves_a_photo_of_the_stage() {
    let photo = |stage: &mut Value| stage["backdrop"] = json!({"file": "green.mov"});
    let [before, after] = stena(&with_a_television(), photo);
    assert_eq!(after, before);
}

/// The same without a photo: no output is the whole stage any more, so there is one more for the page.
#[test]
fn review_the_led_goes_on_when_somebody_moves_a_panel_on_the_stage() {
    let moved = |stage: &mut Value| stage["panel"][0]["place"] = json!([0, 0, 850, 360]);
    let [before, after] = stena(&with_a_television(), moved);
    assert_eq!(after, before);
}

/// In the hall, with one output: the LED is right, and who looks at the page sees a dark wall.
#[test]
fn review_the_page_sees_the_wall_when_the_photo_of_the_stage_is_taken_away() {
    let mut stage = with_a_television();
    stage["output"].as_array_mut().unwrap().remove(0);
    stage["backdrop"] = json!({"file": "green.mov"});
    let away = |stage: &mut Value| drop(stage.as_object_mut().unwrap().remove("backdrop"));
    let [before, after] = stena(&stage, away);
    assert_eq!(after, before);
}
