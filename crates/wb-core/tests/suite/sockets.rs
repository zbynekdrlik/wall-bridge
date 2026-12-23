//! The overview of the card's sockets (#47), on what the driver answered on SNV on 23.12.2026.
use crate::edid::{bytes, lg, LG};
use wb_core::connector::{Connector, ConnectorKind};
use wb_core::edid::Edid;
use wb_core::pacing::PacingWindow;
use wb_core::plan::{config_wall, OutputPlan, Plan};
use wb_core::preset::{Crop, Mode, Source};
use wb_core::preset_edit::{DisplayInfo, SeenDisplay};
use wb_core::sender::SenderState;
use wb_core::sockets::{
    Card, Display, Missing, OutputId, Overview, Picture, Role, Shown, SocketWatch,
};
use wb_core::status::{DisplayState, OutputStatus};

const DP: u32 = 0x46;
const HDMI: u32 = 0x61;
/// `[topology].ids`, left to right.
const PANELS: [u32; 3] = [0x8006_1086, 0x8006_1087, 0x8006_1083];
const GRABBER: u32 = 0x8006_1081;
const WALL_RATE: u32 = 59_978;

fn ids() -> Vec<OutputId> {
    [
        (0x80, DP, 1),
        (0x81, DP, 2),
        (0x82, DP, 2),
        (0x83, HDMI, 3),
        (0x85, DP, 0),
        (0x86, DP, 0),
        (0x87, DP, 1),
    ]
    .map(|(id, connector, location)| OutputId {
        id: 0x8006_1000 + id,
        connector: Some((connector, location)),
    })
    .to_vec()
}

fn watch() -> SocketWatch {
    SocketWatch::new(&ids(), PANELS.to_vec())
}

fn mode(width: u32, height: u32, hz_milli: u32) -> Option<Mode> {
    Some(Mode {
        width,
        height,
        hz_milli,
    })
}

fn display(id: u32, edid: &[u8]) -> Display {
    Display {
        id,
        answered: true,
        edid: Edid::parse(edid),
        now: mode(2560, 1080, WALL_RATE),
    }
}

fn panels() -> Vec<Display> {
    vec![
        display(PANELS[0], &lg(551_252)),
        display(PANELS[1], &lg(551_208)),
        display(PANELS[2], &bytes(LG)),
    ]
}

/// A display of another make, by its product number.
fn led(id: u32, product: u8, serial: u32) -> Display {
    let mut b = lg(serial);
    b[10] = product;
    let mut d = display(id, &b);
    d.edid.as_mut().unwrap().name = Some(format!("LED {product}"));
    d
}

fn windows(list: &[(&str, bool)]) -> Vec<SeenDisplay> {
    list.iter()
        .map(|(monitor, on_desktop)| SeenDisplay {
            monitor: monitor.to_string(),
            name: String::new(),
            vendor: 0x10de,
            modes: vec![],
            connector: None,
            on_desktop: *on_desktop,
        })
        .collect()
}

fn output(
    monitor: &str,
    lit: Option<(u32, u32)>,
    sender: Option<(bool, u32, u32)>,
) -> OutputStatus {
    let (width, height) = lit.unwrap_or_default();
    OutputStatus {
        monitor: monitor.into(),
        lead: false,
        state: wb_core::health::State::Ok,
        error: None,
        hopeless: false,
        display: DisplayState {
            specialized: true,
            target_acquired: lit.is_some(),
            width,
            height,
            hz: 60.0,
        },
        sender: sender.map(|(connected, width, height)| SenderState {
            name: "s".into(),
            connected,
            listed: true,
            width,
            height,
            last_picture_age_ms: None,
        }),
        pacing: PacingWindow {
            vblanks: 600,
            ..Default::default()
        },
        frozen_since_ms: None,
    }
}

fn wall() -> (Plan, Vec<OutputStatus>) {
    let lit = output("GSM779465795", Some((7680, 1080)), Some((true, 7680, 1080)));
    (config_wall(&Default::default()), vec![lit])
}

fn joined(w: &SocketWatch) -> Overview {
    let (plan, outputs) = wall();
    w.overview(&plan, &outputs, &[])
}

fn event(outputs: &[(&str, Option<Source>)]) -> Plan {
    Plan {
        name: "Akcia".into(),
        surround: false,
        outputs: outputs
            .iter()
            .map(|(monitor, source)| OutputPlan {
                monitor: monitor.to_string(),
                mode: None,
                source: source.clone(),
                scale: true,
                take: true,
            })
            .collect(),
    }
}

fn slice(x: u32, y: u32, width: u32, height: u32) -> Option<Crop> {
    Some(Crop {
        x,
        y,
        width,
        height,
    })
}

fn source(crop: Option<Crop>) -> Option<Source> {
    Some(Source {
        sender: "Arena - 4K".into(),
        crop,
    })
}

fn titles(o: &Overview) -> Vec<String> {
    o.cards.iter().map(Card::title).collect()
}

fn states(o: &Overview) -> Vec<&str> {
    o.cards.iter().map(|c| c.state().1).collect()
}

fn shown(o: &Overview, card: usize) -> &Shown {
    o.cards[card].display.as_ref().unwrap()
}

const ALL: [&str; 4] = ["HDMI 1", "DisplayPort 1", "DisplayPort 2", "DisplayPort 3"];

#[test]
fn seven_ids_are_four_sockets() {
    let mut w = watch();
    assert!(w.look(Ok(vec![])));
    let o = w.overview(&Plan::default(), &[], &[]);
    assert_eq!(titles(&o), ALL);
    assert_eq!(states(&o), ["voľný"; 4]);
    assert_eq!(o.cards[0].state().0, "free");
    assert_eq!(o.summary(), ("ok", "Pripojené 0 zo 4".into()));
}

#[test]
fn sockets_of_one_kind_are_numbered_together_by_location() {
    let id = |id, connector| OutputId { id, connector };
    let w = |ids: &[OutputId], there: u32| {
        let mut w = SocketWatch::new(ids, vec![]);
        w.look(Ok(vec![display(there, &[])]));
        w.overview(&Plan::default(), &[], &[])
    };
    // Mini and full size, given out of order; a USB-C and an unread connector.
    let mixed = [
        id(1, Some((0x48, 5))),
        id(2, Some((0x63, 9))),
        id(3, Some((DP, 1))),
        id(4, Some((HDMI, 2))),
        id(5, Some((0x71, 0))),
        id(6, None),
    ];
    let at = |n| {
        let o = w(&mixed, n);
        let i = o.cards.iter().position(|c| c.display.is_some()).unwrap();
        o.cards[i].title()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6].map(at),
        [
            "DisplayPort 2",
            "HDMI 2",
            "DisplayPort 1",
            "HDMI 1",
            "Neznáma zásuvka",
            "Neznáma zásuvka"
        ]
    );
    // An unnamed socket is told only with a display, and then nobody knows of how many.
    let o = w(&mixed, 6);
    assert_eq!(o.cards.len(), 5);
    assert_eq!(o.summary().1, "Pripojené 1");
    assert_eq!(w(&mixed, 1).cards.len(), 4);
}

#[test]
fn the_joined_wall_is_told_by_panels() {
    let mut w = watch();
    w.look(Ok(panels()));
    let o = joined(&w);
    assert!(o.answers);
    assert_eq!(titles(&o), ALL);
    assert_eq!(states(&o), ["pripojený", "pripojený", "pripojený", "voľný"]);
    assert_eq!(o.summary(), ("ok", "Pripojené 3 zo 4".into()));
    let rows = |card| shown(&o, card).rows();
    assert_eq!(shown(&o, 1).title(), "LG ULTRAWIDE");
    assert_eq!(
        rows(1),
        [
            ("Ide teraz", "2560 × 1080, 60 Hz".to_string()),
            ("Zvláda najviac", "2560 × 1080, 100 Hz".into()),
            ("Použitie", "spojená stena, 1. zľava".into()),
            ("Obraz", "Arena - Screen 2".into()),
        ]
    );
    assert_eq!(rows(2)[2].1, "spojená stena, 2. zľava");
    assert_eq!(rows(0)[2].1, "spojená stena, 3. zľava");
    let part = |card, x| {
        let want = Picture::Part {
            sender: "Arena - Screen 2".into(),
            width: 7680,
            height: 1080,
            part: slice(x, 0, 2560, 1080).unwrap(),
        };
        assert_eq!(shown(&o, card).picture, Some(want));
    };
    part(1, 0);
    part(2, 2560);
    part(0, 5120);
}

#[test]
fn a_missing_panel_is_marked_at_its_socket() {
    let mut w = watch();
    let mut two = panels();
    two.remove(1);
    // Not seen since the start: its name is not known.
    w.look(Ok(two.clone()));
    let o = joined(&w);
    assert_eq!(titles(&o), ALL);
    assert_eq!(o.cards[2].state(), ("failed", "chýba displej"));
    assert_eq!(o.cards[2].display, None);
    assert_eq!(
        o.cards[2].missing_text().unwrap(),
        "V presete SNV tu má byť displej (spojená stena, 2. zľava)."
    );
    assert_eq!(o.cards[1].missing_text(), None);
    assert_eq!(
        o.summary(),
        ("failed", "Pripojené 2 zo 4, 1 displej chýba".into())
    );
    // Seen, then gone.
    for read in [panels(), two] {
        w.look(Ok(read.clone()));
        w.look(Ok(read));
    }
    assert_eq!(
        joined(&w).cards[2].missing_text().unwrap(),
        "V presete SNV tu má byť LG ULTRAWIDE (spojená stena, 2. zľava)."
    );
    // No panel matters while separate outputs run.
    let o = w.overview(&event(&[]), &[], &[]);
    assert!(o.cards.iter().all(|c| c.missing.is_none()));
}

#[test]
fn a_panel_with_an_id_the_card_does_not_have_is_missing_somewhere() {
    let mut w = SocketWatch::new(&ids()[..6], PANELS.to_vec());
    w.look(Ok(vec![]));
    let o = joined(&w);
    assert_eq!(o.cards.len(), 5);
    assert_eq!(o.cards[4].title(), "Neznáma zásuvka");
    assert_eq!(
        o.cards[4].missing_text().unwrap(),
        "V presete SNV má byť pripojený displej (spojená stena, 2. zľava)."
    );
    assert_eq!(o.summary().1, "Pripojené 0 zo 4, 3 displeje chýbajú");
}

#[test]
fn another_display_in_the_place_of_a_panel_is_shown_with_the_fault() {
    let mut w = watch();
    let mut d = panels();
    // Another signal on the same socket has another id.
    d[1] = led(0x8006_1080, 1, 7);
    w.look(Ok(d));
    let o = joined(&w);
    assert_eq!(titles(&o), ALL);
    assert_eq!(o.cards[2].state().1, "chýba displej");
    assert_eq!(shown(&o, 2).title(), "LED 1");
    assert_eq!(shown(&o, 2).role, None);
    assert_eq!(o.summary().1, "Pripojené 3 zo 4, 1 displej chýba");
}

#[test]
fn a_display_beside_the_wall_is_told_as_windows_has_it() {
    let mut w = watch();
    let mut all = panels();
    all.push(led(GRABBER, 9, 5));
    w.look(Ok(all));
    let (plan, outputs) = wall();
    let last = |list: &[(&str, bool)]| {
        let o = w.overview(&plan, &outputs, &windows(list));
        let rows = shown(&o, 3).rows();
        [rows[2].1.clone(), rows[3].1.clone()]
    };
    let wall = ("GSM779465795_0F_07DD_BC", false);
    let id = "GSM77095_01_07EA_11";
    assert_eq!(
        last(&[wall, (id, true)]),
        ["plocha Windows", "nie je z wall-bridge"]
    );
    assert_eq!(
        last(&[wall, (id, false)]),
        ["nepoužitý", "nie je z wall-bridge"]
    );
    // Windows does not list it, or two that cannot be told apart.
    assert_eq!(last(&[wall]), ["neznáme", "neznáme"]);
    let twin = "GSM77095_01_07EA_22";
    assert_eq!(last(&[(id, true), (twin, false)]), ["neznáme", "neznáme"]);
    assert_eq!(last(&[(id, true), (twin, true)])[0], "plocha Windows");
}

/// Four LED processors: a 4K picture cut in four.
fn four() -> (SocketWatch, Plan, Vec<OutputStatus>) {
    let at = [0x8006_1086, 0x8006_1087, 0x8006_1083, GRABBER];
    let mut w = watch();
    let all = (1u8..5).zip(at).map(|(n, id)| led(id, n, n.into()));
    w.look(Ok(all.collect()));
    let plan = event(&[
        ("GSM77011_01_07EA_A1", source(slice(0, 0, 1920, 1080))),
        ("GSM77022_01_07EA_A2", source(slice(1920, 0, 1920, 1080))),
        ("GSM77033_01_07EA_A3", None),
        ("GSM77044", source(None)),
    ]);
    let lit = Some((1920, 1080));
    let sender = Some((true, 3840, 2160));
    let outputs = vec![
        output("1", lit, sender),
        output("2", lit, sender),
        output("3", lit, None),
        output("4", lit, sender),
    ];
    (w, plan, outputs)
}

#[test]
fn separate_outputs_show_their_slices() {
    let (w, plan, outputs) = four();
    let o = w.overview(&plan, &outputs, &[]);
    assert_eq!(states(&o), ["pripojený"; 4]);
    assert_eq!(o.summary(), ("ok", "Pripojené 4 zo 4".into()));
    assert!(o
        .cards
        .iter()
        .all(|c| c.display.as_ref().unwrap().role == Some(Role::Output)));
    assert_eq!(shown(&o, 1).title(), "LED 1");
    assert_eq!(shown(&o, 1).rows()[2].1, "výstup presetu");
    let part = |card: usize| match &shown(&o, card).picture {
        Some(Picture::Part {
            width,
            height,
            part,
            ..
        }) => Some((*width, *height, *part)),
        _ => None,
    };
    let of = |x, w, h| Some((3840, 2160, slice(x, 0, w, h).unwrap()));
    assert_eq!(part(1), of(0, 1920, 1080));
    assert_eq!(part(2), of(1920, 1920, 1080));
    assert_eq!(part(3), of(0, 3840, 2160));
    assert_eq!(shown(&o, 0).picture, Some(Picture::Black));
    assert_eq!(shown(&o, 0).rows()[3].1, "čierna");
}

#[test]
fn an_output_without_a_picture_says_why() {
    let (w, plan, mut outputs) = four();
    outputs[0] = output("1", None, Some((false, 0, 0)));
    outputs[1] = output("2", Some((1920, 1080)), Some((false, 3840, 2160)));
    // The slice reaches out of the picture that comes now, and lies outside of it.
    let mut plan = plan;
    plan.outputs[2].source = source(slice(1000, 0, u32::MAX, 500));
    outputs[2] = output("3", Some((1920, 1080)), Some((true, 1920, 1080)));
    plan.outputs[3].source = source(slice(2000, 0, 100, 100));
    outputs[3] = output("4", Some((1920, 1080)), Some((true, 1920, 1080)));
    let o = w.overview(&plan, &outputs, &[]);
    let text = |card| shown(&o, card).rows()[3].1.clone();
    assert_eq!(text(1), "žiadny, výstup nebeží");
    assert_eq!(text(2), "Arena - 4K: obraz neprichádza");
    assert_eq!(text(3), "Arena - 4K: obraz neprichádza");
    let Some(Picture::Part { part, .. }) = &shown(&o, 0).picture else {
        panic!("no picture");
    };
    assert_eq!(Some(*part), slice(1000, 0, 920, 500));
}

#[test]
fn an_unscaled_wall_shows_as_many_pixels_as_it_has() {
    let mut w = watch();
    w.look(Ok(panels()));
    let (mut plan, mut outputs) = wall();
    let mut parts = |plan: &Plan, width| {
        outputs[0].sender.as_mut().unwrap().width = width;
        let o = w.overview(plan, &outputs, &[]);
        [1, 2, 0].map(|i| match &shown(&o, i).picture {
            Some(Picture::Part { part, .. }) => Some((part.x, part.width)),
            _ => None,
        })
    };
    let all = [Some((0, 2560)), Some((2560, 2560)), Some((5120, 2560))];
    assert_eq!(parts(&plan, 9000), all);
    assert_eq!(parts(&plan, 3840), [all[0], Some((2560, 1280)), None]);
    // Scaled, the whole picture is spread over the wall.
    plan.outputs[0].scale = true;
    let thirds = [Some((0, 1280)), Some((1280, 1280)), Some((2560, 1280))];
    assert_eq!(parts(&plan, 3840), thirds);
}

#[test]
fn a_missing_output_is_told_where_its_display_was_last() {
    let (mut w, plan, outputs) = four();
    let look = |w: &mut SocketWatch, there: Vec<Display>| {
        w.look(Ok(there.clone()));
        w.look(Ok(there));
    };
    // The second display moves from DisplayPort 2 to HDMI 1, then it is pulled.
    look(&mut w, vec![led(0x8006_1083, 2, 2)]);
    look(&mut w, vec![led(0x8006_1086, 1, 1)]);
    let o = w.overview(&plan, &outputs, &[]);
    assert_eq!(titles(&o)[..4], ALL);
    // The third was on HDMI 1 as well. One of them is told there, the other without a socket.
    assert_eq!(
        o.cards[0].missing_text().unwrap(),
        "V presete Akcia tu má byť LED 2 (výstup presetu)."
    );
    assert_eq!(
        o.cards[4].missing_text().unwrap(),
        "V presete Akcia má byť pripojený LED 3 (výstup presetu)."
    );
    assert_eq!(o.cards[1].state().1, "pripojený");
    assert_eq!(o.cards[2].state().1, "voľný");
    assert_eq!(o.cards[3].state().1, "chýba displej");
    assert_eq!(o.summary().1, "Pripojené 1 zo 4, 3 displeje chýbajú");
}

#[test]
fn an_output_that_was_never_seen_is_called_by_its_id() {
    let mut w = watch();
    w.look(Ok(vec![]));
    let plan = event(&[("LED0001", None)]);
    let o = w.overview(&plan, &[], &[]);
    let m = o.cards[4].missing.clone();
    assert_eq!(
        m,
        Some(Missing {
            preset: "Akcia".into(),
            display: Some("LED0001".into()),
            role: Role::Output
        })
    );
    assert_eq!(o.cards.len(), 5);
    // Windows has it: only the socket is not known.
    let o = w.overview(&plan, &[], &windows(&[("LED0001_1C_07E8_1", false)]));
    assert_eq!(o.cards.len(), 4);
    let five = event(&[
        ("A", None),
        ("B", None),
        ("C", None),
        ("D", None),
        ("E", None),
    ]);
    let text = w.overview(&five, &[], &[]).summary().1;
    assert_eq!(text, "Pripojené 0 zo 4, 5 displejov chýba");
}

#[test]
fn displays_with_the_same_serial_number_are_not_told_apart() {
    let mut w = watch();
    let twins = vec![led(0x8006_1086, 1, 0), led(0x8006_1083, 1, 0)];
    w.look(Ok(twins));
    let (a, b) = ("GSM77010_01_07EA_A", "GSM77010_01_07EA_B");
    let list = windows(&[(a, false), (b, false)]);
    let lit = output("x", Some((1920, 1080)), None);
    let o = w.overview(&event(&[(a, None)]), std::slice::from_ref(&lit), &list);
    for card in [0, 1] {
        assert_eq!(
            (shown(&o, card).role, &shown(&o, card).picture),
            (None, &None)
        );
    }
    assert_eq!(o.summary().0, "ok");
    // One is left for two outputs: which one is not known, but one is missing.
    let one = vec![led(0x8006_1086, 1, 0)];
    w.look(Ok(one.clone()));
    w.look(Ok(one));
    let both = event(&[(a, None), (b, None)]);
    let o = w.overview(&both, &[lit.clone(), lit], &windows(&[(a, false)]));
    assert_eq!(shown(&o, 1).role, None);
    assert_eq!(o.summary().1, "Pripojené 1 zo 4, 1 displej chýba");
}

#[test]
fn what_was_not_read_is_unknown() {
    let mut w = watch();
    let blind = Display {
        id: PANELS[0],
        answered: true,
        edid: None,
        now: None,
    };
    w.look(Ok(vec![blind]));
    let o = w.overview(&event(&[("LED0001", None)]), &[], &[]);
    let d = shown(&o, 1);
    assert_eq!(d.title(), "Neznámy displej");
    assert!(d.rows().iter().all(|(_, v)| v == "neznáme"), "{d:?}");
    // The wall's preset knows its place by the id, but not the mode.
    let o = joined(&w);
    let rows = shown(&o, 1).rows();
    assert_eq!(rows[0].1, "neznáme");
    assert_eq!(rows[1].1, "neznáme");
    assert_eq!(rows[2].1, "spojená stena, 1. zľava");
}

#[test]
fn a_card_that_does_not_answer_has_no_cards() {
    let mut w = watch();
    let failed = (
        "failed",
        "Karta NVIDIA neodpovedá, zásuvky sa nedajú zistiť.".to_string(),
    );
    // Before the first read.
    assert_eq!(joined(&w), Overview::default());
    assert_eq!(joined(&w).summary(), failed);
    w.look(Ok(panels()));
    assert_eq!(joined(&w).cards.len(), 4);
    w.look(Err("GetEDID = -1".into()));
    assert!(w.look(Err("GetEDID = -1".into())));
    assert_eq!(joined(&w), Overview::default());
    // And back.
    w.look(Ok(panels()));
    assert!(w.look(Ok(panels())));
    assert_eq!(joined(&w).summary().0, "ok");
}

#[test]
fn a_change_is_told_when_two_reads_agree() {
    let mut w = watch();
    assert!(w.look(Ok(panels())));
    assert!(!w.look(Ok(panels())));
    // The plug bounces.
    let mut two = panels();
    two.pop();
    assert!(!w.look(Ok(two.clone())));
    assert!(!w.look(Ok(panels())));
    assert!(!w.look(Ok(two.clone())));
    assert_eq!(joined(&w).cards[0].state().1, "pripojený");
    assert!(w.look(Ok(two.clone())));
    assert_eq!(joined(&w).cards[0].state().1, "chýba displej");
    assert!(!w.look(Ok(two)));
}

#[test]
fn rates_are_written_as_people_call_them() {
    let mut w = watch();
    let text = |hz: u32| {
        let mut d = panels();
        d[0].now = mode(1920, 1080, hz);
        w = watch();
        w.look(Ok(d));
        shown(&joined(&w), 1).rows()[0].1.clone()
    };
    let mut text = text;
    assert_eq!(text(59_978), "1920 × 1080, 60 Hz");
    assert_eq!(text(60_030), "1920 × 1080, 60 Hz");
    assert_eq!(text(60_031), "1920 × 1080, 60,03 Hz");
    assert_eq!(text(74_991), "1920 × 1080, 75 Hz");
    assert_eq!(text(59_939), "1920 × 1080, 59,94 Hz");
    assert_eq!(text(59_945), "1920 × 1080, 59,95 Hz");
    assert_eq!(text(23_976), "1920 × 1080, 23,98 Hz");
    assert_eq!(text(50_000), "1920 × 1080, 50 Hz");
}

#[test]
fn of_how_many_is_said_in_slovak() {
    let text = |n: u32| {
        let ids: Vec<_> = (0..n)
            .map(|id| OutputId {
                id,
                connector: Some((DP, id)),
            })
            .collect();
        let mut w = SocketWatch::new(&ids, vec![]);
        w.look(Ok(vec![]));
        w.overview(&Plan::default(), &[], &[]).summary().1
    };
    assert_eq!(text(3), "Pripojené 0 z 3");
    assert_eq!(text(5), "Pripojené 0 z 5");
    assert_eq!(text(6), "Pripojené 0 zo 6");
    assert_eq!(text(7), "Pripojené 0 zo 7");
}

#[test]
fn the_preset_page_uses_the_same_names() {
    let named = |kind, number| Some(Connector { kind, number });
    let info = |monitor: &str, connector| DisplayInfo {
        monitor: monitor.into(),
        name: "LED".into(),
        modes: vec![],
        connector,
        on_desktop: false,
    };
    // Windows calls the display at DisplayPort 1 "DisplayPort 2" (SNV, 23.12.2026).
    let seen = || {
        vec![
            info(
                "GSM7794551252_01_07EA_F3",
                named(ConnectorKind::DisplayPort, Some(2)),
            ),
            info("GSM7794551208_01_07EA_F3", None),
            info("OTHER", named(ConnectorKind::Hdmi, Some(1))),
        ]
    };
    let label = |d: &[DisplayInfo]| -> Vec<Option<String>> {
        d.iter().map(|d| d.connector.map(|c| c.label())).collect()
    };
    let some = |s: &str| Some(s.to_string());
    let mut w = watch();
    // Not read: Windows' names stay.
    let mut d = seen();
    w.name_displays(&mut d);
    assert_eq!(d, seen());
    w.look(Ok(panels()));
    w.name_displays(&mut d);
    // A display that is not found loses the number, which could be another socket's name.
    let want = [some("DisplayPort 1"), some("DisplayPort 2"), some("HDMI")];
    assert_eq!(label(&d), want);
    // Without the connector call there are no names to give.
    let blind: Vec<_> = ids()
        .iter()
        .map(|i| OutputId {
            connector: None,
            ..*i
        })
        .collect();
    let mut w = SocketWatch::new(&blind, PANELS.to_vec());
    w.look(Ok(panels()));
    let mut d = seen();
    w.name_displays(&mut d);
    assert_eq!(d, seen());
    // Two displays with the same serial number: neither gets the name of a socket.
    let mut w = watch();
    w.look(Ok(vec![led(0x8006_1086, 1, 0)]));
    let hdmi = named(ConnectorKind::Hdmi, Some(1));
    let mut d = vec![
        info("GSM77010_01_07EA_A", hdmi),
        info("GSM77010_01_07EA_B", hdmi),
    ];
    w.name_displays(&mut d);
    assert_eq!(label(&d), [some("HDMI"), some("HDMI")]);
}

#[test]
fn the_page_reads_the_overview_back() {
    let mut w = watch();
    w.look(Ok(panels()));
    let o = joined(&w);
    let json = serde_json::to_value(&o).unwrap();
    assert_eq!(json["answers"], true);
    assert_eq!(json["cards"][1]["socket"]["number"], 1);
    assert_eq!(json["cards"][1]["display"]["role"]["joined"], 1);
    assert_eq!(json["cards"][3]["display"], serde_json::Value::Null);
    assert_eq!(serde_json::from_value::<Overview>(json).unwrap(), o);
}

#[test]
fn another_display_never_gives_a_missing_panel_its_name() {
    let mut w = watch();
    let text = |w: &SocketWatch| joined(w).cards[2].missing_text().unwrap();
    // An LED processor hung on the panel's socket for an event.
    w.look(Ok(vec![led(PANELS[1], 1, 1)]));
    for _ in 0..2 {
        w.look(Ok(vec![]));
    }
    let unnamed = "V presete SNV tu má byť displej (spojená stena, 2. zľava).";
    assert_eq!(text(&w), unnamed);
    // The panel itself was there before it.
    for read in [panels(), vec![led(PANELS[1], 1, 1)], vec![]] {
        w.look(Ok(read.clone()));
        w.look(Ok(read));
    }
    assert!(text(&w).contains("LG ULTRAWIDE"));
}

#[test]
fn a_picture_is_unknown_before_the_first_window() {
    let (w, plan, mut outputs) = four();
    for o in &mut outputs {
        o.pacing.vblanks = 0;
    }
    let o = w.overview(&plan, &outputs, &[]);
    assert_eq!(shown(&o, 1).picture, None);
    assert_eq!(shown(&o, 1).rows()[3].1, "neznáme");
    // A black output is black at once.
    assert_eq!(shown(&o, 0).picture, Some(Picture::Black));
}

#[test]
fn one_id_that_does_not_answer_hides_only_its_own_socket() {
    let silent = |id| Display {
        id,
        answered: false,
        edid: None,
        now: None,
    };
    let mut w = watch();
    let mut d = panels();
    d[1] = silent(PANELS[1]);
    w.look(Ok(d));
    let o = joined(&w);
    assert_eq!(titles(&o), ALL);
    assert_eq!(states(&o), ["pripojený", "pripojený", "neznáme", "voľný"]);
    assert_eq!(o.cards[2].state().0, "degraded");
    // Nobody knows that the panel is missing.
    assert_eq!(o.summary(), ("ok", "Pripojené 2 zo 4".into()));
    // The socket's other id has a display.
    let mut w = watch();
    w.look(Ok(vec![silent(0x8006_1080), panels().remove(1)]));
    assert_eq!(joined(&w).cards[2].state().1, "pripojený");
}

#[test]
fn reads_that_never_agree_do_not_keep_the_old_cards() {
    let mut w = watch();
    w.look(Ok(panels()));
    let flicker = |i: u32| {
        let mut d = panels();
        d[0].now = mode(1920, 1080, 50_000 + i);
        Ok(d)
    };
    let told: Vec<bool> = (0..9).map(|i| w.look(flicker(i))).collect();
    let want = [false, false, false, true, false, false, false, true, false];
    assert_eq!(told, want);
    // Two that agree start the count again.
    assert!(w.look(flicker(8)));
    let told: Vec<bool> = (10..14).map(|i| w.look(flicker(i))).collect();
    assert_eq!(told, [false, false, false, true]);
}

#[test]
fn a_card_without_names_does_not_say_of_how_many() {
    let mut w = SocketWatch::new(
        &[OutputId {
            id: 1,
            connector: None,
        }],
        vec![],
    );
    w.look(Ok(vec![]));
    let o = w.overview(&Plan::default(), &[], &[]);
    assert_eq!(o.summary(), ("ok", "Pripojené 0".into()));
}
