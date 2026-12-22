//! Serves the real dashboard and status API with a fixed status, for the Playwright test
//! (`e2e/`; listens on all interfaces so the page can also be opened by IP, an insecure context like SNV). Usage: `cargo run -p wb-service --example dashboard_fixture -- <port> <state>`.

use std::sync::{Arc, RwLock};
use wb_core::health::{Reason, State};
use wb_core::pacing::PacingWindow;
use wb_core::sender::SenderState;
use wb_core::status::{DisplayState, OutputStatus, Status, TopologyState};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(18930);
    let state = match args.next().as_deref() {
        Some("degraded") => State::Degraded(vec![Reason::SenderLost]),
        Some("failed") => State::Failed(vec![Reason::DisplayNotAcquired]),
        _ => State::Ok,
    };
    let display = DisplayState {
        specialized: true,
        target_acquired: true,
        width: 7680,
        height: 1080,
        hz: 59.978,
    };
    let status = Status {
        version: env!("CARGO_PKG_VERSION").into(),
        uptime_s: 42,
        topology: TopologyState {
            matches: true,
            last_restore_ms: None,
            failures: 0,
            gave_up: false,
        },
        sender: SenderState {
            name: "Arena - Screen 2".into(),
            connected: true,
            listed: true,
            width: 7680,
            height: 1080,
            last_picture_age_ms: Some(33),
        },
        pacing: PacingWindow {
            vblanks: 600,
            new: 300,
            repeats: 300,
            ..Default::default()
        },
        warnings: vec![],
        slow_shows: vec![],
        slow_shows_total: 0,
        preset: Default::default(),
        // The wall of the preset "SNV", the only one that runs here.
        outputs: vec![OutputStatus {
            monitor: wb_core::config::Config::default().wall.monitor,
            lead: true,
            state: state.clone(),
            error: None,
            display: display.clone(),
            sender: None,
            pacing: Default::default(),
        }],
        state,
        display,
    };
    let app = wb_service::api::router(
        Arc::new(RwLock::new(status)),
        Arc::new(RwLock::new(wb_core::window_log::WindowLog::new(
            wb_core::window_log::WINDOW_LOG_LEN,
        ))),
        Arc::new(wb_service::presets::PresetStore::open(
            std::env::temp_dir().join(format!("wb-fixture-{}.json", std::process::id())),
            &wb_core::config::Config::default(),
        )),
        Arc::new(wb_service::inventory::InventorySource::new(inventory)),
        Arc::default(),
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind");
    println!("listening on {port}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("serve");
}

/// Made-up displays and Spout senders for the preset page (#40).
fn inventory() -> wb_core::preset_edit::Inventory {
    use wb_core::preset::{Mode, PresetFile};
    use wb_core::preset_edit::{DisplayInfo, Inventory, SenderInfo};
    let mode = |width, height, hz_milli| Mode {
        width,
        height,
        hz_milli,
    };
    let mut wide =
        PresetFile::from_config(&wb_core::config::Config::default()).presets[0].outputs[0].clone();
    wide.source = None;
    let mut senders = vec![
        SenderInfo {
            name: "Arena - Screen 2".into(),
            width: 7680,
            height: 1080,
        },
        SenderInfo {
            name: "Arena - 4K".into(),
            width: 3840,
            height: 2160,
        },
    ];
    senders.extend((1..=4).map(|i| SenderInfo {
        name: format!("Arena - LED {i}"),
        width: 1920,
        height: 1080,
    }));
    Inventory {
        displays: (1..=4)
            .map(|i| DisplayInfo {
                monitor: format!("LED000{i}_1C_07E8_{i}"),
                name: format!("LED procesor {i}"),
                modes: vec![
                    mode(1920, 1080, 60_000),
                    mode(1920, 1080, 59_940),
                    mode(1920, 1080, 50_000),
                    mode(3840, 2160, 60_000),
                ],
            })
            .collect(),
        senders,
        surround: Some(wide),
    }
}
