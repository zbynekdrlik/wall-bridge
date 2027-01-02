//! The files of the wall, in a real folder.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;
use wall_core::{Change, Colour, Day, Layer, Layout, Scene, Source, Style, Swap};
use wall_server::sources::Sources;
use wall_server::store::{Book, Came, Kept, Last, SaveError, Store, Trouble};

const LOOK: &str = "seam = 10\n[style.nadpis]\nfont = \"a.ttf\"\nsize = 90\n";
const UVITANIE: &str = "name = \"Uvítanie\"\norder = 20\n\
    [[element]]\nname = \"film\"\nfile = \"a.mov\"\nplace = [0, 0, 2580, 360]\nprepared = true\n\
    [[element]]\nname = \"nadpis\"\ntext = \"VITAJTE\"\nstyle = \"nadpis\"\nplace = [0, 0, 860, 360]\nprepared = true\n\
    [[element]]\nname = \"meno\"\ntext = \"\"\nstyle = \"nadpis\"\nplace = [0, 300, 860, 60]\nprepared = true\n";

fn day(text: &str) -> Day {
    text.parse().unwrap()
}

fn folder() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in ["scenes", "days", "media"] {
        fs::create_dir(dir.path().join(name)).unwrap();
    }
    fs::write(dir.path().join("look.toml"), LOOK).unwrap();
    fs::write(dir.path().join("scenes/uvitanie.toml"), UVITANIE).unwrap();
    fs::write(dir.path().join("media/a.mov"), "film").unwrap();
    dir
}

/// What a fresh start finds for the title of 3.1.
fn title(dir: &Path) -> Option<String> {
    let book = Store::open(dir).unwrap().now();
    let chosen = book.days.chosen(day("2027-01-03"), "uvitanie", "nadpis")?;
    Some(chosen.value.into())
}

fn choose(store: &Store, element: &str, value: &str, was: Option<&str>) -> Result<(), SaveError> {
    store.choose(day("2027-01-03"), "uvitanie", element, value, was)
}

fn swap<T>(to: Option<T>, was: Option<T>) -> [(String, Swap<T>); 1] {
    [("nadpis".into(), Swap { to, was })]
}

fn restyle(store: &Store, to: Option<&Style>, was: Option<&Style>) -> Result<(), SaveError> {
    store.change(&Change {
        styles: swap(to.cloned(), was.cloned()).into(),
        ..Change::default()
    })
}

fn old(dir: &Path, begin: &str) -> Vec<String> {
    let names = fs::read_dir(dir.join("old")).unwrap();
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.filter(|name| name.starts_with(begin)).collect();
    names.sort();
    names
}

#[test]
fn a_folder_is_read_as_it_is() {
    let dir = folder();
    fs::write(
        dir.path().join("scenes/blank.toml"),
        "name = \"Čierna\"\norder = 10\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("days/2026-12-27.toml"),
        "[uvitanie]\nnadpis = \"X\"\n",
    )
    .unwrap();
    for (name, is_medium) in [
        ("b.PNG", true),
        ("c.jpg", true),
        ("n.txt", false),
        (".d.mov", false),
    ] {
        fs::write(dir.path().join("media").join(name), "x").unwrap();
        let book = Store::open(dir.path()).unwrap().now();
        assert_eq!(
            book.media.iter().any(|medium| medium == name),
            is_medium,
            "{name}"
        );
    }
    let book = Store::open(dir.path()).unwrap().now();
    assert_eq!(book.troubles, []);
    assert_eq!(book.look.seam, 10.0);
    let names: Vec<_> = book
        .in_order()
        .map(|(key, scene)| (key, scene.name.as_str()))
        .collect();
    assert_eq!(names, [("blank", "Čierna"), ("uvitanie", "Uvítanie")]);
    assert_eq!(title(dir.path()).as_deref(), Some("X"));
}

/// The first start ever: the folders are made, and nothing is there.
#[test]
fn an_empty_folder_is_a_beginning() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("wall");
    let book = Store::open(&home).unwrap().now();
    assert!(book.scenes.is_empty() && book.media.is_empty());
    assert_eq!(book.troubles.len(), 0, "{:?}", book.troubles);
    for name in ["scenes", "days", "media", "fonts", "old"] {
        assert!(home.join(name).is_dir(), "{name}");
    }
}

#[test]
fn what_is_chosen_is_there_after_a_new_start() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let mut changes = store.changes();
    choose(&store, "nadpis", "POKOJ VÁM", None).unwrap();
    assert!(changes.has_changed().unwrap());
    let book = changes.borrow_and_update().clone();
    let chosen = book
        .days
        .chosen(day("2027-01-03"), "uvitanie", "nadpis")
        .unwrap();
    assert_eq!(chosen.value, "POKOJ VÁM");
    assert_eq!(title(dir.path()).as_deref(), Some("POKOJ VÁM"));
}

#[test]
fn two_people_who_write_the_same_field_are_told() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    choose(&store, "nadpis", "PRVÝ", None).unwrap();
    // The second one still saw an empty field.
    let refused = choose(&store, "nadpis", "DRUHÝ", None).unwrap_err();
    assert!(
        matches!(&refused, SaveError::Changed(now) if now == "PRVÝ"),
        "{refused:?}"
    );
    assert!(refused.to_string().contains("PRVÝ"));
    // Another element is another matter.
    choose(&store, "film", "a.mov", None).unwrap();
    choose(&store, "nadpis", "DRUHÝ", Some("PRVÝ")).unwrap();
    assert_eq!(title(dir.path()).as_deref(), Some("DRUHÝ"));
    // What was seen can also be from the Sunday before.
    fs::write(
        dir.path().join("days/2026-12-27.toml"),
        "[uvitanie]\nmeno = \"Z MINULA\"\n",
    )
    .unwrap();
    store.look_again();
    let other = |was| store.choose(day("2027-01-03"), "uvitanie", "meno", "NOVÉ", was);
    assert!(matches!(other(None), Err(SaveError::Changed(_))));
}

#[test]
fn only_what_a_scene_lets_people_prepare_can_be_chosen() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let on = day("2027-01-03");
    for (scene, element) in [
        ("uvitanie", "logo"),
        ("iná", "nadpis"),
        ("../look", "nadpis"),
        // A film that is not there.
        ("uvitanie", "film"),
    ] {
        let refused = store.choose(on, scene, element, "x", None).unwrap_err();
        assert!(
            matches!(refused, SaveError::Nothing(..)),
            "{scene} {element}: {refused:?}"
        );
    }
    assert!(!dir.path().join("days/2027-01-03.toml").exists());
}

#[test]
fn a_style_is_changed_and_the_rest_of_the_look_stays() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let was = store.now().look.styles["nadpis"].clone();
    let yellow = Style {
        colour: Colour([255, 255, 0]),
        ..was.clone()
    };
    restyle(&store, Some(&yellow), Some(&was)).unwrap();
    let small = Style {
        size: 9.0,
        ..was.clone()
    };
    let late = restyle(&store, Some(&small), Some(&was)).unwrap_err();
    assert!(matches!(late, SaveError::Behind(_)), "{late:?}");
    let look = Store::open(dir.path()).unwrap().now().look.clone();
    assert_eq!((look.seam, &look.styles["nadpis"]), (10.0, &yellow));
}

/// A file that somebody has changed is not replaced by that of a new version.
#[test]
fn a_new_version_brings_its_look_and_what_people_changed_stays() {
    let dir = folder();
    let look = dir.path().join("look.toml");
    let store = Store::open(dir.path()).unwrap();
    let was = store.now().look.styles["nadpis"].clone();
    let large = Style {
        size: 99.0,
        ..was.clone()
    };
    restyle(&store, Some(&large), Some(&was)).unwrap();
    assert_eq!(fs::read_to_string(&look).unwrap(), LOOK);
    let newer =
        LOOK.replace("seam = 10", "seam = 20") + "[style.vers]\nfont = \"b.ttf\"\nsize = 50\n";
    fs::write(&look, newer).unwrap();
    store.look_again();
    let now = store.now().look.clone();
    assert_eq!((now.seam, &now.styles["nadpis"]), (20.0, &large));
    assert_eq!(now.styles["vers"].size, 50.0);
    // When their file breaks what was in it goes on.
    let styles = dir.path().join("styles.toml");
    let good = fs::read_to_string(&styles).unwrap();
    fs::write(&styles, "[nad").unwrap();
    store.look_again();
    assert_eq!(store.now().look.styles["nadpis"], large);
    fs::write(&styles, good).unwrap();
    store.look_again();
    // Who changes it back has the style of the version again, also the one of the next.
    restyle(&store, Some(&was), Some(&large)).unwrap();
    fs::write(&look, LOOK.replace("size = 90", "size = 70")).unwrap();
    store.look_again();
    assert_eq!(store.now().look.styles["nadpis"].size, 70.0);
}

#[test]
fn the_file_before_is_kept_and_thirty_of_them() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    choose(&store, "nadpis", "0", None).unwrap();
    assert_eq!(old(dir.path(), "days-"), [""; 0]);
    for round in 1..=33 {
        let was = (round - 1).to_string();
        choose(&store, "nadpis", &round.to_string(), Some(&was)).unwrap();
    }
    let kept = old(dir.path(), "days-2027-01-03.");
    assert_eq!(kept.len(), 30);
    let read = |name: &String| fs::read_to_string(dir.path().join("old").join(name)).unwrap();
    assert!(read(&kept[0]).contains("\"3\""), "{}", read(&kept[0]));
    assert!(read(&kept[29]).contains("\"32\""), "{}", read(&kept[29]));
    assert!(
        !fs::read_dir(dir.path().join("days")).unwrap().any(|entry| {
            entry
                .unwrap()
                .path()
                .extension()
                .is_none_or(|end| end != "toml")
        })
    );
}

#[test]
fn two_versions_of_the_same_moment_are_both_kept() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    choose(&store, "nadpis", "PRVÝ", None).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    for at in now.as_millis()..now.as_millis() + 900 {
        let name = format!("old/days-2027-01-03.{at:013}.toml");
        fs::write(dir.path().join(name), "").unwrap();
    }
    choose(&store, "nadpis", "DRUHÝ", Some("PRVÝ")).unwrap();
    let kept = old(dir.path(), "days-2027-01-03.");
    let text = fs::read_to_string(dir.path().join("old").join(&kept[29])).unwrap();
    assert!(text.contains("PRVÝ"), "{text:?}");
}

#[test]
fn only_what_is_newly_wrong_is_news() {
    let trouble = |file: &str| Trouble {
        file: file.into(),
        what: "zle".into(),
    };
    let book = |files: &[&str]| Book {
        troubles: files.iter().map(|file| trouble(file)).collect(),
        ..Default::default()
    };
    let now = book(&["a", "b"]);
    let news: Vec<_> = now.news(&book(&["a", "c"])).cloned().collect();
    assert_eq!(news, [trouble("b")]);
}

#[test]
fn a_file_that_cannot_be_read_is_told_and_one_that_is_gone_is_not() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    // No text at all.
    fs::write(dir.path().join("look.toml"), [0xff, 0xfe, 0x00]).unwrap();
    store.look_again();
    let book = store.now();
    assert!(book.troubles.iter().any(|one| one.file == "look.toml"));
    assert_eq!(book.look.styles.len(), 1);
    fs::remove_file(dir.path().join("look.toml")).unwrap();
    store.look_again();
    let book = store.now();
    assert!(!book.troubles.iter().any(|one| one.file == "look.toml"));
    assert_eq!(book.look.styles.len(), 0);
}

#[test]
fn a_broken_file_leaves_the_last_good_one() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let scene = dir.path().join("scenes/uvitanie.toml");
    fs::write(&scene, "name = \"Uvítanie\"\nstlye = 1\n").unwrap();
    store.look_again();
    let book = store.now();
    assert_eq!(book.scenes["uvitanie"].elements.len(), 3);
    let [trouble] = &book.troubles[..] else {
        panic!("{:?}", book.troubles)
    };
    assert_eq!(trouble.file, "scenes/uvitanie.toml");
    assert!(trouble.what.contains("stlye"), "{}", trouble.what);
    // So it is with the other programs.
    let sources = dir.path().join("sources.toml");
    fs::write(&sources, "presenter = \"ws://a\"").unwrap();
    store.look_again();
    fs::write(&sources, "presenter = 1").unwrap();
    store.look_again();
    let book = store.now();
    assert_eq!(book.sources.presenter.as_deref(), Some("ws://a"));
    assert_eq!(book.troubles.len(), 2);
    fs::remove_file(sources).unwrap();
    // It is made right again.
    fs::write(&scene, UVITANIE.replace("VITAJTE", "AHOJTE")).unwrap();
    store.look_again();
    assert_eq!(store.now().troubles, []);
    let title = &store.now().scenes["uvitanie"].elements[1].source;
    assert_eq!(*title, Source::Text("AHOJTE".into()));
}

/// The program starts while a file is broken: what was there before the last save counts.
#[test]
fn a_file_that_is_broken_at_the_start_comes_from_the_old_ones() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    for (value, was) in [("1", None), ("2", Some("1")), ("3", Some("2"))] {
        choose(&store, "nadpis", value, was).unwrap();
    }
    let was = store.now().look.styles["nadpis"].clone();
    let large = Style {
        size: 99.0,
        ..was.clone()
    };
    restyle(&store, Some(&large), Some(&was)).unwrap();
    drop(store);
    fs::write(dir.path().join("days/2027-01-03.toml"), "[uvit").unwrap();
    // What the page changes is in this file since 1.1.2027, and not in `look.toml` any more.
    fs::write(dir.path().join("styles.toml"), "[nad").unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.now().troubles.len(), 2);
    assert_eq!(store.now().look.styles["nadpis"], was);
    assert_eq!(title(dir.path()).as_deref(), Some("2"));
    // A broken file is never written over without being kept.
    choose(&store, "nadpis", "4", Some("2")).unwrap();
    let kept = old(dir.path(), "days-");
    let last = fs::read_to_string(dir.path().join("old").join(kept.last().unwrap())).unwrap();
    assert_eq!(last, "[uvit");
}

/// Somebody breaks a file by hand, and then the program starts anew.
#[test]
fn a_file_that_broke_while_the_program_ran_is_good_again_after_a_restart() {
    let dir = folder();
    let sources = dir.path().join("sources.toml");
    fs::write(&sources, "presenter = \"ws://a\"\n").unwrap();
    let store = Store::open(dir.path()).unwrap();
    fs::write(&sources, "presenter = ").unwrap();
    fs::write(dir.path().join("scenes/uvitanie.toml"), "name = ").unwrap();
    for _ in 0..3 {
        store.look_again();
    }
    let was = store.now();
    drop(store);
    let book = Store::open(dir.path()).unwrap().now();
    assert_eq!(book.scenes, was.scenes);
    assert_eq!(book.sources.presenter.as_deref(), Some("ws://a"));
    assert_eq!(book.troubles.len(), 2);
    // Once, and not every two seconds.
    assert_eq!(old(dir.path(), "scenes-uvitanie.").len(), 1);
}

#[test]
fn who_saves_the_same_again_is_not_refused() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    for _ in 0..2 {
        choose(&store, "nadpis", "POKOJ", None).unwrap();
    }
    let was = store.now().look.styles["nadpis"].clone();
    let large = Style {
        size: 99.0,
        ..was.clone()
    };
    for _ in 0..2 {
        restyle(&store, Some(&large), Some(&was)).unwrap();
    }
    assert_eq!(store.now().look.styles["nadpis"], large);
}

#[test]
fn what_is_wrong_in_a_scene_is_told_and_the_scene_is_there() {
    let dir = folder();
    fs::write(dir.path().join("look.toml"), "seam = 10\n").unwrap();
    fs::write(dir.path().join("days/nedela.toml"), "").unwrap();
    let book = Store::open(dir.path()).unwrap().now();
    assert!(book.scenes.contains_key("uvitanie"));
    let files: Vec<_> = book
        .troubles
        .iter()
        .map(|trouble| trouble.file.as_str())
        .collect();
    // Two texts of the scene have no style now.
    let scene = "scenes/uvitanie.toml";
    assert_eq!(files, [scene, scene, "days/nedela.toml"]);
    assert!(
        book.troubles[0].what.contains("nadpis"),
        "{}",
        book.troubles[0].what
    );
}

#[test]
fn a_change_by_hand_is_seen_and_nothing_else_is_told() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let mut changes = store.changes();
    store.look_again();
    assert!(!changes.has_changed().unwrap());
    fs::write(dir.path().join("scenes/nova.toml"), "name = \"Nová\"\n").unwrap();
    store.look_again();
    assert!(changes.has_changed().unwrap());
    assert!(changes.borrow_and_update().scenes.contains_key("nova"));
    fs::remove_file(dir.path().join("scenes/nova.toml")).unwrap();
    fs::write(dir.path().join("media/b.mov"), "film").unwrap();
    store.look_again();
    let book = changes.borrow_and_update().clone();
    assert!(!book.scenes.contains_key("nova"));
    assert_eq!(book.media, ["a.mov", "b.mov"]);
}

#[test]
fn what_was_on_the_wall_last_is_remembered() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.kept(), Kept::default());
    let last = |scene: &str, of: &str, share| Last {
        scene: Some(scene.into()),
        day: Some(day(of)),
        share,
    };
    let mut kept = Kept::default();
    for (scene, of) in [("uvitanie", "2027-01-03"), ("kazen", "2027-01-10")] {
        *kept.of("") = last(scene, of, 1.0);
        store.keep(&kept).unwrap();
        assert_eq!(Store::open(dir.path()).unwrap().kept(), kept);
    }
    // Version 2.0 wrote the same, and knew no layers.
    let text = fs::read_to_string(dir.path().join("now.toml")).unwrap();
    let first = "scene = \"kazen\"\nday = \"2027-01-10\"\n";
    assert_eq!(text, format!("{first}share = 1.0\n"));
    fs::write(dir.path().join("now.toml"), first).unwrap();
    assert_eq!(store.kept(), kept);
    *kept.of("mena") = last("oksana", "2027-01-03", 0.5);
    kept.of("loga").share = 0.0;
    store.keep(&kept).unwrap();
    let mut again = store.kept();
    assert_eq!(again, kept);
    assert_eq!(again.of("loga").scene, None);
    assert_eq!(again.of("iná"), &Last::default());
    // It is no work of people, so there are no old versions of it, and it is no trouble.
    assert_eq!(fs::read_dir(dir.path().join("old")).unwrap().count(), 0);
    fs::write(dir.path().join("now.toml"), "scene = ").unwrap();
    assert_eq!(store.kept(), Kept::default());
    assert_eq!(store.now().troubles, []);
}

#[test]
fn layers_are_in_a_file_of_their_own_and_a_broken_one_takes_none_away() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.now().layers, []);
    let layer = |key: &str, name: &str| Layer {
        key: key.into(),
        name: name.into(),
        ..Layer::default()
    };
    let scene = store.now().scenes["uvitanie"].clone();
    let in_layer = Scene {
        layer: "mena".into(),
        ..scene.clone()
    };
    let scenes = [(
        "uvitanie".into(),
        Swap {
            to: Some(in_layer.clone()),
            was: Some(scene),
        },
    )];
    let change = |to: Vec<Layer>, was: Vec<Layer>| Change {
        scenes: scenes.clone().into(),
        layers: Some(Swap {
            to: Some(to),
            was: Some(was),
        }),
        ..Change::default()
    };
    // A scene cannot be put into a layer that is not there.
    let wrong = store.change(&Change {
        layers: None,
        ..change(vec![], vec![])
    });
    assert!(matches!(wrong, Err(SaveError::Unfit(_))), "{wrong:?}");
    let wrong = store.change(&change(vec![layer("mena", " ")], vec![]));
    assert!(matches!(wrong, Err(SaveError::Unfit(_))), "{wrong:?}");
    assert!(!dir.path().join("show.toml").exists());

    let layers = vec![layer("mena", "Mená"), layer("loga", "Logá")];
    store.change(&change(layers.clone(), vec![])).unwrap();
    let book = Store::open(dir.path()).unwrap().now();
    assert_eq!((&book.layers, &book.troubles), (&layers, &vec![]));
    assert_eq!(book.scenes["uvitanie"], in_layer);
    let text = fs::read_to_string(dir.path().join("show.toml")).unwrap();
    assert!(text.starts_with("[[layer]]\nkey = \"mena\"\n"), "{text}");
    // Somebody else was faster.
    let late = store.change(&change(vec![layer("iná", "Iná")], vec![]));
    assert!(matches!(late, Err(SaveError::Behind(_))), "{late:?}");

    let twice = format!("{text}[[layer]]\nkey = \"mena\"\nname = \"Druhé\"\n");
    for broken in ["[[layer", &twice] {
        fs::write(dir.path().join("show.toml"), broken).unwrap();
        store.look_again();
        let book = store.now();
        assert_eq!(book.layers, layers);
        assert_eq!(book.troubles.len(), 1);
        assert_eq!(book.troubles[0].file, "show.toml");
    }
    fs::write(dir.path().join("show.toml"), "").unwrap();
    store.look_again();
    let book = store.now();
    assert_eq!(book.layers, []);
    assert_eq!(book.troubles[0].file, "scenes/uvitanie.toml");
}

#[test]
fn every_program_that_the_scenes_show_is_in_the_sources_that_come_with_them() {
    let wall = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/wall");
    let read = |path: &Path| fs::read_to_string(path).unwrap();
    let sources: Sources = toml::from_str(&read(&wall.join("sources.toml"))).unwrap();
    for address in [sources.presenter, sources.songplayer] {
        assert!(address.unwrap().starts_with("ws://"));
    }
    let mut names = BTreeSet::new();
    for file in fs::read_dir(wall.join("scenes")).unwrap() {
        let scene: Scene = toml::from_str(&read(&file.unwrap().path())).unwrap();
        names.extend(
            scene
                .elements
                .into_iter()
                .filter_map(|one| match one.source {
                    Source::Live(name) => Some(name),
                    _ => None,
                }),
        );
    }
    assert!(names.into_iter().eq(sources.pictures.into_keys()));
}

/// On a computer where nobody has changed anything yet.
#[test]
fn what_comes_with_the_program_is_a_show_without_any_trouble() {
    let dir = folder();
    let wall = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/wall");
    fs::create_dir_all(dir.path().join("scenes")).unwrap();
    for from in ["", "scenes"] {
        for file in fs::read_dir(wall.join(from)).unwrap() {
            let file = file.unwrap();
            if file.path().is_file() {
                fs::copy(file.path(), dir.path().join(from).join(file.file_name())).unwrap();
            }
        }
    }
    let book = Store::open(dir.path()).unwrap().now();
    let troubles: Vec<_> = book.troubles.iter().map(|one| &one.what).collect();
    assert!(troubles.is_empty(), "{troubles:?}");
    let layers: Vec<&str> = book.layers.iter().map(|one| one.key.as_str()).collect();
    assert_eq!(layers, ["kontent", "songs", "verse"]);
    // The composition of the hall is so much darker than its films.
    assert_eq!(book.stage.outputs[0].tone.brightness, 0.85);
}

/// A stage without the left screen.
fn smaller() -> Layout {
    let mut stage = Layout::default();
    stage.panels.remove(0);
    stage
}

#[test]
fn the_stage_is_the_hall_until_there_is_another_one() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let hall = Layout::default();
    assert_eq!(*store.now().stage, hall);
    store.stand(smaller(), &hall, &BTreeMap::new()).unwrap();
    assert_eq!(*store.now().stage, smaller());
    assert_eq!(*Store::open(dir.path()).unwrap().now().stage, smaller());
    // Who saw another one is told, and who wants what is there already is not.
    let late = store.stand(hall.clone(), &hall, &BTreeMap::new());
    assert!(matches!(late, Err(SaveError::Changed(_))), "{late:?}");
    store.stand(smaller(), &hall, &BTreeMap::new()).unwrap();
    store
        .stand(hall.clone(), &smaller(), &BTreeMap::new())
        .unwrap();
    assert_eq!(*store.now().stage, hall);
    assert_eq!(old(dir.path(), "stage").len(), 1);
    // The hall again, also when its file is gone.
    fs::remove_file(dir.path().join("stage.toml")).unwrap();
    store.look_again();
    assert_eq!(*store.now().stage, hall);
}

#[test]
fn a_stage_that_cannot_be_drawn_never_takes_the_place_of_a_good_one() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    store
        .stand(smaller(), &Layout::default(), &BTreeMap::new())
        .unwrap();
    let mut beside = smaller();
    beside.panels[0].to[0].at.left = 2580.0;
    let refused = store.stand(beside.clone(), &smaller(), &BTreeMap::new());
    let why = "panel „stred“ je celý mimo výstupu „stena“";
    assert!(
        matches!(&refused, Err(SaveError::Unfit(is)) if is == why),
        "{refused:?}"
    );
    assert_eq!(*store.now().stage, smaller());
    // By hand it can be written, and is told.
    let text = toml::to_string(&beside).unwrap();
    fs::write(dir.path().join("stage.toml"), text).unwrap();
    store.look_again();
    let book = store.now();
    assert_eq!(*book.stage, smaller());
    let [trouble] = &book.troubles[..] else {
        panic!("{:?}", book.troubles);
    };
    assert_eq!(trouble.file, "stage.toml");
    assert!(trouble.what.contains(why), "{}", trouble.what);
    // After a restart the last good one is among the old ones.
    assert_eq!(*Store::open(dir.path()).unwrap().now().stage, smaller());
}

/// Somebody gives a panel another name, and nothing goes away from any scene.
#[test]
fn what_has_another_name_on_the_stage_has_it_in_every_scene() {
    let dir = folder();
    let scene = |on: &str| {
        format!("name = \"Logo\"\n[[element]]\nname = \"logo\"\nfile = \"a.mov\"\non = [{on}]\n")
    };
    fs::write(
        dir.path().join("scenes/logo.toml"),
        scene("\"vľavo\", \"stred\""),
    )
    .unwrap();
    let store = Store::open(dir.path()).unwrap();
    let was = Layout::default();
    let mut stage = was.clone();
    // Two change their names with each other.
    stage.panels[0].name = "stred".into();
    stage.panels[1].name = "vľavo".into();
    let names = [("stred", "vľavo"), ("vľavo", "stred")];
    let names = names.map(|(new, was)| (new.into(), was.into())).into();
    let mut beside = stage.clone();
    beside.size = [0.0; 2];
    store.stand(beside, &was, &names).unwrap_err();
    assert!(read(dir.path(), "scenes/logo.toml").ends_with(&scene("\"vľavo\", \"stred\"")));
    store.stand(stage.clone(), &was, &names).unwrap();
    // Once more, as when its answer was lost.
    store.stand(stage.clone(), &was, &names).unwrap();
    for store in [store, Store::open(dir.path()).unwrap()] {
        let book = store.now();
        assert_eq!(book.scenes["logo"].elements[0].on, ["stred", "vľavo"]);
        assert_eq!((&*book.stage, &book.troubles[..]), (&stage, &[][..]));
    }
    // A scene in which nothing is called so is not written.
    assert_eq!(read(dir.path(), "scenes/uvitanie.toml"), UVITANIE);
}

#[test]
fn a_scene_is_looked_through_with_the_stage_that_is_there() {
    let dir = folder();
    let scene =
        "name = \"Logo\"\n[[element]]\nname = \"logo\"\nfile = \"a.mov\"\non = [\"vľavo\"]\n";
    fs::write(dir.path().join("scenes/logo.toml"), scene).unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.now().troubles, []);
    store
        .stand(smaller(), &Layout::default(), &BTreeMap::new())
        .unwrap();
    let troubles = &store.now().troubles;
    assert_eq!(troubles.len(), 1, "{troubles:?}");
    assert!(troubles[0].file == "scenes/logo.toml" && troubles[0].what.contains("vľavo"));
}

/// What makes `to` out of the scenes that are there.
fn rescene(store: &Store, key: &str, to: Option<Scene>) -> Change {
    let was = store.now().scenes.get(key).cloned();
    Change {
        scenes: [(key.into(), Swap { to, was })].into(),
        ..Change::default()
    }
}

fn read(dir: &Path, file: &str) -> String {
    fs::read_to_string(dir.join(file)).unwrap()
}

#[test]
fn scenes_are_made_changed_and_taken_away() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let was = store.now().scenes["uvitanie"].clone();
    let mut now = was.clone();
    now.name = "Vitajte".into();
    now.elements.remove(2);
    let change = rescene(&store, "uvitanie", Some(now.clone()));
    store.change(&change).unwrap();
    store.change(&change).unwrap();
    let made = rescene(&store, "svadba-2", Some(was.clone()));
    store.change(&made).unwrap();
    let book = Store::open(dir.path()).unwrap().now();
    let keys: Vec<_> = book.scenes.keys().collect();
    assert_eq!(keys, ["svadba-2", "uvitanie"]);
    assert_eq!(
        (&book.scenes["uvitanie"], &book.scenes["svadba-2"]),
        (&now, &was)
    );
    // The one before is kept, as people wrote it.
    let [kept] = &old(dir.path(), "scenes-uvitanie.")[..] else {
        panic!("one old version");
    };
    assert_eq!(read(dir.path(), &format!("old/{kept}")), UVITANIE);
    // Who saw the first one does not take away the second.
    let mut late = change.clone();
    late.scenes.get_mut("uvitanie").unwrap().to = None;
    let why = store.change(&late).unwrap_err();
    assert!(matches!(&why, SaveError::Behind(key) if key == "uvitanie"));

    store.change(&rescene(&store, "uvitanie", None)).unwrap();
    for store in [store, Store::open(dir.path()).unwrap()] {
        let book = store.now();
        assert_eq!(book.scenes.keys().collect::<Vec<_>>(), ["svadba-2"]);
        assert_eq!(book.troubles, []);
    }
    // Its file is still there, or the next version of the program would bring it again.
    assert!(read(dir.path(), "scenes/uvitanie.toml").starts_with('#'));
    assert_eq!(old(dir.path(), "scenes-uvitanie.").len(), 2);
    let store = Store::open(dir.path()).unwrap();
    store
        .change(&rescene(&store, "uvitanie", Some(now)))
        .unwrap();
    assert_eq!(store.now().scenes.len(), 2);
}

#[test]
fn a_style_that_came_with_the_program_can_be_taken_away() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let was = store.now().look.styles["nadpis"].clone();
    let why = restyle(&store, None, Some(&was)).unwrap_err();
    // Two elements are written with it.
    let SaveError::Unfit(why) = why else {
        panic!("{why:?}");
    };
    assert!(why.contains("Uvítanie") && why.contains("nadpis"), "{why}");
    let mut scene = store.now().scenes["uvitanie"].clone();
    for element in &mut scene.elements[1..] {
        element.style = Some("iný".into());
    }
    let mut change = rescene(&store, "uvitanie", Some(scene));
    change.styles = swap(None, Some(was.clone())).into();
    let why = store.change(&change).unwrap_err();
    assert!(matches!(why, SaveError::Unfit(_)), "{why:?}");
    let new = Swap {
        to: Some(was.clone()),
        was: None,
    };
    change.styles.insert("iný".into(), new);
    store.change(&change).unwrap();
    for store in [store, Store::open(dir.path()).unwrap()] {
        let book = store.now();
        assert_eq!(book.look.styles.keys().collect::<Vec<_>>(), ["iný"]);
        assert_eq!(book.troubles, []);
    }
    // And it can come back.
    let store = Store::open(dir.path()).unwrap();
    restyle(&store, Some(&was), None).unwrap();
    assert_eq!(store.now().look.styles.len(), 2);
    assert!(!read(dir.path(), "styles.toml").contains("nadpis"));
}

#[test]
fn what_cannot_be_drawn_is_not_saved() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let before = store.now();
    let good = before.scenes["uvitanie"].clone();
    let unfit = |change: &Change| match store.change(change).unwrap_err() {
        SaveError::Unfit(why) => why,
        why => panic!("{why:?}"),
    };
    let why = unfit(&rescene(&store, "../look", Some(good.clone())));
    assert!(why.contains("../look"), "{why}");
    let mut twice = good.clone();
    twice.elements[1].name = "film".into();
    let why = unfit(&rescene(&store, "uvitanie", Some(twice)));
    assert_eq!(why, "scéna „Uvítanie“: dva prvky sa volajú „film“");
    let nameless = Swap {
        to: before.look.styles.get("nadpis").cloned(),
        was: None,
    };
    let why = unfit(&Change {
        styles: [(" ".into(), nameless)].into(),
        ..Change::default()
    });
    assert!(why.contains("meno"), "{why}");
    assert_eq!(store.now(), before);
    assert_eq!(old(dir.path(), ""), [""; 0]);
}

#[test]
fn what_people_chose_stays_with_an_element_that_is_called_otherwise() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    choose(&store, "nadpis", "MIER", None).unwrap();
    let mut scene = store.now().scenes["uvitanie"].clone();
    scene.elements[1].name = "titulok".into();
    let mut change = rescene(&store, "uvitanie", Some(scene));
    change.renamed = [(
        "uvitanie".into(),
        [("titulok".into(), "nadpis".into())].into(),
    )]
    .into();
    store.change(&change).unwrap();
    // The same once more, as when its answer was lost.
    store.change(&change).unwrap();
    let days = Store::open(dir.path()).unwrap().now().days.clone();
    let chosen = |element| days.chosen(day("2027-01-03"), "uvitanie", element);
    assert_eq!(chosen("titulok").map(|one| one.value), Some("MIER"));
    assert_eq!(chosen("nadpis"), None);
}

/// The program may end between two files: then the next try has to find the choice, by one name or the other.
#[test]
fn what_people_chose_has_its_new_name_before_the_scene_has_it() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    choose(&store, "nadpis", "MIER", None).unwrap();
    let mut scene = store.now().scenes["uvitanie"].clone();
    scene.elements[1].name = "titulok".into();
    let mut change = rescene(&store, "uvitanie", Some(scene));
    let names = [("titulok".into(), "nadpis".into())].into();
    change.renamed = [("uvitanie".into(), names)].into();
    let block = dir.path().join("days/2027-01-03.new");
    fs::create_dir(&block).unwrap();
    store.change(&change).unwrap_err();
    assert_eq!(old(dir.path(), "scenes-"), [""; 0]);
    fs::remove_dir(&block).unwrap();
    // The day was written, and then it ended.
    let text = "[uvitanie]\ntitulok = \"MIER\"\n";
    fs::write(dir.path().join("days/2027-01-03.toml"), text).unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.change(&change).unwrap();
    let days = store.now().days.clone();
    let chosen = days.chosen(day("2027-01-03"), "uvitanie", "titulok");
    assert_eq!(chosen.map(|one| one.value), Some("MIER"));
}

#[test]
fn a_change_that_cannot_be_written_whole_leaves_nothing_behind() {
    let dir = folder();
    let store = Store::open(dir.path()).unwrap();
    let before = store.now();
    let was = before.look.styles["nadpis"].clone();
    let large = Style {
        size: 99.0,
        ..was.clone()
    };
    let mut scene = before.scenes["uvitanie"].clone();
    scene.fade = 3.0;
    let mut change = rescene(&store, "uvitanie", Some(scene.clone()));
    let new = Swap {
        to: Some(scene),
        was: None,
    };
    change.scenes.insert("zzz".into(), new);
    change.styles = swap(Some(large), Some(was)).into();
    // The last of the files cannot be made.
    fs::create_dir(dir.path().join("scenes/zzz.new")).unwrap();
    let why = store.change(&change).unwrap_err();
    assert!(
        matches!(&why, SaveError::File(file, _) if file == "scenes/zzz.toml"),
        "{why:?}"
    );
    assert_eq!(store.now(), before);
    assert_eq!(read(dir.path(), "scenes/uvitanie.toml"), UVITANIE);
    assert!(!dir.path().join("styles.toml").exists());
    fs::remove_dir(dir.path().join("scenes/zzz.new")).unwrap();
    store.change(&change).unwrap();
    assert_eq!(store.now().scenes.len(), 2);
}

#[test]
fn a_show_that_comes_keeps_the_styles_that_there_are() {
    let any = { Store::open(folder().path()).unwrap().now() }.look.styles["nadpis"].clone();
    let dir = tempfile::tempdir().unwrap();
    let style = |size: f32| Style {
        size,
        ..any.clone()
    };
    let came = |size: f32| Came {
        styles: [("nápis".to_owned(), style(size))].into(),
        ..Came::default()
    };
    // Without any it brings the first ones, and then those that are called otherwise stay.
    came(40.0).write(dir.path()).unwrap();
    let other = Came {
        styles: [("meno".to_owned(), style(60.0))].into(),
        ..Came::default()
    };
    other.write(dir.path()).unwrap();
    came(50.0).write(dir.path()).unwrap();
    let styles: toml::Table = read(dir.path(), "styles.toml").parse().unwrap();
    let size = |name: &str| styles[name]["size"].as_float();
    assert_eq!((size("nápis"), size("meno")), (Some(50.0), Some(60.0)));
    // A file that cannot be read is not written over as if there were none.
    fs::write(dir.path().join("styles.toml"), [0xff, 0xfe]).unwrap();
    let why = came(40.0).write(dir.path()).unwrap_err();
    assert_eq!(why.kind(), std::io::ErrorKind::InvalidData);
    let left = fs::read(dir.path().join("styles.toml")).unwrap();
    assert_eq!(left, [0xff, 0xfe]);
}
