//! The tools over the Model Context Protocol, as an AI uses them to prepare a day.

use super::{GREEN, Picture, RED, Server, folder};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

/// A request that stands for itself.
fn ask(server: &Server, method: &str, params: Value) -> Value {
    let asked = ureq::post(format!("http://{}/mcp", server.address))
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2025-06-18");
    let ask = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let mut answer = asked.send_json(ask).unwrap();
    let mut said: Value = answer.body_mut().read_json().unwrap();
    assert!(said["error"].is_null(), "{said}");
    said["result"].take()
}

/// What a tool says, or why it did not do it.
fn tool(server: &Server, name: &str, with: Value) -> Result<Vec<Value>, String> {
    let call = json!({"name": name, "arguments": with});
    let said = ask(server, "tools/call", call);
    let content = said["content"].as_array().unwrap().clone();
    if said["isError"] == json!(true) {
        return Err(content[0]["text"].as_str().unwrap().into());
    }
    Ok(content)
}

fn told(server: &Server, name: &str, with: Value) -> String {
    let said = tool(server, name, with).unwrap();
    said[0]["text"].as_str().unwrap().into()
}

fn told_json(server: &Server, name: &str, with: Value) -> Value {
    serde_json::from_str(&told(server, name, with)).unwrap()
}

fn drawn(said: &Value) -> Picture {
    assert_eq!(said["mimeType"], "image/jpeg", "{said}");
    Picture::open(
        BASE64_STANDARD
            .decode(said["data"].as_str().unwrap())
            .unwrap(),
    )
}

fn sunday() -> Value {
    json!({"day": "2027-01-03"})
}

fn kazen(more: Value) -> Value {
    let mut with = json!({"day": "2027-01-03", "scene": "kazen"});
    let Value::Object(more) = more else {
        panic!("{more}");
    };
    with.as_object_mut().unwrap().extend(more);
    with
}

#[test]
fn an_ai_sees_what_there_is_to_choose() {
    let dir = folder();
    let server = Server::start(dir.path());
    let about = json!({
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"},
    });
    let about = ask(&server, "initialize", about);
    assert_eq!(about["serverInfo"]["name"], "wall-bridge");
    let how = about["instructions"].as_str().unwrap();
    let tools = ask(&server, "tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap().iter();
    let mut names: Vec<_> = tools.map(|one| one["name"].as_str().unwrap()).collect();
    names.sort();
    let all = [
        "change_layers",
        "change_scene",
        "change_style",
        "choose",
        "draw_scene",
        "draw_wall",
        "films",
        "forms",
        "scene",
        "scenes",
        "senders",
        "show_films",
        "shows",
        "stage",
        "styles",
    ];
    assert_eq!(names, all);
    assert!(how.contains("`draw_scene`"), "{how}");

    // This computer has no library for it.
    let why = tool(&server, "senders", json!({})).unwrap_err();
    assert!(why.contains("[ndi]"), "{why}");

    let stage = told_json(&server, "stage", json!({}));
    assert_eq!(stage["size"], json!([2580.0, 360.0]));
    assert_eq!(stage["panel"][1]["name"], "stred");

    let scenes = told_json(&server, "scenes", sunday());
    let film = json!({"element": "film", "kind": "film", "value": "red.mov"});
    let text = json!({"element": "nazov", "kind": "text", "value": "", "style": "nadpis"});
    let all = json!({
        "day": "2027-01-03",
        "scenes": [
            {"scene": "modra", "name": "Modrá", "choices": []},
            {"scene": "kazen", "name": "Kázeň", "choices": [film, text]},
        ],
        "troubles": [],
    });
    assert_eq!(scenes, all);
    assert_eq!(told(&server, "films", json!({})), "green.mov\nred.mov");
    let green = json!({"words": "MOV gre"});
    assert_eq!(told(&server, "films", green), "green.mov");
    let films = json!({"names": ["green.mov", "blue.mov"]});
    let films = tool(&server, "show_films", films).unwrap();
    assert_eq!(films[0]["text"], "green.mov");
    assert!(drawn(&films[1]).is(600, 90, GREEN));
    assert_eq!(films[3]["text"], "there is no film \"blue.mov\"");
    for (count, is_drawn) in [(12, true), (13, false)] {
        let many = json!({"names": vec!["blue.mov"; count]});
        assert_eq!(tool(&server, "show_films", many).is_ok(), is_drawn);
    }
    server.end();
}

#[test]
fn an_ai_prepares_a_day_and_the_wall_stays_as_it_is() {
    let dir = folder();
    let server = Server::start(dir.path());
    server.done("start", kazen(json!({})));
    server.wall(RED);

    // How it would be, with letters that are not saved either.
    let before = told_json(&server, "scenes", sunday());
    let styles = told_json(&server, "styles", json!({}));
    assert_eq!(styles["fonts"], json!(["Anton-Regular.ttf"]));
    let was = &styles["styles"]["nadpis"];
    let mut small = was.clone();
    small["size"] = json!(60.0);
    let values = json!({"film": "green.mov", "nazov": "MIER"});
    let draw = kazen(json!({"values": values}));
    let large = drawn(&tool(&server, "draw_scene", draw).unwrap()[0]);
    assert!(large.is(100, 90, GREEN));
    let draw = kazen(json!({"values": values, "styles": {"nadpis": small}}));
    let less = tool(&server, "draw_scene", draw).unwrap();
    assert_eq!(less.len(), 1, "nothing of it is missing");
    let [less, large] = [drawn(&less[0]), large].map(|one| one.letters());
    assert!(less > 0 && less < large / 4, "{less} {large}");
    assert_eq!(told_json(&server, "scenes", sunday()), before);

    let choose = |element: &str, value: &str, was: Option<&str>| {
        let with = kazen(json!({"element": element, "value": value, "was": was}));
        tool(&server, "choose", with).map(|said| said[0]["text"].clone())
    };
    assert_eq!(choose("film", "green.mov", None).unwrap(), "Saved.");
    assert_eq!(choose("nazov", "MIER", None).unwrap(), "Saved.");
    let why = choose("nazov", "POKOJ", None).unwrap_err();
    assert_eq!(why, "somebody has changed it meanwhile to \"MIER\"");
    let why = choose("film", "blue.mov", Some("green.mov")).unwrap_err();
    assert_eq!(why, "there is no film \"blue.mov\"");
    let why = choose("obraz", "green.mov", None).unwrap_err();
    assert!(why.contains("\"obraz\""), "{why}");
    let later = told_json(&server, "scenes", json!({"day": "2027-01-10"}));
    let film = json!({
        "element": "film", "kind": "film", "value": "green.mov", "chosen": "green.mov",
        "from": "2027-01-03",
    });
    assert_eq!(later["scenes"][1]["choices"][0], film);

    let change = |to: &Value| {
        let with = json!({"style": "nadpis", "to": to, "was": was});
        tool(&server, "change_style", with)
    };
    change(&small).unwrap();
    let now = told_json(&server, "styles", json!({}));
    assert_eq!(now["styles"]["nadpis"], small);
    let why = change(was).unwrap_err();
    assert!(
        why.starts_with("somebody has changed it meanwhile"),
        "{why}"
    );

    // All this time the wall was as it is, and has what is new when people say so.
    let wall = tool(&server, "draw_wall", json!({})).unwrap();
    assert!(drawn(&wall[0]).is(600, 90, RED));
    assert_eq!(server.state()["on"]["isBehind"], true);
    server.end();
}

#[test]
fn what_an_ai_cannot_have_is_said() {
    let dir = folder();
    let server = Server::start(dir.path());
    let no = |with: Value| tool(&server, "draw_scene", with).unwrap_err();
    let day = no(json!({"day": "nedela", "scene": "kazen"}));
    assert!(day.contains("\"nedela\""), "{day}");
    let scene = no(json!({"day": "2027-01-03", "scene": "krst"}));
    assert_eq!(scene, "there is no scene \"krst\"");
    let film = no(kazen(json!({"values": {"film": "blue.mov"}})));
    assert_eq!(film, "there is no film \"blue.mov\"");
    let style = no(kazen(json!({"styles": {"nadpis": {"size": 3}}})));
    assert!(style.starts_with("this is no style"), "{style}");
    let good = json!({"font": "Anton-Regular.ttf", "size": 60});
    let style = no(kazen(json!({"styles": {"iny": good}})));
    assert_eq!(style, "there is no style \"iny\"");

    // A text can be drawn without its font, but not as people will see it.
    let other = json!({"font": "Lost.ttf", "size": 60});
    let draw = json!({"values": {"nazov": "MIER"}, "styles": {"nadpis": other}});
    let said = tool(&server, "draw_scene", kazen(draw)).unwrap();
    assert!(drawn(&said[0]).is(100, 90, RED));
    assert!(said[1]["text"].as_str().unwrap().contains("missing"));

    // No page of somebody else gets in.
    let foreign = ureq::post(format!("http://{}/mcp", server.address));
    let foreign = foreign.header("origin", "https://example.com");
    let refused = foreign.send_json(json!({}));
    assert!(
        matches!(refused, Err(ureq::Error::StatusCode(403))),
        "{refused:?}"
    );
    server.end();
}

#[test]
fn an_ai_makes_a_scene_when_it_is_asked_to() {
    let dir = folder();
    let server = Server::start(dir.path());
    let forms = told_json(&server, "forms", json!({}));
    let of_element = &forms["scene"]["$defs"]["Element"]["properties"];
    assert!(of_element["gives_way"].is_object(), "{forms}");
    assert!(forms["style"]["properties"]["size"].is_object());

    let scene = |key: &str| tool(&server, "scene", json!({"scene": key}));
    let was = told_json(&server, "scene", json!({"scene": "modra"}));
    assert_eq!(was["name"], "Modrá");
    assert_eq!(scene("krst").unwrap_err(), "there is no scene \"krst\"");
    let style = json!({"font": "Anton-Regular.ttf", "size": 200});
    let krst = json!({
        "name": "Krst",
        "element": [
            {"name": "farba", "colour": "#00ff00", "place": [0, 0, 2580, 360]},
            {"name": "text", "text": "KRST", "style": "krst", "place": [860, 0, 860, 360]},
        ],
    });
    let with = |more: Value| {
        let mut with = json!({"day": "2027-01-03", "scene": "krst"});
        with.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        with
    };
    let draw = with(json!({"to": krst, "styles": {"krst": style}}));
    let view = tool(&server, "draw_scene", draw).unwrap();
    let picture = drawn(&view[0]);
    assert!(picture.is(100, 90, GREEN) && picture.letters() > 1000);

    // The scene needs the style, so that comes first.
    let make = json!({"scene": "krst", "to": krst});
    let why = tool(&server, "change_scene", make.clone()).unwrap_err();
    assert!(why.contains("„krst“"), "{why}");
    let style = json!({"style": "krst", "to": style});
    tool(&server, "change_style", style).unwrap();
    tool(&server, "change_scene", make).unwrap();
    let saved = told_json(&server, "scene", json!({"scene": "krst"}));
    assert_eq!(saved["element"][1]["text"], "KRST");
    let bad = json!({"scene": "krst", "to": {"meno": "x"}, "was": saved});
    let why = tool(&server, "change_scene", bad).unwrap_err();
    assert!(why.starts_with("this is no scene"), "{why}");
    let away = json!({"scene": "krst", "was": saved});
    tool(&server, "change_scene", away).unwrap();
    assert!(scene("krst").is_err());
    server.end();
}

#[test]
fn an_ai_sees_a_moment_of_what_moves() {
    let dir = folder();
    let server = Server::start(dir.path());
    let goes = json!({"of": "right", "from": 0, "to": 2580, "time": 10, "how": "once"});
    let to = json!({
        "name": "Ide",
        "element": [{
            "name": "a", "colour": "#00ff00", "place": [0, 0, 2580, 360], "move": [goes],
        }],
    });
    let green = |at: Value| {
        let draw = json!({"day": "2027-01-03", "scene": "ide", "to": to, "at": at});
        let drawn = drawn(&tool(&server, "draw_scene", draw).unwrap()[0]);
        [10, 1260].map(|x| drawn.is(x, 90, GREEN))
    };
    assert_eq!(green(Value::Null), [true, true]);
    assert_eq!(green(json!(0)), [true, true]);
    assert_eq!(green(json!(5)), [false, true]);
    assert_eq!(green(json!(20)), [false, false]);
    server.end();
}

#[test]
fn an_ai_makes_layers_and_puts_scenes_into_them() {
    let dir = folder();
    let server = Server::start(dir.path());
    let names = json!({"key": "mena", "name": "Mená"});
    let made = json!({"to": [names]});
    tool(&server, "change_layers", made.clone()).unwrap();
    // Nobody takes away what somebody else has made.
    let other = json!({"to": [{"key": "loga", "name": "Logá"}]});
    assert!(tool(&server, "change_layers", other).is_err());
    let was = told_json(&server, "scene", json!({"scene": "modra"}));
    let mut to = was.clone();
    to["layer"] = json!("mena");
    let change = json!({"scene": "modra", "to": to, "was": was});
    tool(&server, "change_scene", change).unwrap();
    let told = told_json(&server, "scenes", sunday());
    assert_eq!(told["layers"], json!([names]));
    let scenes = told["scenes"].as_array().unwrap().iter();
    let layers: Vec<_> = scenes.map(|one| one.get("layer")).collect();
    assert_eq!(layers, [Some(&json!("mena")), None]);
    // Its scene would be in none.
    let why = tool(&server, "change_layers", json!({"to": [], "was": [names]})).unwrap_err();
    assert!(why.contains("Modrá") || why.contains("modra"), "{why}");
    // One that only others show.
    let aside = json!({"key": "zdroj", "name": "Zdroj", "aside": true});
    let change = json!({"to": [aside, names], "was": [names]});
    tool(&server, "change_layers", change).unwrap();
    let told = told_json(&server, "scenes", sunday());
    assert_eq!(told["layers"], json!([aside, names]));
    server.end();
}

#[test]
fn an_ai_prepares_a_show_that_is_not_on_the_wall() {
    let dir = folder();
    let server = Server::start(dir.path());
    let show = json!({"key": "goodfest", "name": "Goodfest", "copy": true});
    server.done("newShow", show);
    let shows = told_json(&server, "shows", json!({}));
    let all = json!([{"key": "sala", "name": "Sála"}, {"key": "goodfest", "name": "Goodfest"}]);
    assert_eq!(shows, json!({"wall": "sala", "shows": all}));

    let values = json!({"element": "film", "value": "green.mov", "show": "goodfest"});
    told(&server, "choose", kazen(values));
    let film = |show: Value| {
        let mut with = sunday();
        with["show"] = show;
        told_json(&server, "scenes", with)["scenes"][1]["choices"][0]["value"].clone()
    };
    assert_eq!(film(json!("goodfest")), "green.mov");
    assert_eq!(
        [film(Value::Null), film(json!("sala"))],
        ["red.mov", "red.mov"]
    );
    let drawn_in = |show: &str| {
        let said = tool(&server, "draw_scene", kazen(json!({"show": show})));
        drawn(&said.unwrap()[0]).at(100, 90)
    };
    assert_ne!(drawn_in("goodfest"), drawn_in("sala"));

    // Every tool takes the one that is meant.
    let to = json!({"name": "Len tu"});
    let change = json!({"scene": "len-tu", "to": to, "show": "goodfest"});
    told(&server, "change_scene", change);
    let scene = json!({"scene": "len-tu", "show": "goodfest"});
    assert_eq!(told_json(&server, "scene", scene)["name"], "Len tu");
    let why = tool(&server, "scene", json!({"scene": "len-tu"})).unwrap_err();
    assert_eq!(why, "there is no scene \"len-tu\"");
    let layers = json!({"to": [{"key": "loga", "name": "Logá"}], "show": "goodfest"});
    told(&server, "change_layers", layers);
    let style = json!({"font": "Anton-Regular.ttf", "size": 60});
    let change = json!({"style": "maly", "to": style, "show": "goodfest"});
    told(&server, "change_style", change);
    let styles = |show: &str| {
        let styles = told_json(&server, "styles", json!({"show": show}));
        styles["styles"].as_object().unwrap().len()
    };
    assert_eq!([styles("goodfest"), styles("sala")], [2, 1]);
    let why = tool(&server, "stage", json!({"show": "nic"})).unwrap_err();
    assert_eq!(why, "there is no show \"nic\"");
    server.end();
}
