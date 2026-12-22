//! Output presets (#40): what a saved layout may contain and how it is read.

use wb_core::config::Config;
use wb_core::preset::{
    pick_mode, Crop, Mode, Output, Preset, PresetError, PresetFile, Source, StoredPresets,
};

fn mode(width: u32, height: u32, hz_milli: u32) -> Mode {
    Mode {
        width,
        height,
        hz_milli,
    }
}

fn output(monitor: &str, crop: Option<Crop>) -> Output {
    Output {
        monitor: monitor.into(),
        mode: Some(mode(1920, 1080, 60_000)),
        source: Some(Source {
            sender: "Arena - 4K".into(),
            crop,
        }),
    }
}

fn quarter(i: u32) -> Option<Crop> {
    Some(Crop {
        x: i % 2 * 1920,
        y: i / 2 * 1080,
        width: 1920,
        height: 1080,
    })
}

fn event() -> Preset {
    Preset {
        name: "Akcia".into(),
        surround: false,
        outputs: (0..4)
            .map(|i| output(&format!("LED{i}"), quarter(i)))
            .collect(),
    }
}

fn file(presets: Vec<Preset>, active: &str) -> PresetFile {
    PresetFile {
        active: active.into(),
        presets,
    }
}

#[test]
fn the_first_preset_is_todays_wall() {
    let f = PresetFile::from_config(&Config::default());
    assert_eq!(f.validate(), Ok(()));
    let p = f.active_preset().expect("active preset");
    assert_eq!(p.name, "SNV");
    assert!(p.surround);
    assert_eq!(
        p.outputs,
        vec![Output {
            monitor: "GSM779465795".into(),
            mode: Some(mode(7680, 1080, 60_000)),
            source: Some(Source {
                sender: "Arena - Screen 2".into(),
                crop: None,
            }),
        }]
    );
}

#[test]
fn a_config_without_the_keeper_gives_no_surround() {
    let mut c = Config::default();
    c.topology.enabled = false;
    assert!(!PresetFile::from_config(&c).presets[0].surround);
}

#[test]
fn four_slices_of_one_spout_are_valid_and_survive_json() {
    let f = file(vec![event()], "Akcia");
    assert_eq!(f.validate(), Ok(()));
    let text = serde_json::to_string(&f).unwrap();
    assert_eq!(serde_json::from_str::<PresetFile>(&text).unwrap(), f);
}

#[test]
fn an_unknown_key_is_refused() {
    let text = r#"{"active":"A","presets":[],"extra":1}"#;
    assert!(serde_json::from_str::<PresetFile>(text).is_err());
}

#[test]
fn names_must_be_present_and_unique_and_the_active_one_must_exist() {
    let mut blank = event();
    blank.name = "  ".into();
    assert_eq!(
        file(vec![blank], "  ").validate(),
        Err(PresetError::EmptyName)
    );
    assert_eq!(
        file(vec![event(), event()], "Akcia").validate(),
        Err(PresetError::DuplicateName("Akcia".into()))
    );
    assert_eq!(
        file(vec![event()], "SNV").validate(),
        Err(PresetError::NoActive("SNV".into()))
    );
}

#[test]
fn outputs_are_one_to_four_different_displays() {
    let mut p = event();
    p.outputs.clear();
    assert_eq!(p.validate(), Err(PresetError::OutputCount(0)));
    let mut p = event();
    p.outputs.push(output("LED4", None));
    assert_eq!(p.validate(), Err(PresetError::OutputCount(5)));
    let mut p = event();
    p.outputs[3].monitor = "LED0".into();
    assert_eq!(
        p.validate(),
        Err(PresetError::DuplicateMonitor("LED0".into()))
    );
    // The id is matched as a substring, so a part of another output's id is the same display.
    for (a, b) in [("GSM779", "GSM779465795"), ("GSM779465795", "GSM779")] {
        let mut p = event();
        p.outputs[0].monitor = a.into();
        p.outputs[2].monitor = b.into();
        assert_eq!(p.validate(), Err(PresetError::DuplicateMonitor(b.into())));
    }
    let mut p = event();
    p.outputs[1].monitor = String::new();
    assert_eq!(p.validate(), Err(PresetError::EmptyMonitor));
}

#[test]
fn a_surround_preset_has_exactly_one_output() {
    let mut p = event();
    p.surround = true;
    assert_eq!(p.validate(), Err(PresetError::SurroundOutputs(4)));
    p.outputs.truncate(1);
    assert_eq!(p.validate(), Ok(()));
}

#[test]
fn a_source_needs_a_sender_and_a_crop_with_an_area() {
    let mut p = event();
    p.outputs[0].source.as_mut().unwrap().sender = String::new();
    assert_eq!(p.validate(), Err(PresetError::EmptySender("LED0".into())));
    for (w, h) in [(0, 1080), (1920, 0)] {
        let mut p = event();
        p.outputs[2].source.as_mut().unwrap().crop = Some(Crop {
            x: 0,
            y: 0,
            width: w,
            height: h,
        });
        assert_eq!(p.validate(), Err(PresetError::EmptyCrop("LED2".into())));
    }
}

#[test]
fn an_output_without_a_source_is_black_and_valid() {
    let mut p = event();
    p.outputs[0].source = None;
    assert_eq!(p.validate(), Ok(()));
}

#[test]
fn a_crop_is_cut_to_the_picture_that_really_came() {
    let c = Crop {
        x: 1920,
        y: 1080,
        width: 1920,
        height: 1080,
    };
    assert_eq!(c.within(3840, 2160), Some(c));
    assert_eq!(
        c.within(2880, 1620),
        Some(Crop {
            x: 1920,
            y: 1080,
            width: 960,
            height: 540,
        })
    );
    // The slice starts at or past the picture's edge: nothing to show.
    assert_eq!(c.within(1920, 2160), None);
    assert_eq!(c.within(3840, 1080), None);
}

#[test]
fn a_crop_near_the_number_limit_does_not_overflow() {
    let c = Crop {
        x: 10,
        y: 10,
        width: u32::MAX,
        height: u32::MAX,
    };
    assert_eq!(
        c.within(100, 50),
        Some(Crop {
            x: 10,
            y: 10,
            width: 90,
            height: 40,
        })
    );
}

#[test]
fn the_mode_is_the_same_size_at_the_nearest_rate() {
    let offered = [
        mode(3840, 2160, 60_000),
        mode(1920, 1080, 50_000),
        mode(1920, 1080, 59_940),
        mode(1920, 1080, 60_000),
    ];
    assert_eq!(pick_mode(&offered, mode(1920, 1080, 60_000)), Some(3));
    assert_eq!(pick_mode(&offered, mode(1920, 1080, 59_940)), Some(2));
    // The wall reports 59.978 Hz for its 60 Hz mode.
    assert_eq!(
        pick_mode(&[mode(7680, 1080, 59_978)], mode(7680, 1080, 60_000)),
        Some(0)
    );
}

#[test]
fn a_rate_or_size_the_display_does_not_offer_is_not_replaced() {
    let offered = [mode(1920, 1080, 60_000)];
    assert_eq!(pick_mode(&offered, mode(1920, 1080, 50_000)), None);
    assert_eq!(pick_mode(&offered, mode(1280, 720, 60_000)), None);
    assert_eq!(pick_mode(&offered, mode(1920, 1080, 60_500)), Some(0));
    assert_eq!(pick_mode(&offered, mode(1920, 1080, 60_501)), None);
}

fn written(f: &PresetFile, cfg: &Config) -> String {
    serde_json::to_string(&f.to_stored(cfg)).unwrap()
}

fn read(text: &str, cfg: &Config) -> PresetFile {
    let stored: StoredPresets = serde_json::from_str(text).unwrap();
    stored.open(cfg)
}

#[test]
fn an_unedited_snv_follows_the_config_and_an_edited_one_does_not() {
    let old = Config::default();
    let mut new = Config::default();
    new.sender.name = "Arena - Screen 3".into();

    let mut f = PresetFile::from_config(&old);
    f.presets.push(event());
    let back = read(&written(&f, &old), &new);
    assert_eq!(back.presets[0], PresetFile::from_config(&new).presets[0]);
    assert_eq!(back.presets[1], event());
    assert_eq!(back.active, "SNV");

    f.presets[0].outputs[0].source = None;
    assert_eq!(read(&written(&f, &old), &new), f);

    // The same wall under another name is a preset of its own.
    let mut copy = PresetFile::from_config(&old);
    copy.presets[0].name = "Kópia".into();
    copy.active = "Kópia".into();
    assert_eq!(read(&written(&copy, &old), &new), copy);
}

#[test]
fn a_file_from_before_the_mark_is_read_as_it_is() {
    let f = file(vec![event()], "Akcia");
    let text = serde_json::to_string(&f).unwrap();
    assert_eq!(read(&text, &Config::default()), f);
    // And without an unedited "SNV" it is still written like that.
    assert_eq!(written(&f, &Config::default()), text);
}
