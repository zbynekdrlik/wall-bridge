//! From a preset to what each output's worker does, and the check before a switch (#40).

use wb_core::config::Config;
use wb_core::plan::{boot_plan, config_wall, joins, plan, preflight, OutputPlan, Plan};
use wb_core::preset::{Crop, Mode, Output, Preset, PresetFile, Source};

fn hd() -> Mode {
    Mode {
        width: 1920,
        height: 1080,
        hz_milli: 60_000,
    }
}

fn source() -> Source {
    Source {
        sender: "Arena - 4K".into(),
        crop: Some(Crop {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }),
    }
}

/// LED1 is black, LED2 shows a slice.
fn event() -> Preset {
    let output = |m: &str, source| Output {
        monitor: m.into(),
        mode: Some(hd()),
        source,
    };
    Preset {
        name: "Akcia".into(),
        surround: false,
        outputs: vec![output("LED1", None), output("LED2", Some(source()))],
    }
}

fn snv() -> Preset {
    PresetFile::from_config(&Config::default())
        .presets
        .remove(0)
}

fn on(ids: &[&str]) -> Vec<String> {
    ids.iter()
        .map(|i| format!("{i}_0F usage=2 connected=true"))
        .collect()
}

#[test]
fn todays_wall_opens_in_its_preferred_mode_and_is_never_scaled() {
    let cfg = Config::default();
    let want = Plan {
        name: "SNV".into(),
        surround: true,
        outputs: vec![OutputPlan {
            monitor: "GSM779465795".into(),
            mode: None,
            source: Some(Source {
                sender: "Arena - Screen 2".into(),
                crop: None,
            }),
            scale: false,
        }],
    };
    assert_eq!(config_wall(&cfg), want);
    assert_eq!(plan(&snv(), &cfg), Ok(want.clone()));
    // Without a presets file.
    assert_eq!(
        boot_plan(&PresetFile::from_config(&cfg), &cfg),
        (want.clone(), None)
    );
    // Under another name it is still that wall.
    let mut copy = snv();
    copy.name = "SNV (kópia)".into();
    let copy = plan(&copy, &cfg).unwrap();
    assert_eq!(copy.name, "SNV (kópia)");
    assert!(copy.same_outputs(&want));
}

#[test]
fn a_config_without_surround_or_monitor_id_still_runs_its_wall() {
    let mut cfg = Config::default();
    cfg.topology.enabled = false;
    cfg.wall.monitor = String::new();
    let (p, why) = boot_plan(&PresetFile::from_config(&cfg), &cfg);
    assert_eq!(why, None);
    assert!(!p.surround);
    assert_eq!(p.outputs[0].monitor, "");
    assert_eq!(p.outputs[0].mode, None);
}

#[test]
fn another_preset_gets_its_exact_mode_slice_and_scaling() {
    let p = plan(&event(), &Config::default()).unwrap();
    assert_eq!(p.name, "Akcia");
    assert!(!p.surround);
    assert_eq!(
        p.outputs,
        vec![
            OutputPlan {
                monitor: "LED1".into(),
                mode: Some(hd()),
                source: None,
                scale: true,
            },
            OutputPlan {
                monitor: "LED2".into(),
                mode: Some(hd()),
                source: Some(source()),
                scale: true,
            },
        ]
    );
    // The first output with a picture leads; all black: the first one.
    assert_eq!(p.lead(), 1);
    let mut black = p.clone();
    black.outputs[1].source = None;
    assert_eq!(black.lead(), 0);
    assert!(!black.same_outputs(&p));
    let mut joined = p.clone();
    joined.surround = true;
    assert!(!joined.same_outputs(&p));
}

#[test]
fn todays_wall_with_another_picture_is_a_preset_like_any_other() {
    let mut p = snv();
    p.outputs[0].source.as_mut().unwrap().sender = "Arena - 4K".into();
    let got = plan(&p, &Config::default()).unwrap();
    assert!(got.surround);
    assert!(got.outputs[0].scale);
    assert_eq!(got.outputs[0].mode.map(|m| m.width), Some(7680));
    // Nor is it the config's wall when the displays are not to be joined.
    let mut apart = snv();
    apart.surround = false;
    assert!(plan(&apart, &Config::default()).unwrap().outputs[0].scale);
}

#[test]
fn a_surround_preset_must_be_the_joined_wall_of_this_pc() {
    let mut cfg = Config::default();
    let mut p = snv();
    p.outputs[0].mode = None;
    assert!(plan(&p, &cfg).is_ok());

    // The full id of the wall is the wall.
    p.outputs[0].monitor = "GSM779465795_0F_07DD_BC".into();
    assert!(plan(&p, &cfg).is_ok());
    p.outputs[0].monitor = "LED1".into();
    assert!(plan(&p, &cfg).unwrap_err().contains("LED1"));

    let mut p = snv();
    for (w, h) in [(5760, 1080), (7680, 1440)] {
        p.outputs[0].mode = Some(Mode {
            width: w,
            height: h,
            hz_milli: 60_000,
        });
        assert!(plan(&p, &cfg).unwrap_err().contains("7680 × 1080"));
    }

    cfg.topology.enabled = false;
    assert!(plan(&snv(), &cfg).unwrap_err().contains("Surround"));
}

#[test]
fn an_invalid_preset_has_no_plan() {
    let mut p = event();
    p.outputs.clear();
    assert_eq!(
        plan(&p, &Config::default()),
        Err("Preset nemá žiadny výstup.".into())
    );
}

#[test]
fn a_boot_preset_this_pc_cannot_run_gives_the_config_wall_and_the_reason() {
    let cfg = Config::default();
    let mut bad = snv();
    bad.name = "Zlý".into();
    bad.outputs[0].monitor = "LED1".into();
    let mut file = PresetFile {
        active: "Zlý".into(),
        presets: vec![bad, event()],
    };
    let (p, why) = boot_plan(&file, &cfg);
    assert_eq!(p, config_wall(&cfg));
    assert!(why.unwrap().contains("„Zlý“"));
    file.active = "Niet".into();
    let (p, why) = boot_plan(&file, &cfg);
    assert_eq!(p, config_wall(&cfg));
    assert!(why.unwrap().contains("„Niet“ neexistuje"));
    file.active = "Akcia".into();
    let (p, why) = boot_plan(&file, &cfg);
    assert_eq!((p.name.as_str(), why), ("Akcia", None));
}

#[test]
fn displays_that_are_missing_or_on_the_desktop_are_named_before_anything_stops() {
    let cfg = Config::default();
    let (wall, event) = (config_wall(&cfg), plan(&event(), &cfg).unwrap());
    assert_eq!(preflight(&wall, &event, &on(&["LED1", "LED2"])), Ok(()));

    let e = preflight(&wall, &event, &on(&["LED1"])).unwrap_err();
    assert!(
        e.contains("LED2 nie je pripojený alebo je ešte spojený"),
        "{e}"
    );
    assert!(!e.contains("LED1"), "{e}");
    // From another preset without a Surround the joined wall is no explanation.
    let e = preflight(&event, &event, &on(&["LED1"])).unwrap_err();
    assert!(e.contains("LED2 nie je pripojený."), "{e}");
    let e = preflight(&wall, &wall, &[]).unwrap_err();
    assert!(e.contains("GSM779465795 nie je pripojený."), "{e}");

    let mut t = on(&["LED1"]);
    t.push("LED2_0F usage=1 connected=true".into());
    let e = preflight(&wall, &event, &t).unwrap_err();
    assert!(e.contains("LED2 je na pracovnej ploche"), "{e}");
}

#[test]
fn a_wall_that_is_yet_to_be_joined_is_not_checked() {
    let cfg = Config::default();
    let (wall, event) = (config_wall(&cfg), plan(&event(), &cfg).unwrap());
    assert!(joins(&event, &wall));
    assert!(!joins(&wall, &wall));
    assert!(!joins(&wall, &event));
    assert!(!joins(&event, &event));
    assert_eq!(preflight(&event, &wall, &[]), Ok(()));
}
