//! Editing a preset on the page (#40).

use wb_core::config::Config;
use wb_core::preset::{Crop, Mode, Output, Preset, PresetError, PresetFile, Source};
use wb_core::preset_edit::{
    error_text, rate_text, DisplayInfo, Draft, Inventory, SenderInfo, Side,
};

const FHD: Mode = Mode {
    width: 1920,
    height: 1080,
    hz_milli: 60_000,
};

fn sender(name: &str, width: u32, height: u32) -> SenderInfo {
    SenderInfo {
        name: name.into(),
        width,
        height,
    }
}

fn inventory(displays: usize) -> Inventory {
    let mut wide = PresetFile::from_config(&Config::default()).presets[0].outputs[0].clone();
    wide.source = None;
    Inventory {
        displays: (0..displays)
            .map(|i| DisplayInfo {
                monitor: format!("LED{i}_X"),
                name: format!("LED {i}"),
                modes: vec![FHD],
            })
            .collect(),
        senders: vec![sender("4K", 3840, 2160), sender("A", 1920, 1080)],
        surround: Some(wide),
    }
}

fn empty() -> Preset {
    Preset {
        name: "Akcia".into(),
        surround: false,
        outputs: vec![],
    }
}

fn crop(x: u32, y: u32, width: u32, height: u32) -> Option<Crop> {
    Some(Crop {
        x,
        y,
        width,
        height,
    })
}

#[test]
fn a_4k_spout_cut_in_four_goes_to_four_outputs() {
    let inv = inventory(4);
    let mut d = Draft::open(&empty(), &inv);
    assert_eq!(d.outputs.len(), 4);
    assert!(d
        .outputs
        .iter()
        .all(|o| o.connected && o.mode == Some(FHD) && o.picture.is_none()));
    d.cut(&inv.senders[0], 2, 2);
    for (i, o) in d.outputs.iter_mut().enumerate() {
        o.picture = Some(i);
    }
    d.name = "  Akcia ".into();
    let p = d.preset();
    assert_eq!(p.validate(), Ok(()));
    assert_eq!(p.name, "Akcia");
    let crops: Vec<_> = p
        .outputs
        .iter()
        .map(|o| o.source.as_ref().unwrap().crop)
        .collect();
    assert_eq!(
        crops,
        [
            crop(0, 0, 1920, 1080),
            crop(1920, 0, 1920, 1080),
            crop(0, 1080, 1920, 1080),
            crop(1920, 1080, 1920, 1080),
        ]
    );
    // Opened again it is the same draft.
    let again = Draft::open(&p, &inv);
    assert_eq!(again.pictures, d.pictures);
    assert_eq!(again.outputs, d.outputs);
}

#[test]
fn the_snv_preset_opens_and_saves_unchanged() {
    let snv = PresetFile::from_config(&Config::default()).presets[0].clone();
    let d = Draft::open(&snv, &inventory(3));
    assert_eq!(d.outputs.len(), 1);
    assert!(d.outputs[0].connected);
    assert_eq!(d.preset(), snv);
}

#[test]
fn a_used_display_that_is_gone_stays_and_an_unused_one_is_left_out() {
    let mut p = empty();
    for (m, used) in [("GONE_USED", true), ("GONE", false), ("LED0", false)] {
        p.outputs.push(Output {
            monitor: m.into(),
            mode: None,
            source: used.then(|| Source {
                sender: "A".into(),
                crop: None,
            }),
        });
    }
    let d = Draft::open(&p, &inventory(2));
    let seen: Vec<_> = d
        .outputs
        .iter()
        .map(|o| (o.monitor.as_str(), o.connected))
        .collect();
    // LED0 is a part of the id LED0_X: the same display, not listed twice.
    assert_eq!(
        seen,
        [
            ("GONE_USED", false),
            ("GONE", false),
            ("LED0", true),
            ("LED1_X", true)
        ]
    );
    let saved: Vec<_> = d.preset().outputs.into_iter().map(|o| o.monitor).collect();
    assert_eq!(saved, ["GONE_USED", "LED0", "LED1_X"]);
}

#[test]
fn never_more_than_four_outputs_are_listed() {
    assert_eq!(Draft::open(&empty(), &inventory(6)).outputs.len(), 4);
}

#[test]
fn two_outputs_with_the_same_source_share_one_picture() {
    let mut p = empty();
    for m in ["LED0", "LED1"] {
        p.outputs.push(Output {
            monitor: m.into(),
            mode: Some(FHD),
            source: Some(Source {
                sender: "A".into(),
                crop: None,
            }),
        });
    }
    let d = Draft::open(&p, &inventory(2));
    assert_eq!(d.pictures.len(), 1);
    assert_eq!(d.outputs[1].picture, Some(0));
}

#[test]
fn removing_a_sender_blackens_its_outputs_and_keeps_the_others() {
    let inv = inventory(3);
    let mut d = Draft::open(&empty(), &inv);
    d.cut(&inv.senders[0], 2, 1);
    d.cut(&inv.senders[1], 1, 1);
    d.outputs[0].picture = Some(1);
    d.outputs[1].picture = Some(2);
    d.remove("4K");
    assert_eq!(d.pictures.len(), 1);
    assert_eq!(d.outputs[0].picture, None);
    assert_eq!(d.outputs[1].picture, Some(0));
    assert_eq!(d.picture_label(0), "A – celý obraz");
    // Cutting again replaces the slices, it does not add to them.
    d.cut(&inv.senders[1], 4, 1);
    d.cut(&inv.senders[1], 2, 1);
    assert_eq!(d.pictures.len(), 2);
    assert_eq!(d.pictures[1].crop, crop(960, 0, 960, 1080));
}

#[test]
fn joining_and_parting_the_displays() {
    let inv = inventory(3);
    let mut d = Draft::open(&empty(), &inv);
    d.set_surround(true, &inv);
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(d.outputs[0].picture, None);
    assert_eq!(d.outputs[0].mode.unwrap().width, 7680);
    d.set_surround(false, &inv);
    assert_eq!(d.outputs.len(), 3);
    assert!(!d.surround);

    d.cut(&inv.senders[1], 1, 1);
    d.set_surround(true, &inv);
    assert_eq!(d.outputs[0].picture, Some(0));
    assert_eq!(d.preset().validate(), Ok(()));
    // The same choice again keeps what was set.
    d.outputs[0].picture = None;
    d.set_surround(true, &inv);
    assert_eq!(d.outputs[0].picture, None);

    let none = Inventory {
        surround: None,
        ..inventory(2)
    };
    let mut d = Draft::open(&empty(), &none);
    d.set_surround(true, &none);
    assert!(!d.surround);
    assert_eq!(d.outputs.len(), 2);
}

#[test]
fn a_slice_stays_inside_the_picture() {
    let inv = inventory(1);
    let mut d = Draft::open(&empty(), &inv);
    d.cut(&inv.senders[0], 2, 2);
    d.set_side(0, Side::X, 3000, 3840, 2160);
    assert_eq!(d.pictures[0].crop, crop(3000, 0, 840, 1080));
    d.set_side(0, Side::Y, 2000, 3840, 2160);
    assert_eq!(d.pictures[0].crop, crop(3000, 2000, 840, 160));
    d.set_side(0, Side::X, 9999, 3840, 2160);
    assert_eq!(d.pictures[0].crop, crop(3840, 2000, 0, 160));
    d.set_side(1, Side::Width, 500, 3840, 2160);
    d.set_side(1, Side::Height, 9999, 3840, 2160);
    assert_eq!(d.pictures[1].crop, crop(1920, 0, 500, 2160));
    // A whole picture has no numbers, and a picture that is not there changes nothing.
    d.cut(&inv.senders[1], 1, 1);
    d.set_side(4, Side::X, 5, 1920, 1080);
    d.set_side(9, Side::X, 5, 1920, 1080);
    assert_eq!(d.pictures[4].crop, None);
}

#[test]
fn labels_count_the_slices_of_their_own_sender() {
    let inv = inventory(1);
    let mut d = Draft::open(&empty(), &inv);
    d.cut(&inv.senders[1], 2, 1);
    d.cut(&inv.senders[0], 2, 1);
    assert_eq!(d.picture_label(1), "A – výrez 2");
    assert_eq!(d.picture_label(2), "4K – výrez 1");
    assert_eq!(d.picture_label(9), "");
}

#[test]
fn an_output_says_when_its_picture_has_another_size() {
    let inv = inventory(2);
    let mut d = Draft::open(&empty(), &inv);
    d.cut(&inv.senders[0], 1, 1);
    assert_eq!(d.size_note(0, &inv), None);
    d.outputs[0].picture = Some(0);
    assert_eq!(
        d.size_note(0, &inv).unwrap(),
        "Obraz má 3840 × 2160, výstup 1920 × 1080. Obraz sa prispôsobí veľkosti výstupu."
    );
    d.cut(&inv.senders[0], 2, 2);
    d.outputs[0].picture = Some(3);
    assert_eq!(d.size_note(0, &inv), None);
    d.set_side(3, Side::Height, 1000, 3840, 2160);
    assert!(d.size_note(0, &inv).unwrap().contains("1920 × 1000"));
}

#[test]
fn rates_read_as_people_write_them() {
    assert_eq!(rate_text(60_000), "60 Hz");
    assert_eq!(rate_text(59_940), "59,94 Hz");
    assert_eq!(rate_text(59_978), "59,978 Hz");
    assert_eq!(rate_text(50_050), "50,05 Hz");
}

#[test]
fn every_fault_has_a_sentence() {
    let e = |e| error_text(&e);
    assert_eq!(e(PresetError::EmptyName), "Zadaj názov presetu.");
    assert_eq!(
        e(PresetError::DuplicateName("B".into())),
        "Preset s názvom „B“ už existuje."
    );
    assert_eq!(
        e(PresetError::NoActive("SNV".into())),
        "Zapnutý preset „SNV“ sa nedá odstrániť."
    );
    assert_eq!(e(PresetError::OutputCount(0)), "Preset nemá žiadny výstup.");
    assert!(e(PresetError::OutputCount(5)).contains("5 výstupov"));
    assert!(e(PresetError::EmptyCrop("L".into())).contains("výstupe L"));
}
