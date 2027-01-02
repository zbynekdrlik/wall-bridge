//! Shows: scenes, a stage and days of their own for an event, of which one has the wall.

use super::{BLACK, BLUE, GREEN, RED, SOON, Server, answer, folder};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

const EVENT: &str = "goodfest";

fn url(server: &Server, show: &str, path: &str) -> String {
    format!("http://{}/show/{show}{path}", server.address)
}

pub fn state(server: &Server, show: &str) -> Value {
    let mut answer = ureq::get(url(server, show, "/api/v1/state"))
        .call()
        .unwrap();
    answer.body_mut().read_json().unwrap()
}

pub fn ask(server: &Server, show: &str, name: &str, args: Value) -> (u16, Value) {
    let agent = ureq::Agent::config_builder().http_status_as_error(false);
    let agent: ureq::Agent = agent.build().into();
    let asked = agent.post(url(server, show, "/api/v1/command"));
    let mut answer = asked
        .send_json(json!({"name": name, "args": args}))
        .unwrap();
    let said = answer.body_mut().read_json().unwrap();
    (answer.status().as_u16(), said)
}

pub fn done(server: &Server, show: &str, name: &str, args: Value) {
    let (status, said) = ask(server, show, name, args);
    assert_eq!(status, 200, "{said}");
}

fn refused(server: &Server, show: &str, name: &str, args: Value) -> (u16, String) {
    let (status, said) = ask(server, show, name, args);
    assert_eq!(said["ok"], false, "{said}");
    let code = said["error"]["code"].as_str().unwrap().into();
    (status, code)
}

pub fn until(server: &Server, show: &str, is: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + SOON;
    loop {
        let state = state(server, show);
        if is(&state) {
            return state;
        }
        assert!(Instant::now() < end, "it never came: {state}");
        sleep(Duration::from_millis(20));
    }
}

fn new_show(server: &Server, name: &str, key: &str, copy: bool) {
    let args = json!({"key": key, "name": name, "copy": copy});
    done(server, "sala", "newShow", args);
}

/// The scene that is blue at first has another colour in this file.
fn paint(dir: &Path, file: &str, colour: &str) {
    let file = dir.join(file);
    let scene = fs::read_to_string(&file).unwrap();
    fs::write(&file, scene.replace("#0000ff", colour)).unwrap();
}

fn modra() -> Value {
    json!({"scene": "modra"})
}

#[test]
fn a_show_has_scenes_of_its_own_and_the_wall_only_when_it_is_given_to_it() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.done("start", modra());
    server.wall(BLUE);
    server.choose("2027-01-03", "film", "green.mov", None);
    new_show(&server, "Goodfest 2027", EVENT, true);
    let shows = json!([
        {"key": "sala", "name": "Sála"},
        {"key": EVENT, "name": "Goodfest 2027"},
    ]);
    let hall = state(&server, "sala");
    assert_eq!(
        (&hall["show"], &hall["wall"], &hall["shows"]),
        (&json!("sala"), &json!("sala"), &shows)
    );
    let event = state(&server, EVENT);
    assert_eq!(
        (&event["show"], &event["wall"], &event["shows"]),
        (&json!(EVENT), &json!("sala"), &shows)
    );
    assert_eq!(event["scenes"], hall["scenes"]);
    assert_eq!(event["look"], hall["look"]);
    assert_eq!(event["media"], hall["media"]);
    // What was prepared for a day is not in a copy, and what is on the wall is not its own.
    assert_eq!(event["days"], json!({}));
    assert_eq!(
        (&event["on"], &event["isOff"]),
        (&Value::Null, &json!(false))
    );

    // What is changed there is changed only there.
    paint(dir.path(), "shows/goodfest/scenes/modra.toml", "#ff0000");
    until(&server, EVENT, |state| {
        state["scenes"][0]["scene"]["element"][0]["colour"] == "#ff0000"
    });
    assert_eq!(state(&server, "sala")["scenes"], hall["scenes"]);
    for (name, args) in [
        ("start", modra()),
        ("again", json!({})),
        ("clear", json!({})),
        ("fade", json!({"to": 0.5})),
        ("test", json!({"on": true})),
        ("turn", json!({"on": false})),
    ] {
        let no = refused(&server, EVENT, name, args);
        assert_eq!(no, (409, "no_wall".into()), "{name}");
    }
    server.wall(BLUE);

    // Nothing was on the wall of the new one yet.
    done(&server, EVENT, "take", json!({}));
    server.wall(BLACK);
    let hall = state(&server, "sala");
    assert_eq!((&hall["wall"], &hall["on"]), (&json!(EVENT), &Value::Null));
    assert_eq!(server.state()["show"], EVENT);
    // Who asks without the name of a show asks for the one on the wall.
    server.done("start", modra());
    server.wall(RED);
    assert_eq!(state(&server, EVENT)["on"]["scene"], "modra");
    assert_eq!(server.status()["scene"], "modra");
    assert_eq!(refused(&server, "sala", "start", modra()).1, "no_wall");

    // The hall gets back what it had.
    done(&server, "sala", "take", json!({}));
    server.wall(BLUE);
    assert_eq!(server.state()["on"]["scene"], "modra");
    done(&server, "sala", "take", json!({}));
    done(&server, EVENT, "take", json!({}));
    server.wall(RED);
    server.end();

    // So it is after a restart too.
    let server = Server::start(dir.path());
    server.wall(RED);
    assert_eq!(server.state()["show"], EVENT);
    server.end();
}

#[test]
fn the_wall_goes_over_to_a_show_on_the_same_stage_without_a_gap() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.done("start", modra());
    server.done("fade", json!({"to": 0.5}));
    server.wall([0, 0, 128]);
    new_show(&server, "Goodfest", EVENT, true);
    paint(dir.path(), "shows/goodfest/scenes/modra.toml", "#ff0000");
    until(&server, EVENT, |state| {
        state["scenes"][0]["scene"]["element"][0]["colour"] == "#ff0000"
    });
    done(&server, EVENT, "take", json!({}));
    // The fader and what was on are those of the other one.
    server.done("start", modra());
    server.wall(RED);
    let layer = &server.state()["layers"][0];
    assert_eq!(
        (&layer["share"], &layer["faded"]),
        (&json!(1.0), &json!({}))
    );
    done(&server, "sala", "take", json!({}));
    server.wall([0, 0, 128]);
    let hall = server.until(|state| state["layers"][0]["share"] == 0.5);
    assert_eq!(hall["on"]["scene"], "modra");

    // Another stage: each of its panels is half as bright.
    let mut stage = state(&server, EVENT)["stage"].clone();
    let was = stage.clone();
    for panel in stage["panel"].as_array_mut().unwrap() {
        panel["tone"] = json!({"brightness": 0.5});
    }
    let args = json!({"to": stage, "was": was});
    done(&server, EVENT, "stage", args);
    assert_eq!(state(&server, "sala")["stage"], was);
    server.wall([0, 0, 128]);
    done(&server, EVENT, "take", json!({}));
    server.wall([128, 0, 0]);
    server.end();
}

#[test]
fn who_listens_to_the_wall_hears_the_show_that_gets_it() {
    let dir = folder();
    let server = Server::start(dir.path());
    new_show(&server, "Goodfest", EVENT, false);
    let listen = || {
        let url = format!("ws://{}/api/v1/ws", server.address);
        let (mut socket, _) = tungstenite::connect(url).unwrap();
        let first = socket.read().unwrap();
        let first: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
        (socket, first["state"]["show"].clone())
    };
    let (mut socket, show) = listen();
    assert_eq!(show, "sala");
    done(&server, EVENT, "take", json!({}));
    // The connection ends, and who wants to hear more comes again.
    let end = Instant::now() + SOON;
    while !matches!(socket.read(), Ok(message) if message.is_close()) {
        assert!(Instant::now() < end, "it never ends");
    }
    assert_eq!(listen().1, EVENT);
    server.end();
}

#[test]
fn a_show_gets_a_name_and_is_put_away_and_nothing_of_it_is_lost() {
    let dir = folder();
    let server = Server::start(dir.path());
    new_show(&server, " Goodfest ", EVENT, false);
    let event = state(&server, EVENT);
    assert_eq!(event["scenes"], json!([]));
    assert_eq!(event["look"], state(&server, "sala")["look"]);
    let unfit = (422, "unfit".to_owned());
    fs::write(dir.path().join("shows/cudzi"), "").unwrap();
    for (key, name) in [
        (EVENT, "Iný"),
        ("cudzi", "Iný"),
        ("sala", "Iný"),
        ("../x", "Iný"),
        ("iny", "GOODFEST"),
        ("iny", " "),
    ] {
        let args = json!({"key": key, "name": name, "copy": true});
        assert_eq!(refused(&server, "sala", "newShow", args), unfit, "{key}");
    }
    let name = |key: &str, name: &str| json!({"key": key, "name": name});
    assert_eq!(
        refused(&server, EVENT, "nameShow", name(EVENT, "sála")),
        unfit
    );
    assert_eq!(refused(&server, EVENT, "nameShow", name("iny", "A")).0, 404);
    done(&server, EVENT, "nameShow", name(EVENT, "Goodfest 2027"));
    done(&server, EVENT, "nameShow", name("sala", "Nedele"));
    let away = |key: &str, away: bool| json!({"key": key, "away": away});
    assert_eq!(
        refused(&server, EVENT, "putAway", away("sala", true)),
        unfit
    );
    done(&server, "sala", "putAway", away(EVENT, true));
    let shows = json!([
        {"key": "sala", "name": "Nedele"},
        {"key": EVENT, "name": "Goodfest 2027", "away": true},
    ]);
    assert_eq!(state(&server, "sala")["shows"], shows);
    server.end();

    let server = Server::start(dir.path());
    assert_eq!(server.state()["shows"], shows);
    // One that gets the wall is not away any more, and cannot be put away then.
    done(&server, EVENT, "take", json!({}));
    assert_eq!(server.state()["shows"][1]["away"], Value::Null);
    assert_eq!(
        refused(&server, "sala", "putAway", away(EVENT, true)),
        unfit
    );
    // Not even that of the hall, when it has no wall.
    assert_eq!(
        refused(&server, EVENT, "putAway", away("sala", true)),
        unfit
    );
    server.end();
}

#[test]
fn a_show_that_somebody_has_put_there_by_hand_is_there_and_one_that_is_gone_is_not() {
    let dir = folder();
    let server = Server::start(dir.path());
    // The folder is there as soon as it answers.
    assert_eq!(server.state()["show"], "sala");
    let shows = dir.path().join("shows");
    fs::create_dir(shows.join("zhora")).unwrap();
    // Nothing that could have a door.
    fs::create_dir(shows.join("Nie tak")).unwrap();
    fs::write(shows.join("subor"), "").unwrap();
    let told = server.until(|state| state["shows"][1] != Value::Null);
    let wanted = json!([{"key": "sala", "name": "Sála"}, {"key": "zhora", "name": "zhora"}]);
    assert_eq!(told["shows"], wanted);
    assert_eq!(state(&server, "zhora")["show"], "zhora");
    fs::rename(shows.join("zhora"), dir.path().join("prec")).unwrap();
    server.until(|state| state["shows"][1] == Value::Null);
    let gone = "GET /show/zhora/api/v1/state";
    assert_eq!(answer(&server, gone, "localhost", None), 404);
    server.end();

    // The show on the wall is not there at the start: then it is the one of the hall.
    let list = "wall = \"zhora\"\n[[show]]\nkey = \"zhora\"\nname = \"Zhora\"\n";
    fs::write(dir.path().join("shows.toml"), list).unwrap();
    let server = Server::start(dir.path());
    let told = server.state();
    let only_hall = json!([{"key": "sala", "name": "Sála"}]);
    assert_eq!(
        (&told["show"], &told["shows"]),
        (&json!("sala"), &only_hall)
    );
    server.end();
}

#[test]
fn every_show_has_its_own_address() {
    let dir = folder();
    let server = Server::start(dir.path());
    new_show(&server, "Goodfest", EVENT, false);
    let agent = ureq::Agent::config_builder().max_redirects(0);
    let agent = agent
        .http_status_as_error(false)
        .max_redirects_will_error(false);
    let agent: ureq::Agent = agent.build().into();
    let get = |path: &str| {
        let url = format!("http://{}{path}", server.address);
        let answer = agent.get(url).call().unwrap();
        let to = answer.headers().get("location");
        let to = to.map(|to| to.to_str().unwrap().to_owned());
        (answer.status().as_u16(), to)
    };
    let to = |show: &str| (307, Some(format!("/show/{show}/")));
    assert_eq!(get("/"), to("sala"));
    assert_eq!(get("/show/goodfest"), to(EVENT));
    assert_eq!(get("/show/goodfest/"), (200, None));
    // A mark of the page of a show that is gone leads to one that is there.
    assert_eq!(get("/show/nic/"), to("sala"));
    assert_eq!(get("/show/nic/api/v1/state"), (404, None));
    // What comes after the address of a show is asked of it as it is.
    let still = "/still/2027-01-03/modra?v=1";
    assert_eq!(get(&format!("/show/sala/api/v1{still}")), (200, None));
    assert_eq!(get(&format!("/show/goodfest/api/v1{still}")), (404, None));
    done(&server, EVENT, "take", json!({}));
    assert_eq!(get("/"), to(EVENT));
    server.end();
}

#[test]
fn what_another_show_has_wrong_is_not_wrong_with_this_one() {
    let dir = folder();
    let server = Server::start(dir.path());
    new_show(&server, "Goodfest", EVENT, true);
    let film = json!({
        "day": "2027-01-02", "scene": "kazen", "element": "film", "value": "green.mov",
    });
    done(&server, EVENT, "choose", film);
    done(&server, EVENT, "take", json!({}));
    server.done("start", json!({"scene": "kazen"}));
    server.wall(GREEN);
    fs::write(
        dir.path().join("shows/goodfest/days/2027-01-02.toml"),
        "[kazen]\nfilm = \"nie.mov\"\n",
    )
    .unwrap();
    server.until(|state| state["on"]["isBehind"] == true);
    server.done("again", json!({}));
    server.until(|state| state["troubles"][0]["place"] == "film");
    done(&server, "sala", "take", json!({}));
    server.done("start", modra());
    server.wall(BLUE);
    assert_eq!(server.state()["troubles"], json!([]));
    assert_eq!(state(&server, EVENT)["troubles"], json!([]));
    done(&server, EVENT, "take", json!({}));
    server.until(|state| state["troubles"][0]["place"] == "film");
    server.end();
}
