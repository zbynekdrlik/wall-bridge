//! What hangs on the made-up card (#47). A venue is chosen by the third argument, and again by
//! every line on the standard input. Without one the card does not answer.

use wb_core::config::Config;
use wb_core::edid::Edid;
use wb_core::pacing::PacingWindow;
use wb_core::plan::{config_wall, OutputPlan, Plan};
use wb_core::preset::{Crop, Mode, Source};
use wb_core::sender::SenderState;
use wb_core::sockets::{Display, OutputId, Read};
use wb_core::status::{DisplayState, OutputStatus, Status};
use wb_service::inventory::InventorySource;

const HDMI: u32 = 0x8006_1083;
/// DisplayPort 1 to 3.
const PORTS: [u32; 3] = [0x8006_1086, 0x8006_1087, 0x8006_1081];

pub fn ids() -> Vec<OutputId> {
    let port = |(at, id): (usize, &u32)| OutputId {
        id: *id,
        connector: Some((0x46, at as u32)),
    };
    let mut ids: Vec<_> = PORTS.iter().enumerate().map(port).collect();
    ids.push(OutputId {
        id: HDMI,
        connector: Some((0x61, 3)),
    });
    ids
}

/// The engine runs the venue's preset, and the card has its displays.
pub fn enter(venue: &str, status: &std::sync::RwLock<Status>, source: &InventorySource) {
    let read = read(venue).unwrap_or_else(|| panic!("no venue {venue}"));
    {
        let mut s = status.write().expect("status lock");
        let (plan, sender) = match venue {
            "event" => (event(), ("Arena - 4K", 3840, 2160)),
            _ => (
                config_wall(&Config::default()),
                ("Arena - Screen 2", 7680, 1080),
            ),
        };
        let size = match venue {
            "event" => (1920, 1080),
            _ => (7680, 1080),
        };
        s.outputs = plan.outputs.iter().map(|o| lit(o, size, sender)).collect();
        s.outputs[0].lead = true;
        s.preset.running = plan.name.clone();
        s.preset.plan = plan;
    }
    // Two equal reads are a change.
    source.look_at_sockets(read.clone());
    source.look_at_sockets(read);
}

fn read(venue: &str) -> Option<Read> {
    let panel = |n: usize, id| display(id, &format!("GSM7794{n}_01_07EA_"), "LG ULTRAWIDE", WALL);
    let wall = [PORTS[0], PORTS[1], HDMI];
    let panels = wall.iter().enumerate().map(|(n, id)| panel(n, *id));
    Some(match venue {
        "snv" => Ok(panels.collect()),
        "missing" => {
            let mut there: Vec<_> = panels.filter(|d| d.id != PORTS[1]).collect();
            // On the Windows desktop, see `displays` in main.rs.
            there.push(display(
                PORTS[2],
                "OPERATOR_1C_07E8_",
                "Monitor operátora",
                FHD,
            ));
            Ok(there)
        }
        "event" => {
            let led = |(n, id): (usize, u32)| {
                let key = format!("LED000{}_1C_07E8_", n + 1);
                display(id, &key, &format!("LED procesor {}", n + 1), FHD)
            };
            let at = [PORTS[0], PORTS[1], HDMI, PORTS[2]];
            Ok(at.into_iter().enumerate().map(led).collect())
        }
        "fails" => Err("GetEDID = -1".into()),
        _ => return None,
    })
}

/// What a display runs and the best it takes.
const WALL: [(u32, u32, u32); 2] = [(2560, 1080, 59_978), (2560, 1080, 100_000)];
const FHD: [(u32, u32, u32); 2] = [(1920, 1080, 50_000), (1920, 1080, 60_000)];

fn display(id: u32, key: &str, name: &str, modes: [(u32, u32, u32); 2]) -> Display {
    let [now, best] = modes.map(|(width, height, hz_milli)| {
        Some(Mode {
            width,
            height,
            hz_milli,
        })
    });
    Display {
        id,
        answered: true,
        edid: Some(Edid {
            key: key.into(),
            name: Some(name.into()),
            best,
        }),
        now,
    }
}

/// Four LED processors with a quarter of a 4K picture each.
fn event() -> Plan {
    let output = |n: u32| OutputPlan {
        monitor: format!("LED000{}_1C_07E8_{}", n + 1, n + 1),
        mode: None,
        source: Some(Source {
            sender: "Arena - 4K".into(),
            crop: Some(Crop {
                x: n % 2 * 1920,
                y: n / 2 * 1080,
                width: 1920,
                height: 1080,
            }),
        }),
        scale: true,
        take: true,
    };
    Plan {
        name: "Akcia".into(),
        surround: false,
        outputs: (0..4).map(output).collect(),
    }
}

fn lit(o: &OutputPlan, size: (u32, u32), sender: (&str, u32, u32)) -> OutputStatus {
    OutputStatus {
        hopeless: false,
        frozen_since_ms: None,
        monitor: o.monitor.clone(),
        lead: false,
        state: wb_core::health::State::Ok,
        error: None,
        display: DisplayState {
            specialized: true,
            target_acquired: true,
            width: size.0,
            height: size.1,
            hz: 60.0,
        },
        sender: Some(SenderState {
            name: sender.0.into(),
            connected: true,
            listed: true,
            width: sender.1,
            height: sender.2,
            last_picture_age_ms: Some(20),
        }),
        pacing: PacingWindow {
            vblanks: 600,
            ..Default::default()
        },
    }
}
