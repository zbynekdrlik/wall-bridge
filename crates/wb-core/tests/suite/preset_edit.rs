//! Editing a preset on the page (#40).

use wb_core::config::Config;
use wb_core::preset::{Crop, Mode, Output, Preset, PresetError, PresetFile, Source};
use wb_core::preset_edit::{
    error_text, rate_text, sender_names, DisplayInfo, Draft, Inventory, SeenDisplay, SenderInfo,
    Side,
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
                connector: None,
                on_desktop: false,
            })
            .collect(),
        senders: vec![sender("4K", 3840, 2160), sender("A", 1920, 1080)],
        surround: Some(wide),
        joined: None,
        wall_there: false,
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
        .all(|o| o.used && o.connected && o.mode == Some(FHD) && o.picture.is_none()));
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

fn black(monitor: &str) -> Output {
    Output {
        monitor: monitor.into(),
        mode: Some(FHD),
        source: None,
    }
}

/// (monitor, used, connected) of every card.
fn cards(d: &Draft) -> Vec<(&str, bool, bool)> {
    d.outputs
        .iter()
        .map(|o| (o.monitor.as_str(), o.used, o.connected))
        .collect()
}

#[test]
fn a_saved_preset_opens_as_it_is_and_offers_the_other_displays() {
    let mut p = empty();
    p.outputs = vec![black("GONE"), black("LED0")];
    let inv = inventory(2);
    let mut d = Draft::open(&p, &inv);
    // LED0 is a part of the id LED0_X: the same display, not listed twice.
    let want = [
        ("GONE", true, false),
        ("LED0", true, true),
        ("LED1_X", false, true),
    ];
    assert_eq!(cards(&d), want);
    assert_eq!(d.preset(), p);
    d.set_used(2, true);
    d.set_used(0, false);
    let saved: Vec<_> = d.preset().outputs.into_iter().map(|o| o.monitor).collect();
    assert_eq!(saved, ["LED0", "LED1_X"]);
}

#[test]
fn a_new_preset_uses_at_most_four_displays_and_shows_the_others() {
    let inv = inventory(6);
    let mut d = Draft::open(&empty(), &inv);
    assert_eq!(d.outputs.len(), 6);
    let used = |d: &Draft| d.outputs.iter().filter(|o| o.used).count();
    assert_eq!(used(&d), 4);
    assert!(!d.can_use(4));
    d.set_used(4, true);
    assert_eq!(used(&d), 4);
    assert_eq!(
        d.fit_note(&inv).unwrap(),
        "Preset môže použiť najviac 4 displeje. Nepoužité pripojené displeje: 2."
    );
    // Four of four, and a free display while there is room: nothing to say.
    let four = inventory(4);
    assert_eq!(Draft::open(&empty(), &four).fit_note(&four), None);
    d.set_used(0, false);
    assert_eq!(d.fit_note(&inv), None);
    assert!(d.can_use(4));
    d.set_used(4, true);
    assert!(d.outputs[4].used);
    assert_eq!(used(&d), 4);
    // No such card.
    assert!(!d.can_use(9));
    d.set_used(9, true);
}

#[test]
fn a_display_on_the_desktop_is_left_out_until_it_is_put_in() {
    let mut inv = inventory(3);
    inv.displays[0].on_desktop = true;
    let mut d = Draft::open(&empty(), &inv);
    // The usable ones come first.
    let want = [
        ("LED1_X", true, true),
        ("LED2_X", true, true),
        ("LED0_X", false, true),
    ];
    assert_eq!(cards(&d), want);
    assert!(d.outputs[2].on_desktop);
    assert_eq!(d.fit_note(&inv), None);
    d.refresh(&inv);
    assert_eq!(cards(&d), want);
    // The engine takes it off the desktop when the preset is switched on.
    d.set_used(2, true);
    assert!(d.outputs[2].used);
    inv.displays[0].on_desktop = false;
    d.refresh(&inv);
    assert!(d.outputs[2].used && !d.outputs[2].on_desktop);

    // A saved preset with a display that got onto the desktop keeps it, and it can go.
    let p = d.preset();
    inv.displays[1].on_desktop = true;
    let mut d = Draft::open(&p, &inv);
    assert!(d.outputs[0].used && d.outputs[0].on_desktop);
    d.set_used(0, false);
    assert!(!d.outputs[0].used);
    assert!(d.can_use(0));
}

#[test]
fn a_refresh_shows_what_is_there_and_keeps_the_edit() {
    let inv = inventory(2);
    let mut d = Draft::open(&empty(), &inv);
    d.cut(&inv.senders[0], 2, 1);
    d.outputs[1].picture = Some(1);
    d.outputs[1].mode = None;
    d.set_used(0, false);
    let before = d.clone();
    d.refresh(&inv);
    assert_eq!(d, before);

    // Display 1 is pulled out, 2 comes; the unused 0 went away.
    let mut now = inventory(3);
    now.displays.drain(..2);
    d.refresh(&now);
    let want = [("LED1_X", true, false), ("LED2_X", false, true)];
    assert_eq!(cards(&d), want);
    assert_eq!((d.outputs[0].picture, d.outputs[0].mode), (Some(1), None));
    d.refresh(&inventory(2));
    let want = [("LED1_X", true, true), ("LED0_X", false, true)];
    assert_eq!(cards(&d), want);

    // The joined wall stays one output.
    d.set_surround(true, &inv);
    assert!(d.outputs[0].used);
    d.refresh(&inv);
    assert_eq!(d.outputs.len(), 1);
    assert!(d.outputs[0].connected);
    d.refresh(&Inventory::default());
    assert!(!d.outputs[0].connected);
}

#[test]
fn a_panel_inside_the_joined_wall_is_not_called_missing() {
    let mut inv = inventory(3);
    let panels = ["GSM7794575846_01", "GSM7794551252_0B", "GSM7794551208_0B"];
    for (i, m) in panels.into_iter().enumerate() {
        inv.displays[i].monitor = m.into();
    }
    let p = Draft::open(&empty(), &inv).preset();
    let mut joined = inventory(0);
    joined.wall_there = true;
    let d = Draft::open(&p, &joined);
    for i in 0..3 {
        assert!(!d.outputs[i].connected && d.in_wall(i, &joined));
    }
    assert!(!d.in_wall(9, &joined));
    assert_eq!(d.fit_note(&joined), None);
    // The TVs are off: nothing is joined, and all three are missing.
    joined.wall_there = false;
    for i in 0..3 {
        assert!(!d.in_wall(i, &joined));
    }
    assert!(d.fit_note(&joined).unwrap().contains("displeja: 3"));
    // Another make was never in the wall.
    let p = Draft::open(&empty(), &inventory(1)).preset();
    let mut none = inventory(0);
    none.wall_there = true;
    let d = Draft::open(&p, &none);
    assert!(!d.in_wall(0, &none));
    assert!(d.fit_note(&none).unwrap().contains("displeja: 1"));
}

#[test]
fn a_preset_of_another_venue_moves_to_the_displays_here() {
    let inv = inventory(6);
    let mut p = Draft::open(&empty(), &inv).preset();
    for (i, o) in p.outputs.iter_mut().enumerate() {
        o.monitor = format!("OLD{i}");
        o.source = Some(Source {
            sender: "4K".into(),
            crop: crop(i as u32 * 100, 0, 100, 100),
        });
    }
    let mut inv = inventory(3);
    inv.displays[2].on_desktop = true;
    let near = Mode {
        hz_milli: 59_940,
        ..FHD
    };
    let small = Mode {
        width: 1280,
        height: 720,
        hz_milli: 60_000,
    };
    inv.displays[0].modes = vec![small, near];
    inv.displays[1].modes = vec![small];
    let mut d = Draft::open(&p, &inv);
    assert_eq!(d.outputs.len(), 7);
    let free = |d: &Draft, inv: &Inventory| -> Vec<String> {
        let free = d.free_displays(inv);
        free.into_iter().map(|i| i.monitor.clone()).collect()
    };
    assert_eq!(free(&d, &inv), ["LED0_X", "LED1_X", "LED2_X"]);
    assert_eq!(
        d.fit_note(&inv).unwrap(),
        "Výstupy bez pripojeného displeja: 4, voľné pripojené displeje: 3. Vyber im displej na \
         ich kartách. Na všetky displeje nestačia: ostatné výstupy vynechaj, alebo pripoj ďalšie."
    );

    d.give(0, "LED0_X", &inv);
    d.give(1, "LED1_X", &inv);
    // Used by another output, not there: nothing changes.
    for m in ["LED0_X", "LED9_X"] {
        d.give(2, m, &inv);
    }
    let want = [
        ("LED0_X", true, true),
        ("LED1_X", true, true),
        ("OLD2", true, false),
        ("OLD3", true, false),
        ("LED2_X", false, true),
    ];
    assert_eq!(cards(&d), want);
    // The source stays; the mode as far as the new display offers it.
    assert_eq!(d.outputs[0].picture, Some(0));
    assert_eq!(d.outputs[1].picture, Some(1));
    assert_eq!(d.outputs[0].mode, Some(near));
    assert_eq!(d.outputs[1].mode, Some(small));
    assert_eq!(
        d.fit_note(&inv).unwrap(),
        "Výstupy bez pripojeného displeja: 2, voľné pripojené displeje: 1. Vyber im displej na \
         ich kartách. Na všetky displeje nestačia: ostatné výstupy vynechaj, alebo pripoj ďalšie."
    );
    // A display on the desktop is given too, and the card says so.
    let mut moved = d.clone();
    moved.give(2, "LED2_X", &inv);
    assert!(moved.outputs[2].on_desktop && moved.outputs[2].connected);
    d.set_used(2, false);
    d.set_used(3, false);
    assert_eq!(d.fit_note(&inv), None);

    // Enough displays for everyone; a display whose modes are unknown keeps the wanted one.
    let mut inv = inventory(4);
    inv.displays[3].modes.clear();
    let mut d = Draft::open(&p, &inv);
    assert_eq!(
        d.fit_note(&inv).unwrap(),
        "Výstupy bez pripojeného displeja: 4, voľné pripojené displeje: 4. Vyber im displej na \
         ich kartách."
    );
    d.give(3, "LED3_X", &inv);
    assert_eq!(d.outputs[3].mode, Some(FHD));
    // An unused card before it does not shift the output.
    d.set_used(0, false);
    d.outputs[0].monitor = "LED0_X".into();
    d.give(1, "LED0_X", &inv);
    assert_eq!(d.outputs[0].monitor, "LED0_X");
    assert_eq!(d.outputs[0].picture, Some(1));
    // A card that is not in the preset is given nothing.
    d.set_used(0, false);
    d.give(0, "LED1_X", &inv);
    assert_eq!(d.outputs[0].monitor, "LED0_X");
    // The joined wall has no displays to choose from.
    d.set_surround(true, &inv);
    assert_eq!(d.fit_note(&inv), None);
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
    d.set_side(0, Side::X, 3000, Some((3840, 2160)));
    assert_eq!(d.pictures[0].crop, crop(3000, 0, 840, 1080));
    d.set_side(0, Side::Y, 2000, Some((3840, 2160)));
    assert_eq!(d.pictures[0].crop, crop(3000, 2000, 840, 160));
    d.set_side(0, Side::X, 9999, Some((3840, 2160)));
    assert_eq!(d.pictures[0].crop, crop(3840, 2000, 0, 160));
    d.set_side(1, Side::Width, 500, Some((3840, 2160)));
    d.set_side(1, Side::Height, 9999, Some((3840, 2160)));
    assert_eq!(d.pictures[1].crop, crop(1920, 0, 500, 2160));
    // A whole picture has no numbers, and a picture that is not there changes nothing.
    d.cut(&inv.senders[1], 1, 1);
    d.set_side(4, Side::X, 5, Some((1920, 1080)));
    d.set_side(9, Side::X, 5, Some((1920, 1080)));
    assert_eq!(d.pictures[4].crop, None);
}

#[test]
fn nothing_is_cut_by_a_size_that_is_not_known() {
    let mut inv = inventory(1);
    let mut d = Draft::open(&empty(), &inv);
    assert_eq!(inv.sender_size("4K"), Some((3840, 2160)));
    assert_eq!(inv.sender_size("Iný"), None);
    d.cut(&inv.senders[0], 2, 1);
    // The sender is gone: one slice says nothing about the whole.
    inv.senders.clear();
    assert_eq!(inv.sender_size("4K"), None);
    d.remove("nič");
    d.set_side(0, Side::X, 3000, inv.sender_size("4K"));
    d.set_side(0, Side::Height, 5000, None);
    assert_eq!(d.pictures[0].crop, crop(3000, 0, 1920, 5000));
    // Drawn as far as the slices reach, a whole picture in some shape.
    assert_eq!(d.drawn_size("4K", &inv), (4920, 5000));
    d.set_side(1, Side::Width, u32::MAX, None);
    assert_eq!(d.drawn_size("4K", &inv).0, u32::MAX);
    assert_eq!(d.drawn_size("A", &inv), (1920, 1080));
    inv.senders = vec![sender("4K", 1280, 720), sender("A", 0, 0)];
    assert_eq!(d.drawn_size("4K", &inv), (1280, 720));
    // Listed, but it has not said its size yet.
    assert_eq!(inv.sender_size("A"), None);
    inv.senders[1].width = 5;
    assert_eq!(inv.sender_size("A"), None);
    inv.senders[1] = sender("A", 0, 5);
    assert_eq!(inv.sender_size("A"), None);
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
    d.set_side(3, Side::Height, 1000, Some((3840, 2160)));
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

fn seen(monitor: &str, vendor: u32, modes: &[(u32, u32, u32)]) -> SeenDisplay {
    SeenDisplay {
        monitor: monitor.into(),
        name: format!("n {monitor}"),
        vendor,
        modes: modes.to_vec(),
        connector: None,
        on_desktop: false,
    }
}

#[test]
fn the_inventory_offers_the_cards_outputs_only() {
    let cfg = Config::default();
    let wall = format!("{}_1C_07E8_1", cfg.wall.monitor);
    let list = || {
        vec![
            seen("MTT_VDD", 0x1414, &[(2560, 1440, 60_000)]),
            seen("LED1", 0x10de, &[(1920, 1080, 60_000)]),
            seen(&wall, 0x10de, &[(7680, 1080, 59_978)]),
        ]
    };
    let senders = vec![sender("4K", 3840, 2160)];
    let inv = Inventory::from_seen(list(), senders.clone(), &cfg);
    assert!(inv.wall_there);
    let without = Inventory::from_seen(vec![seen("LED1", 0x10de, &[])], vec![], &cfg);
    assert!(!without.wall_there && without.surround.is_some());
    // The virtual desktop display is no output; the joined wall is offered as `surround`.
    let ids: Vec<_> = inv.displays.iter().map(|d| d.monitor.as_str()).collect();
    assert_eq!(ids, ["LED1"]);
    assert!(!inv.displays[0].on_desktop);
    assert_eq!(inv.displays[0].name, "n LED1");
    assert_eq!(inv.displays[0].modes, [FHD]);
    assert_eq!(inv.senders, senders);
    let wide = inv.surround.expect("the joined wall");
    assert_eq!(wide.monitor, cfg.wall.monitor);
    assert_eq!(wide.source, None);
    let mode = wide.mode.expect("the wall's mode");
    assert_eq!(
        (mode.width, mode.height, mode.hz_milli),
        (7680, 1080, 60_000)
    );

    // A PC without a Surround: the wall's display is an output like any other.
    let mut plain = Config::default();
    plain.topology.enabled = false;
    let inv = Inventory::from_seen(list(), vec![], &plain);
    let ids: Vec<_> = inv.displays.iter().map(|d| d.monitor.as_str()).collect();
    assert_eq!(ids, ["LED1", wall.as_str()]);
    assert_eq!(inv.surround, None);
    assert_eq!(inv.joined, None);
}

#[test]
fn the_inventory_says_which_display_is_on_the_desktop() {
    let mut operator = seen("OPERATOR", 0x10de, &[]);
    operator.on_desktop = true;
    let inv = Inventory::from_seen(vec![operator], vec![], &Config::default());
    assert!(inv.displays[0].on_desktop);
}

#[test]
fn an_output_is_called_by_its_socket_and_by_its_name_when_that_is_unknown() {
    use wb_core::connector::{Connector, ConnectorKind};
    let mut on_hdmi = seen("LED1", 0x10de, &[]);
    on_hdmi.connector = Some(Connector {
        kind: ConnectorKind::Hdmi,
        number: Some(1),
    });
    let list = vec![on_hdmi, seen("LED2", 0x10de, &[])];
    let inv = Inventory::from_seen(list, vec![], &Config::default());
    assert_eq!(
        inv.displays[0].title(),
        ("HDMI 1".into(), Some("n LED1".into()))
    );
    assert_eq!(inv.displays[1].title(), ("n LED2".into(), None));
}

#[test]
fn the_joined_displays_come_from_the_config() {
    let inv = Inventory::from_seen(vec![], vec![], &Config::default());
    assert_eq!(
        inv.joined.expect("the joined wall").text(),
        "3 × displej 2560 × 1080, spolu 7680 × 1080, 60 Hz"
    );
}

#[test]
fn the_preferred_size_nearest_60_hz_is_offered_first() {
    let modes = [
        (1920, 1080, 120_000),
        (1920, 1080, 59_940),
        (1920, 1080, 60_000),
        (1920, 1080, 50_000),
        (1280, 720, 60_000),
        (7680, 1080, 60_000),
        (5120, 2160, 30_000),
        (1920, 1080, 60_000),
    ];
    let inv = Inventory::from_seen(
        vec![seen("LED1", 0x10de, &modes), seen("LED2", 0x10de, &[])],
        vec![],
        &Config::default(),
    );
    let got: Vec<_> = inv.displays[0]
        .modes
        .iter()
        .map(|m| (m.width, m.height, m.hz_milli))
        .collect();
    assert_eq!(
        got,
        [
            (1920, 1080, 60_000),
            (5120, 2160, 30_000),
            (7680, 1080, 60_000),
            (1920, 1080, 120_000),
            (1920, 1080, 59_940),
            (1920, 1080, 50_000),
            (1280, 720, 60_000),
        ]
    );
    // Modes not readable: the display is still listed.
    assert!(inv.displays[1].modes.is_empty());
}

#[test]
fn senders_named_in_the_presets_or_the_config_are_looked_up_too() {
    let cfg = Config::default();
    let mut file = PresetFile::from_config(&cfg);
    let mut p = empty();
    p.outputs = vec![black("LED0"), black("LED1"), black("LED2")];
    for (o, name) in p.outputs[1..].iter_mut().zip(["Zabudnutý", "4K"]) {
        o.source = Some(Source {
            sender: name.into(),
            crop: None,
        });
    }
    file.presets = vec![p];
    let names = sender_names(vec!["4K".into(), "A".into()], &file, &cfg);
    assert_eq!(names, ["4K", "A", "Zabudnutý", "Arena - Screen 2"]);
}
