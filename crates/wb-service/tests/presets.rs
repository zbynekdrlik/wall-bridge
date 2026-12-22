//! The preset store on a real filesystem (#40).

use std::fs;
use std::path::PathBuf;
use wb_core::config::Config;
use wb_core::preset::{Preset, PresetError};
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
    let saved = s.save(with_event(&s)).unwrap();
    assert_eq!(saved.active, "SNV");
    assert_eq!(s.get(), saved);
    assert_eq!(d.open().get(), saved);
    // Only the file itself is left.
    assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    // A second save replaces the file.
    let mut one = saved.presets.clone();
    one.truncate(1);
    s.save(one).unwrap();
    assert_eq!(d.open().get().presets.len(), 1);
}

#[test]
fn a_list_without_the_active_preset_is_refused_and_changes_nothing() {
    let d = Dir::new("active");
    let s = d.open();
    let before = s.save(with_event(&s)).unwrap();
    let only_event = vec![before.presets[1].clone()];
    match s.save(only_event) {
        Err(SaveError::Invalid(PresetError::NoActive(n))) => assert_eq!(n, "SNV"),
        r => panic!("{r:?}"),
    }
    assert_eq!(s.get(), before);
    assert_eq!(d.open().get(), before);
}

#[test]
fn an_activated_preset_is_active_after_a_restart_and_an_unknown_one_is_refused() {
    let d = Dir::new("activate");
    let s = d.open();
    s.save(with_event(&s)).unwrap();
    assert_eq!(s.activate("Akcia").unwrap().active, "Akcia");
    assert_eq!(d.open().get().active, "Akcia");
    assert!(matches!(s.activate("Nie"), Err(SaveError::Unknown(n)) if n == "Nie"));
    assert_eq!(s.get().active, "Akcia");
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
        assert!(matches!(s.save(with_event(&s)), Err(SaveError::Damaged(_))));
        assert_eq!(fs::read_to_string(d.file()).unwrap(), text);
    }
}
