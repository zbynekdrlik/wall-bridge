//! `GET /api/status` (JSON), `GET /api/ws` (the same JSON, pushed every second),
//! `GET /api/windows?since_ms=` (the last hour of 10 s pacing windows, #36), the dashboard
//! (the Leptos app from `crates/wb-ui`, embedded at build time, #31), `GET`/`PUT /api/presets`
//! with `POST /api/presets/activate` and `GET /api/inventory` (the output presets, #40),
//! `GET /api/sockets` (every socket of the card and what hangs on it, #47),
//! `POST /api/inventory/displays` (reads the displays from the card again), `POST /api/outputs/numbers` (each output shows its
//! number for a while, #40), `POST /api/outputs/live` (a frozen picture gives way at once, #48) and `POST /api/stop` (loopback only).

use crate::freeze::Board;
use crate::inventory::InventorySource;
use crate::numbers::Numbers;
use crate::presets::{Edit, PresetStore, SaveError};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tracing::{debug, info, warn};
use wb_core::arrivals::{Arrival, ArrivalLog};
use wb_core::numbers::Request;
use wb_core::preset::{Preset, PresetFile};
use wb_core::preset_save::{ACTIVE_CHANGED, STALE};
use wb_core::status::Status;
use wb_core::text_cache::TextCache;
use wb_core::window_log::{WindowLog, WindowRecord};

pub type Shared = Arc<RwLock<Status>>;
/// When the lead output's last new pictures came, served on `/api/arrivals` (#33).
pub type SharedArrivals = Arc<Mutex<ArrivalLog>>;

/// The engine's last reporting windows, served on `/api/windows` (#36).
pub type SharedWindows = Arc<RwLock<WindowLog>>;

/// How often `/api/ws` pushes the status.
pub const WS_PUSH: Duration = Duration::from_secs(1);

/// Open dashboard sockets at most; more are refused with 503 (any LAN host can connect).
pub const MAX_SOCKETS: usize = 16;

/// A client that does not take a push within this long is dropped (it stopped reading).
pub const WS_SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// Trunk's `dist/` of `crates/wb-ui`. Built before wb-service (`trunk build --release` in
/// `crates/wb-ui`, or the CI `ui` job); the build fails without it, so no exe ships without
/// the dashboard.
#[derive(rust_embed::Embed)]
#[folder = "../wb-ui/dist/"]
#[exclude = ".*"]
struct Ui;

/// What the page asks of the running outputs; their workers look at it.
#[derive(Clone, Default)]
pub struct Asked {
    pub numbers: Arc<Numbers>,
    pub freeze: Arc<Board>,
}

#[derive(Clone)]
struct ApiState {
    status: Shared,
    windows: SharedWindows,
    arrivals: SharedArrivals,
    presets: Arc<PresetStore>,
    inventory: Arc<InventorySource>,
    asked: Asked,
    /// Set by `POST /api/stop`; the engine leaves its loop between probes and exits (#20).
    stop: Arc<AtomicBool>,
    /// The status JSON for the sockets, built at most once per [`WS_PUSH`] for all of them,
    /// so open dashboards add no reads of the engine's status lock.
    text: Arc<Mutex<TextCache>>,
    sockets: Arc<Semaphore>,
    epoch: Instant,
}

/// The server must be served with `into_make_service_with_connect_info::<SocketAddr>()`,
/// so `/api/stop` can tell loopback callers from the LAN.
pub fn router(
    status: Shared,
    windows: SharedWindows,
    arrivals: SharedArrivals,
    presets: Arc<PresetStore>,
    inventory: Arc<InventorySource>,
    asked: Asked,
    stop: Arc<AtomicBool>,
) -> Router {
    Router::new()
        .route("/api/status", get(status_json))
        .route("/api/ws", get(status_ws))
        .route("/api/windows", get(windows_json))
        .route("/api/arrivals", get(arrivals_json))
        .route("/api/presets", get(presets_json).put(save_presets))
        .route("/api/presets/activate", post(activate_preset))
        .route("/api/inventory", get(inventory_json))
        .route("/api/inventory/displays", post(read_displays))
        .route("/api/sockets", get(sockets_json))
        .route("/api/outputs/numbers", post(show_numbers))
        .route("/api/outputs/live", post(show_live))
        .route("/api/stop", post(stop_engine))
        .fallback(ui_file)
        .with_state(ApiState {
            status,
            windows,
            arrivals,
            presets,
            inventory,
            asked,
            stop,
            text: Arc::new(Mutex::new(TextCache::new(WS_PUSH.as_millis() as u64))),
            sockets: Arc::new(Semaphore::new(MAX_SOCKETS)),
            epoch: Instant::now(),
        })
}

fn status_text(s: &ApiState) -> Arc<str> {
    let now_ms = s.epoch.elapsed().as_millis() as u64;
    s.text.lock().expect("text cache poisoned").get(now_ms, || {
        let body = s.status.read().expect("status lock poisoned").clone();
        serde_json::to_string(&body).expect("status serializes")
    })
}

async fn status_json(State(s): State<ApiState>) -> impl IntoResponse {
    let body = s.status.read().expect("status lock poisoned").clone();
    ([(header::CACHE_CONTROL, "no-store")], Json(body))
}

#[derive(serde::Deserialize)]
struct WindowsQuery {
    /// Unix ms; windows that started earlier are left out.
    since_ms: Option<u64>,
}

#[derive(serde::Serialize)]
struct WindowsBody {
    windows: Vec<WindowRecord>,
}

/// The kept windows that started at or after `since_ms` (all without it), oldest first. A
/// `since_ms` that is not a number is answered 400 by the query extractor.
async fn windows_json(
    State(s): State<ApiState>,
    Query(q): Query<WindowsQuery>,
) -> impl IntoResponse {
    let since_ms = q.since_ms.unwrap_or(0);
    let windows = s
        .windows
        .read()
        .expect("window log lock poisoned")
        .since(since_ms);
    debug!(since_ms, windows = windows.len(), "windows read");
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(WindowsBody { windows }),
    )
}

#[derive(serde::Serialize)]
struct ArrivalsBody {
    sender: String,
    /// Ticks of `QueryPerformanceCounter` per second.
    qpc_hz: i64,
    /// The counter now, so a reader can tell how old the last picture is.
    qpc_now: i64,
    arrivals: Vec<Arrival>,
}

/// When the lead output's last new pictures came, oldest first, in the PC's own counter: for a
/// sender on this PC that follows Arena's frames.
async fn arrivals_json(State(s): State<ApiState>) -> impl IntoResponse {
    let log = s
        .arrivals
        .lock()
        .expect("arrival log lock poisoned")
        .clone();
    let body = ArrivalsBody {
        sender: log.sender().to_string(),
        qpc_hz: crate::qpc::hz(),
        qpc_now: crate::qpc::now(),
        arrivals: log.arrivals(),
    };
    ([(header::CACHE_CONTROL, "no-store")], Json(body))
}

/// Header a change of the presets must carry; see [`STOP_HEADER`] for why it keeps other web
/// pages out. The page is used from the LAN, so there is no loopback check.
pub const EDIT_HEADER: &str = "X-WallBridge-Edit";

async fn presets_json(State(s): State<ApiState>) -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-store")], Json(s.presets.get()))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetList {
    /// The list as the page read it before the edit.
    base: Vec<Preset>,
    presets: Vec<Preset>,
}

async fn inventory_json(State(s): State<ApiState>) -> impl IntoResponse {
    let body = tokio::task::spawn_blocking(move || s.inventory.get())
        .await
        .expect("inventory read panicked");
    ([(header::CACHE_CONTROL, "no-store")], Json(body))
}

async fn sockets_json(State(s): State<ApiState>) -> impl IntoResponse {
    let status = s.status.read().expect("status lock poisoned").clone();
    // Waits while the displays are read from the card.
    let body = tokio::task::spawn_blocking(move || s.inventory.overview(&status))
        .await
        .expect("sockets read panicked");
    ([(header::CACHE_CONTROL, "no-store")], Json(body))
}

/// The button that reads the displays from the card again. It can cost a running output a
/// refresh, so it needs the edit header.
async fn read_displays(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !may_edit(peer, &headers, "displays") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let running: Vec<String> = {
        let st = s.status.read().expect("status lock poisoned");
        let lit = st.outputs.iter().filter(|o| o.display.target_acquired);
        lit.map(|o| o.monitor.clone()).collect()
    };
    let body = tokio::task::spawn_blocking(move || s.inventory.read_again(&running))
        .await
        .expect("inventory read panicked");
    Json(body).into_response()
}

/// Saves the list of presets. The outputs do not change.
async fn save_presets(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<PresetList>,
) -> Response {
    change(peer, &headers, "save", async {
        s.presets.save(&body.base, body.presets)
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Activate {
    name: String,
    /// A changed form of it, not saved yet: the way to change the running preset.
    #[serde(default)]
    edit: Option<ActivateEdit>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivateEdit {
    preset: Preset,
    base: Vec<Preset>,
}

/// Puts a preset on the outputs. Answers when they run, or 409 with the reason when the
/// previous preset stays.
async fn activate_preset(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Activate>,
) -> Response {
    let edit = body.edit.map(|e| Edit {
        preset: e.preset,
        base: e.base,
    });
    change(
        peer,
        &headers,
        "activate",
        s.presets.switch(&body.name, edit),
    )
    .await
}

async fn change(
    peer: SocketAddr,
    headers: &HeaderMap,
    what: &str,
    run: impl Future<Output = Result<PresetFile, SaveError>>,
) -> Response {
    if !may_edit(peer, headers, what) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match run.await {
        Ok(file) => {
            info!(%peer, what, active = %file.active, "presets changed on the page");
            Json(file).into_response()
        }
        Err(e) => {
            warn!(%peer, what, err = ?e, "preset change failed");
            let code = match e {
                SaveError::Refused(why) => return (StatusCode::CONFLICT, why).into_response(),
                SaveError::Stale => {
                    return (StatusCode::PRECONDITION_FAILED, STALE).into_response()
                }
                SaveError::ActiveChanged => {
                    return (StatusCode::CONFLICT, ACTIVE_CHANGED).into_response()
                }
                SaveError::Invalid(_) => StatusCode::UNPROCESSABLE_ENTITY,
                SaveError::Damaged(_) => StatusCode::CONFLICT,
                SaveError::Unknown(_) => StatusCode::NOT_FOUND,
                SaveError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            (code, format!("{e:?}")).into_response()
        }
    }
}

fn may_edit(peer: SocketAddr, headers: &HeaderMap, what: &str) -> bool {
    let ok = headers.get(EDIT_HEADER).and_then(|v| v.to_str().ok()) == Some("1");
    if !ok {
        warn!(%peer, what, "preset change refused: no {EDIT_HEADER} header");
    }
    ok
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Cards {
    /// The displays in the order of their cards on the page: the first one shows 1.
    monitors: Vec<String>,
}

/// Each running output shows the number of its card, then its picture again by itself. 409 with
/// the reason when none of them runs.
async fn show_numbers(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Cards>,
) -> Response {
    if !may_edit(peer, &headers, "numbers") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let now_ms = s.asked.numbers.now_ms();
    let request = Request {
        cards: body.monitors,
        asked_ms: now_ms,
    };
    let shown: Vec<usize> = {
        let st = s.status.read().expect("status lock poisoned");
        st.outputs
            .iter()
            .filter(|o| o.display.target_acquired)
            .filter_map(|o| request.number_for(&o.monitor, now_ms))
            .collect()
    };
    info!(%peer, cards = ?request.cards, ?shown, "numbers on the outputs asked for");
    if shown.is_empty() {
        let why = "Žiadny z týchto výstupov teraz nie je zapnutý.";
        return (StatusCode::CONFLICT, why).into_response();
    }
    s.asked.numbers.ask(request);
    StatusCode::NO_CONTENT.into_response()
}

/// Every output that shows a frozen picture shows the live one at once, also a black one. An
/// output that is live does not change.
async fn show_live(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> StatusCode {
    if !may_edit(peer, &headers, "live") {
        return StatusCode::FORBIDDEN;
    }
    info!(%peer, "live picture on the outputs asked for");
    s.asked.freeze.show_live();
    StatusCode::NO_CONTENT
}

async fn status_ws(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    let Ok(permit) = s.sockets.clone().try_acquire_owned() else {
        warn!(%peer, max = MAX_SOCKETS, "dashboard socket refused: too many open");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.on_upgrade(move |socket| async move {
        push_status(socket, s, peer).await;
        drop(permit);
    })
}

/// Sends the status at once and then every [`WS_PUSH`] until the client goes away.
async fn push_status(mut socket: WebSocket, s: ApiState, peer: SocketAddr) {
    info!(%peer, "dashboard socket opened");
    let mut tick = tokio::time::interval(WS_PUSH);
    let mut sent: u64 = 0;
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            // Reading also answers the client's Close (tungstenite replies to it), so the
            // browser's onclose fires and it can reconnect.
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None => {
                    info!(%peer, sent, "dashboard socket closed by the client");
                    return;
                }
                Some(Err(e)) => {
                    info!(%peer, sent, err = ?e, "dashboard socket error");
                    return;
                }
                Some(Ok(_)) => continue,
            },
        }
        let msg = Message::Text(status_text(&s).as_ref().into());
        match tokio::time::timeout(WS_SEND_TIMEOUT, socket.send(msg)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                info!(%peer, sent, err = ?e, "dashboard socket closed");
                return;
            }
            Err(_) => {
                warn!(%peer, sent, "dashboard socket dropped: client stopped reading");
                return;
            }
        }
        sent += 1;
    }
}

/// The dashboard's files; `/` is `index.html`. Unknown paths are 404.
async fn ui_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match Ui::get(path) {
        Some(f) => {
            debug!(path, bytes = f.data.len(), "dashboard file");
            let mime = f.metadata.mimetype().to_string();
            // Only Trunk's hashed JS/WASM (a new name every build) may be cached for good;
            // the page, service worker, manifest and icon keep their names across upgrades.
            let hashed =
                path.starts_with("wb-ui-") && (path.ends_with(".js") || path.ends_with(".wasm"));
            let cache = if hashed {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, cache.into()),
                ],
                f.data.into_owned(),
            )
                .into_response()
        }
        None => {
            debug!(path, "no such dashboard file");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

/// Header the stop request must carry. A web page in a browser on this PC can POST to
/// 127.0.0.1 without a CORS preflight, but cannot add a custom header without one, and the
/// API grants no CORS.
pub const STOP_HEADER: &str = "X-WallBridge-Stop";

async fn stop_engine(
    State(s): State<ApiState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> StatusCode {
    if !peer.ip().is_loopback() {
        warn!(%peer, "stop request refused: not from this PC");
        return StatusCode::FORBIDDEN;
    }
    if headers.get(STOP_HEADER).and_then(|v| v.to_str().ok()) != Some("1") {
        warn!(%peer, "stop request refused: no {STOP_HEADER} header");
        return StatusCode::FORBIDDEN;
    }
    info!(%peer, "graceful stop requested");
    s.stop.store(true, Ordering::SeqCst);
    StatusCode::ACCEPTED
}
