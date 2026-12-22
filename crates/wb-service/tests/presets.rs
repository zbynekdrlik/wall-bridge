//! The preset store on a real filesystem (#40).

use std::fs;
use std::path::PathBuf;
use wb_core::config::Config;
use wb_core::preset::{Preset, PresetError};
use wb_service::presets::Edit;
use wb_service::presets::{PresetStore, SaveError};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("wb-presets-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self) -> PathBuf {
        self.0.join("presets.json")
    }
    fn open(&self) -> PresetStore {
        PresetStore::open(self.file(), &Config::default())
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn with_event(store: &PresetStore) -> Vec<Preset> {
    let mut p = store.get().presets;
    let mut event = p[0].clone();
    event.name = "Akcia".into();
    event.surround = false;
    p.push(event);
    p
}

#[test]
fn without_a_file_the_wall_of_the_config_is_the_preset_and_nothing_is_written() {
    let d = Dir::new("none");
    let f = d.open().get();
    assert_eq!(f.active, "SNV");
    assert_eq!(f.presets.len(), 1);
    assert!(!d.file().exists());
}

#[test]
fn a_saved_list_survives_a_restart() {
    let d = Dir::new("save");
    let s = d.open();
    let saved = s.save(&s.get().presets, with_event(&s)).unwrap();
    assert_eq!(saved.active, "SNV");
    assert_eq!(s.get(), saved);
    assert_eq!(d.open().get(), saved);
    // Only the file itself is left.
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    // A second save replaces the file.
    let mut one = saved.presets.clone();
    one.truncate(1);
    s.save(&saved.presets, one).unwrap();
    assert_eq!(d.open().get().presets.len(), 1);
}

#[test]
fn a_list_without_the_active_preset_is_refused_and_changes_nothing() {
    let d = Dir::new("active");
    let s = d.open();
    let before = s.save(&s.get().presets, with_event(&s)).unwrap();
    let only_event = vec![before.presets[1].clone()];
    match s.save(&before.presets, only_event) {
        Err(SaveError::Invalid(PresetError::NoActive(n))) => assert_eq!(n, "SNV"),
        r => panic!("{r:?}"),
    }
    assert_eq!(s.get(), before);
    assert_eq!(d.open().get(), before);
}

#[test]
fn a_confirmed_preset_is_active_after_a_restart() {
    let d = Dir::new("activate");
    let s = d.open();
    let list = with_event(&s);
    s.save(&s.get().presets, list.clone()).unwrap();
    assert_eq!(s.confirm(&list[1]).unwrap().active, "Akcia");
    assert_eq!(d.open().get().active, "Akcia");
    // The form that came up is the one on disk, whatever was there.
    let mut other = list[1].clone();
    other.outputs[0].source = None;
    s.confirm(&other).unwrap();
    assert_eq!(d.open().get().active_preset(), Some(&other));
    assert_eq!(s.get().presets.len(), 2);
}

#[test]
fn an_edit_of_the_active_preset_is_not_saved_before_it_ran() {
    let d = Dir::new("active-edit");
    let s = d.open();
    let before = s.save(&s.get().presets, with_event(&s)).unwrap();
    let mut list = before.presets.clone();
    list[0].outputs[0].source = None;
    assert!(matches!(
        s.save(&before.presets, list.clone()),
        Err(SaveError::ActiveChanged)
    ));
    assert_eq!(d.open().get(), before);

    // It goes to the engine with the wish to run it; the disk keeps the confirmed form.
    let requests = s.connect_engine();
    let edit = |base: &[Preset]| Edit {
        preset: list[0].clone(),
        base: base.to_vec(),
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let engine = async {
            let r = loop {
                match requests.try_recv() {
                    Ok(r) => break r,
                    Err(_) => tokio::task::yield_now().await,
                }
            };
            assert_eq!(r.preset, list[0]);
            assert_eq!(d.open().get(), before);
            r.reply.send(Err("nejde".into())).unwrap();
        };
        let (answer, ()) = tokio::join!(s.switch("SNV", Some(edit(&before.presets))), engine);
        assert!(matches!(answer, Err(SaveError::Refused(w)) if w == "nejde"));
        assert_eq!(d.open().get(), before);

        // Edited from an old list, or an edit of another preset: never tried.
        let stale = s.switch("SNV", Some(edit(&before.presets[..1]))).await;
        assert!(matches!(stale, Err(SaveError::Stale)));
        let other = s.switch("Akcia", Some(edit(&before.presets))).await;
        assert!(matches!(other, Err(SaveError::Unknown(_))));
        let mut empty = edit(&before.presets);
        empty.preset.outputs.clear();
        let empty = s.switch("SNV", Some(empty)).await;
        assert!(matches!(empty, Err(SaveError::Invalid(_))));
        assert!(requests.try_recv().is_err());
    });
}

#[test]
fn a_save_from_an_old_list_is_refused_and_drops_nothing() {
    let d = Dir::new("stale");
    let s = d.open();
    let base = s.get().presets;
    let first = s.save(&base, with_event(&s)).unwrap();
    let mut second = base.clone();
    second.push(first.presets[1].clone());
    second[1].name = "Druhá".into();
    assert!(matches!(
        s.save(&base, second.clone()),
        Err(SaveError::Stale)
    ));
    assert_eq!(d.open().get(), first);
}

#[test]
fn nothing_is_saved_while_a_preset_is_tried() {
    let d = Dir::new("trial");
    let s = d.open();
    let base = s.get().presets;
    s.hold(true);
    assert!(matches!(
        s.save(&base, with_event(&s)),
        Err(SaveError::Refused(_))
    ));
    s.hold(false);
    s.save(&base, with_event(&s)).unwrap();
    s.hold(true);
    // The end of the trial frees it by itself.
    let f = s.confirm(&s.get().presets[1]).unwrap();
    s.save(&f.presets, f.presets.clone()).unwrap();
}

#[test]
fn an_unedited_snv_follows_config_toml_after_a_save() {
    let d = Dir::new("follow");
    let s = d.open();
    s.save(&s.get().presets, with_event(&s)).unwrap();
    let mut cfg = Config::default();
    cfg.sender.name = "Arena - Screen 3".into();
    let f = PresetStore::open(d.file(), &cfg).get();
    let sender = |i: usize| f.presets[i].outputs[0].source.clone().unwrap().sender;
    assert_eq!(sender(0), "Arena - Screen 3");
    assert_eq!(sender(1), "Arena - Screen 2");
}

#[test]
fn a_damaged_file_keeps_the_wall_running_and_is_not_overwritten() {
    for (tag, text) in [
        ("half", r#"{"active":"SNV","pres"#),
        ("noactive", r#"{"active":"X","presets":[]}"#),
    ] {
        let d = Dir::new(tag);
        fs::write(d.file(), text).unwrap();
        let s = d.open();
        assert_eq!(s.get().active, "SNV");
        assert!(matches!(
            s.save(&s.get().presets, with_event(&s)),
            Err(SaveError::Damaged(_))
        ));
        assert_eq!(fs::read_to_string(d.file()).unwrap(), text);
    }
}

#[test]
fn a_preset_that_comes_up_late_does_not_overwrite_its_newer_form() {
    let d = Dir::new("late");
    let s = d.open();
    let list = s.save(&s.get().presets, with_event(&s)).unwrap().presets;
    let tried = list[1].clone();
    // Untouched meanwhile: it becomes the active one.
    assert_eq!(
        s.confirm_late(&tried, Some(&tried)).unwrap().active,
        "Akcia"
    );
    s.confirm(&list[0]).unwrap();
    // Edited, or deleted, while its displays were awaited.
    let mut edited = list.clone();
    edited[1].surround = true;
    for newer in [edited, list[..1].to_vec()] {
        let base = s.get().presets;
        s.save(&base, newer.clone()).unwrap();
        assert!(matches!(
            s.confirm_late(&tried, Some(&tried)),
            Err(SaveError::Stale)
        ));
        assert_eq!(s.get().presets, newer);
        assert_eq!(d.open().get().active, "SNV");
    }
}

#[test]
fn a_preset_saved_in_the_form_that_came_up_late_becomes_the_active_one() {
    let d = Dir::new("late-same");
    let s = d.open();
    let list = s.save(&s.get().presets, with_event(&s)).unwrap().presets;
    // Tried in an edited form; while its displays were awaited the user saved that form.
    let mut tried = list.clone();
    tried[1].surround = true;
    s.save(&list, tried.clone()).unwrap();
    let f = s.confirm_late(&tried[1], Some(&list[1])).unwrap();
    assert_eq!((f.active.as_str(), &f.presets), ("Akcia", &tried));
}
