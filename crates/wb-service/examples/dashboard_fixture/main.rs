//! Serves the real dashboard and status API with a fixed status, for the Playwright test
//! (`e2e/`; listens on all interfaces so the page can also be opened by IP, an insecure context like SNV). Usage: `cargo run -p wb-service --example dashboard_fixture -- <port> <state> [<venue>]`
//! (port 0 = any free one; venues: `venue.rs`).

mod venue;

use std::sync::{Arc, RwLock};
use wb_core::health::{Reason, State};
use wb_core::pacing::PacingWindow;
use wb_core::sender::SenderState;
use wb_core::status::{DisplayState, OutputStatus, PresetState, Status, TopologyState};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(18930);
    let state = match args.next().as_deref() {
        Some("degraded") => State::Degraded(vec![Reason::SenderLost]),
        Some("failed") => State::Failed(vec![Reason::DisplayNotAcquired]),
        _ => State::Ok,
    };
    let venue = args.next();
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
        preset: PresetState {
            running: "SNV".into(),
            ..Default::default()
        },
        // The wall of the preset "SNV", the only one that runs here.
        outputs: vec![OutputStatus {
            hopeless: false,
            frozen_since_ms: None,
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
    let status = Arc::new(RwLock::new(status));
    let presets = Arc::new(wb_service::presets::PresetStore::open(
        std::env::temp_dir().join(format!("wb-fixture-{}.json", std::process::id())),
        &wb_core::config::Config::default(),
    ));
    let (st, store) = (status.clone(), presets.clone());
    let requests = presets.connect_engine();
    std::thread::spawn(move || switch(&st, &store, requests));
    let asked = wb_service::api::Asked::default();
    let (st, board) = (status.clone(), asked.freeze.clone());
    std::thread::spawn(move || freeze(&st, &board));
    let inventory = Arc::new(
        wb_service::inventory::InventorySource::new(
            wb_core::config::Config::default(),
            |_| Some(displays()),
            senders,
        )
        .with_sockets(&venue::ids()),
    );
    if let Some(v) = venue {
        venue::enter(&v, &status, &inventory);
    }
    let (st, source) = (status.clone(), inventory.clone());
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            venue::enter(&line.expect("standard input"), &st, &source);
        }
    });
    let app = wb_service::api::router(
        status,
        Arc::new(RwLock::new(wb_core::window_log::WindowLog::new(
            wb_core::window_log::WINDOW_LOG_LEN,
        ))),
        Arc::default(),
        presets,
        inventory,
        asked,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    println!("listening on {port}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("serve");
}

/// Stands for an output after an Arena crash (#48): frozen until the button is pressed, and again
/// a while later, for the next test.
fn freeze(status: &RwLock<Status>, board: &wb_service::freeze::Board) {
    const AGAIN: std::time::Duration = std::time::Duration::from_secs(4);
    let set = |since| status.write().expect("status lock").outputs[0].frozen_since_ms = since;
    loop {
        let asked = board.live_asked();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        set(Some(now.expect("clock").as_millis() as u64));
        while board.live_asked() == asked {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        set(None);
        std::thread::sleep(AGAIN);
    }
}

/// Stands for the engine: a preset is up after the shortest time a real one
/// takes, long enough for the pushed status to show the switch. One with "nejde" in its name
/// never is, nor the joined wall with "Arena - LED 1".
fn switch(
    status: &RwLock<Status>,
    presets: &wb_service::presets::PresetStore,
    requests: std::sync::mpsc::Receiver<wb_service::presets::SwitchRequest>,
) {
    let set = |p: PresetState| {
        let mut s = status.write().expect("status lock");
        let plan = std::mem::take(&mut s.preset.plan);
        s.preset = PresetState { plan, ..p };
    };
    for r in requests {
        let before = presets.get().active;
        let name = r.preset.name.clone();
        set(PresetState {
            running: name.clone(),
            switching: true,
            ..Default::default()
        });
        presets.hold(true);
        std::thread::sleep(std::time::Duration::from_millis(
            wb_core::switcher::SETTLE_MS,
        ));
        presets.hold(false);
        let led = |o: &wb_core::preset::Output| {
            let source = o.source.as_ref();
            source.is_some_and(|s| s.sender == "Arena - LED 1")
        };
        let wrong = r.preset.surround && r.preset.outputs.iter().any(led);
        if name.contains("nejde") || wrong {
            let why = "Výstup 1 (LED0001): displej sa nepodarilo získať.";
            let error = Some(wb_core::switcher::not_on(&name, &before, why));
            set(PresetState {
                running: before,
                error,
                ..Default::default()
            });
            let _ = r.reply.send(Err(why.into()));
        } else {
            presets.confirm(&r.preset).expect("saved preset");
            set(PresetState {
                running: name,
                ..Default::default()
            });
            let _ = r.reply.send(Ok(()));
        }
    }
}

/// Made-up Spout senders for the preset page (#40).
fn senders() -> Vec<wb_core::preset_edit::SenderInfo> {
    let sender = |name: &str, width, height| wb_core::preset_edit::SenderInfo {
        name: name.into(),
        width,
        height,
    };
    let mut senders = vec![
        sender("Arena - Screen 2", 7680, 1080),
        sender("Arena - 4K", 3840, 2160),
    ];
    senders.extend((1..=4).map(|i| sender(&format!("Arena - LED {i}"), 1920, 1080)));
    senders
}

/// Made-up displays: four LED processors, and the operator's own monitor, which stays on the
/// Windows desktop.
fn displays() -> Vec<wb_core::preset_edit::SeenDisplay> {
    use wb_core::connector::{Connector, ConnectorKind};
    use wb_core::preset_edit::SeenDisplay;
    let seen = |i: u32, id: &str, name: String, socket: Option<(ConnectorKind, u32)>| SeenDisplay {
        monitor: format!("{id}_1C_07E8_{i}"),
        name,
        vendor: 0x10de,
        modes: vec![
            (1920, 1080, 60_000),
            (1920, 1080, 59_940),
            (1920, 1080, 50_000),
            (3840, 2160, 60_000),
        ],
        connector: socket.map(|(kind, n)| Connector {
            kind,
            number: Some(n),
        }),
        on_desktop: i == 5,
    };
    // HDMI 1, DisplayPort 1 and 2; the socket of the fourth is unknown.
    let socket = |i| match i {
        1 => Some((ConnectorKind::Hdmi, 1)),
        2 | 3 => Some((ConnectorKind::DisplayPort, i - 1)),
        _ => None,
    };
    let led = |i| {
        seen(
            i,
            &format!("LED000{i}"),
            format!("LED procesor {i}"),
            socket(i),
        )
    };
    let mut all: Vec<_> = (1..=4).map(led).collect();
    all.push(seen(5, "OPERATOR", "Monitor operátora".into(), None));
    all
}
