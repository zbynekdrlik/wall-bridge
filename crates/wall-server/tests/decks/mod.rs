//! Shows that are made out of decks of Resolume Arena.

use super::arena::arena;
use super::shows::{ask, done, state, until};
use super::{GREEN, Server, folder};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::TempDir;
use wall_server::config::Config;

/// The program, and beside its folder one of Arena. The font of the hall is only there.
fn with_arena() -> (TempDir, Server) {
    let dir = folder();
    let arena = arena(dir.path());
    let disk = dir.path().join("disk");
    fs::copy(
        dir.path().join("media/green.mov"),
        disk.join("Filmy/zelená.mov"),
    )
    .unwrap();
    let font = "fonts/Anton-Regular.ttf";
    fs::rename(dir.path().join(font), disk.join("Fonts/Anton-Regular.ttf")).unwrap();
    let config = Config {
        arena,
        ..Config::default()
    };
    let server = Server::of(dir.path(), config);
    (dir, server)
}

fn get(server: &Server, path: &str) -> (u16, Value) {
    let agent = ureq::Agent::config_builder().http_status_as_error(false);
    let agent: ureq::Agent = agent.build().into();
    let mut answer = agent.get(server.url(path)).call().unwrap();
    let said = answer.body_mut().read_json().unwrap_or_default();
    (answer.status().as_u16(), said)
}

fn make(server: &Server, from: &Value) -> (u16, Value) {
    let agent = ureq::Agent::config_builder().http_status_as_error(false);
    let agent: ureq::Agent = agent.build().into();
    let mut answer = agent.post(server.url("/arena")).send_json(from).unwrap();
    let said = answer.body_mut().read_json().unwrap_or_default();
    (answer.status().as_u16(), said)
}

fn from(deck: usize, preset: Option<&str>) -> Value {
    json!({
        "key": "leto", "name": "Leto 2027", "composition": "Koncert", "deck": deck, "preset": preset,
    })
}

fn files(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = files
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn what_arena_has_here_is_told() {
    let (_dir, server) = with_arena();
    let has = json!({
        "compositions": ["Koncert"],
        "presets": ["Hala", "Hala malá", "hala veľká", "žiadny"],
    });
    assert_eq!(get(&server, "/arena"), (200, has));
    // Two presets have all that the second one uses, and the first of them is as good.
    let decks = json!([{"name": "Nedeľa"}, {"name": "Leto", "preset": "Hala"}]);
    assert_eq!(get(&server, "/arena/Koncert"), (200, decks));
    for nothing in ["nic", "..%2F..%2F..%2Flook", "Koncert.avc"] {
        assert_eq!(
            get(&server, &format!("/arena/{nothing}")).0,
            404,
            "{nothing}"
        );
    }
    server.end();
    // Where there is no Arena it has nothing, and a folder that cannot be read is no empty one.
    let dir = folder();
    fs::create_dir(dir.path().join("pokazená")).unwrap();
    fs::write(dir.path().join("pokazená").join("Compositions"), "").unwrap();
    let at = |name: &str| {
        let arena = wall_server::config::Arena {
            folder: Some(dir.path().join(name)),
            films: Vec::new(),
        };
        let config = Config {
            arena,
            ..Config::default()
        };
        let server = Server::of(dir.path(), config);
        let found = get(&server, "/arena");
        server.end();
        found
    };
    let nothing = json!({"compositions": [], "presets": []});
    assert_eq!(at("nikde"), (200, nothing));
    assert_eq!(at("pokazená").0, 500);
}

#[test]
fn a_deck_becomes_a_show_with_its_films_its_fonts_and_its_notes() {
    let (dir, server) = with_arena();
    let sources = "[pictures]\nkamera = \"Kamera 1\"\n";
    fs::write(dir.path().join("sources.toml"), sources).unwrap();
    server.until(|state| state["pictures"] == json!(["kamera"]));
    assert_eq!(make(&server, &from(0, None)), (200, Value::Null));
    let hall = server.state();
    let shows = json!([{"key": "sala", "name": "Sála"}, {"key": "leto", "name": "Leto 2027"}]);
    assert_eq!((&hall["shows"], &hall["notes"]), (&shows, &json!([])));
    let told = until(&server, "leto", |state| {
        state["media"] == json!(["green.mov", "red.mov", "zelená.mov"])
    });
    // It was made for a composition as large as the wall of the hall.
    assert_eq!(told["stage"], hall["stage"]);
    let names = told["layers"].as_array().unwrap().iter();
    let names: Vec<&Value> = names.map(|one| &one["name"]).collect();
    assert_eq!(names, ["", "Pozadie", "Text", "Kamera"]);
    let of = |key: &str| {
        let scenes = told["scenes"].as_array().unwrap();
        let scene = scenes.iter().find(|one| one["key"] == key);
        scene.unwrap_or_else(|| panic!("{scenes:?}"))["scene"]["element"][0].clone()
    };
    assert_eq!(of("piesen")["file"], "zelená.mov");
    assert_eq!(of("piesen-2")["text"], "HALELUJA");
    assert_eq!(of("koniec-3")["live"], "kamera");
    // Its letters are as high as Arena has them, and stand as they do there.
    let style = |scene: &str| told["look"]["style"][of(scene)["style"].as_str().unwrap()].clone();
    assert_eq!(style("piesen-2")["font"], "Anton-Regular.ttf");
    assert_eq!(style("koniec-2")["font"], "Nexa Heavy.ttf");
    assert!(dir.path().join("fonts/Anton-Regular.ttf").exists());
    let notes = [
        r"na disku nie je: E:\Filmy\nie je.mov",
        "tieto písma v počítači nie sú: Nexa Heavy",
    ];
    assert_eq!(told["notes"], json!(notes));
    assert_eq!(files(&dir.path().join("new")), [""; 0]);

    // Nothing of it was on the wall until now.
    assert_eq!(hall["on"], Value::Null);
    done(&server, "leto", "take", json!({}));
    server.done("start", json!({"scene": "piesen"}));
    server.done("start", json!({"scene": "piesen-2"}));
    server.wall_with(GREEN, |picture| picture.letters() > 200);

    // Who has read the notes does not want them any more, also not after a restart.
    done(&server, "leto", "notesRead", json!({}));
    done(&server, "leto", "notesRead", json!({}));
    assert_eq!(state(&server, "leto")["notes"], json!([]));
    assert_eq!(state(&server, "leto")["layers"][2]["name"], "Text");
    let show = fs::read_to_string(dir.path().join("shows/leto/show.toml")).unwrap();
    assert!(
        !show.contains("notes") && show.contains("Pozadie"),
        "{show}"
    );
    server.end();
}

#[test]
fn a_deck_stands_on_the_stage_of_its_preset() {
    let (_dir, server) = with_arena();
    assert_eq!(make(&server, &from(1, Some("Hala"))), (200, Value::Null));
    let told = state(&server, "leto");
    let panels = told["stage"]["panel"].as_array().unwrap();
    let names: Vec<&Value> = panels.iter().map(|one| &one["name"]).collect();
    assert_eq!(names, ["diel 1", "diel 2"]);
    let output = &told["stage"]["output"][0];
    assert_eq!(
        (&output["name"], &output["tone"]),
        (&json!("LED"), &json!({"brightness": 0.75}))
    );
    let notes = told["notes"].as_array().unwrap();
    let wanted = "výstup „LED“ išiel cez „DeckLink_SDI 8“, jeho rozmer v súbore nie je";
    assert!(notes.iter().any(|one| one == wanted), "{notes:?}");
    // What would not do is said, and nothing is made of it.
    let refused = |from: Value, code: u16| {
        let (status, said) = make(&server, &from);
        assert_eq!((status, &said["ok"]), (code, &json!(false)), "{said}");
        said["error"]["message"].as_str().unwrap().to_owned()
    };
    refused(from(1, Some("Hala")), 422);
    let other = |more: Value| {
        let mut all = from(0, None);
        all["key"] = json!("ine");
        all["name"] = json!("Iné");
        for (name, value) in more.as_object().unwrap() {
            all[name] = value.clone();
        }
        all
    };
    let said = refused(other(json!({"deck": 2})), 422);
    assert!(said.starts_with("Koncert: "), "{said}");
    let said = refused(other(json!({"preset": "žiadny"})), 422);
    assert!(said.starts_with("žiadny: "), "{said}");
    refused(other(json!({"preset": "iný"})), 404);
    refused(other(json!({"composition": "iná"})), 404);
    assert_eq!(server.state()["shows"].as_array().unwrap().len(), 2);
    assert_eq!(ask(&server, "ine", "take", json!({})).0, 404);
    server.end();
}

/// That one is laid out for what comes to the hall.
#[test]
fn a_deck_has_the_stage_of_the_hall_only_when_it_is_as_large_and_shows_all_as_it_is() {
    let (dir, server) = with_arena();
    server.end();
    let stage = |more: &str| {
        let text = format!(
            "size = [2580, 360]\noutput = [{{ name = \"von\", size = [2580, 360] }}]\n\
             [[panel]]\nname = \"jediný\"\nplace = [0, 0, 2580, 360]\n{more}"
        );
        fs::write(dir.path().join("stage.toml"), text).unwrap();
        let arena = arena(dir.path());
        let config = Config {
            arena,
            ..Config::default()
        };
        let server = Server::of(dir.path(), config);
        assert_eq!(make(&server, &from(0, None)), (200, Value::Null));
        let stage = state(&server, "leto")["stage"].clone();
        server.end();
        fs::remove_dir_all(dir.path().join("shows/leto")).unwrap();
        fs::remove_file(dir.path().join("shows.toml")).unwrap();
        let output = &stage["output"][0];
        (
            stage["panel"][0]["name"].clone(),
            output["size"].clone(),
            output["tone"].clone(),
        )
    };
    let size = json!([2580, 360]);
    let plain = (json!("jediný"), size.clone(), Value::Null);
    assert_eq!(stage(""), plain);
    let darker = json!({"brightness": 0.75});
    assert_eq!(
        stage("map = [0, 0, 100, 100]\n"),
        (json!("plocha"), size, darker)
    );
}
