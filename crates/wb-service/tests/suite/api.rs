use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tower::ServiceExt;
use wb_core::config::Config;
use wb_core::health::State;
use wb_core::pacing::PacingWindow;
use wb_core::preset_edit::{Inventory, SeenDisplay, SenderInfo};
use wb_core::sender::SenderState;
use wb_core::status::{DisplayState, OutputStatus, Status, TopologyState};
use wb_core::window_log::{WindowLog, WindowRecord, WINDOW_LOG_LEN};
use wb_service::api::{router, Asked, SharedWindows};
use wb_service::freeze::Board;
use wb_service::inventory::InventorySource;
use wb_service::numbers::Numbers;
use wb_service::presets::PresetStore;

/// An empty window log, as at engine start.
fn windows() -> SharedWindows {
    Arc::new(RwLock::new(WindowLog::new(WINDOW_LOG_LEN)))
}

/// A preset store on a file of its own that does not exist yet.
fn presets() -> Arc<PresetStore> {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("wb-api-{}-{n}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    Arc::new(PresetStore::open(path, &Config::default()))
}

/// A log with four 10 s windows starting at 1000, 11000, 21000, 31000 ms; `new` = 300 + index.
fn windows_filled() -> SharedWindows {
    let w = windows();
    for i in 0..4u64 {
        w.write().unwrap().push(WindowRecord {
            start_ms: 1_000 + i * 10_000,
            end_ms: 11_000 + i * 10_000,
            pacing: PacingWindow {
                vblanks: 600,
                new: 300 + i,
                runs: [i, 298, i, 0, 0, 0, 0, 0, 0],
                ..PacingWindow::default()
            },
            lock_timeouts: 10 * i,
            show_us_max: 5_000,
        });
    }
    w
}

/// GET against a router with a filled window log.
async fn get_windows(path: &str) -> (StatusCode, String, String) {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows_filled(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let res = app
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let code = res.status();
    let cache = res
        .headers()
        .get("cache-control")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (code, cache, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn api_windows_returns_the_windows_since_a_time_oldest_first() {
    let (code, cache, body) = get_windows("/api/windows?since_ms=11000").await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(cache, "no-store");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let w = v["windows"].as_array().unwrap();
    let starts: Vec<u64> = w.iter().map(|x| x["start_ms"].as_u64().unwrap()).collect();
    assert_eq!(starts, vec![11_000, 21_000, 31_000]);
    assert_eq!(w[0]["end_ms"], 21_000);
    assert_eq!(w[0]["new"], 301);
    assert_eq!(
        w[0]["runs"],
        serde_json::json!([1, 298, 1, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!(w[2]["lock_timeouts"], 30);
}

#[tokio::test]
async fn api_windows_without_since_returns_every_kept_window() {
    let (code, _, body) = get_windows("/api/windows").await;
    assert_eq!(code, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["windows"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn api_windows_after_the_last_window_is_empty() {
    let (code, _, body) = get_windows("/api/windows?since_ms=31001").await;
    assert_eq!(code, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(v["windows"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn api_windows_rejects_a_since_that_is_not_a_number() {
    let (code, _, _) = get_windows("/api/windows?since_ms=yesterday").await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

fn status() -> Status {
    Status {
        version: env!("CARGO_PKG_VERSION").into(),
        state: State::Ok,
        uptime_s: 5,
        display: DisplayState {
            specialized: true,
            target_acquired: true,
            width: 7680,
            height: 1080,
            hz: 59.978,
        },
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
            last_picture_age_ms: Some(20),
        },
        pacing: PacingWindow::default(),
        warnings: vec![],
        slow_shows: vec![],
        slow_shows_total: 0,
        preset: Default::default(),
        outputs: vec![],
    }
}

async fn get(path: &str) -> (StatusCode, String) {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let res = app
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let code = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (code, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn api_status_returns_version() {
    let (code, body) = get("/api/status").await;
    assert_eq!(code, StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["state"], "ok");
    assert_eq!(v["sender"]["last_picture_age_ms"], 20);
}

/// GET returning (status, content-type, body).
async fn get_typed(path: &str) -> (StatusCode, String, Vec<u8>) {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let res = app
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let code = res.status();
    let ct = res
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string())
        .unwrap_or_default();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (code, ct, body.to_vec())
}

// The dashboard is the Leptos app built by Trunk (#31); the version is rendered by the WASM
// (Playwright reads it from the DOM), so the page itself carries the app's assets.
#[tokio::test]
async fn dashboard_serves_the_leptos_app() {
    let (code, ct, body) = get_typed("/").await;
    assert_eq!(code, StatusCode::OK);
    assert!(ct.starts_with("text/html"), "{ct}");
    let html = String::from_utf8(body).unwrap();
    assert!(html.contains("_bg.wasm"), "no wasm in the page");
    assert!(html.contains(r#"rel="manifest""#));
}

#[tokio::test]
async fn wasm_and_script_are_served_with_their_types() {
    let (_, _, body) = get_typed("/").await;
    let html = String::from_utf8(body).unwrap();
    let asset = |ext: &str| -> String {
        let end = html.find(ext).expect("asset in page") + ext.len();
        let start = html[..end].rfind('/').unwrap();
        html[start..end].to_string()
    };
    let (code, ct, wasm) = get_typed(&asset("_bg.wasm")).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(ct, "application/wasm");
    assert_eq!(&wasm[..4], b"\0asm");
    let (code, ct, _) = get_typed(&asset(".js")).await;
    assert_eq!(code, StatusCode::OK);
    assert!(ct.contains("javascript"), "{ct}");
}

#[tokio::test]
async fn pwa_files_are_served() {
    let (code, ct, _) = get_typed("/manifest.webmanifest").await;
    assert_eq!(code, StatusCode::OK);
    assert!(ct.contains("manifest") || ct.contains("json"), "{ct}");
    let (code, ct, _) = get_typed("/sw.js").await;
    assert_eq!(code, StatusCode::OK);
    assert!(ct.contains("javascript"), "{ct}");
    let (code, _, _) = get_typed("/icon.svg").await;
    assert_eq!(code, StatusCode::OK);
}

#[tokio::test]
async fn ws_pushes_the_status() {
    use futures_util::StreamExt;
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/api/ws"))
        .await
        .unwrap();
    for _ in 0..2 {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(3), ws.next())
            .await
            .expect("a status within 3 s")
            .unwrap()
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["state"], "ok");
    }
}

#[tokio::test]
async fn unknown_path_is_404() {
    let (code, _) = get("/nope").await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

/// POSTs /api/stop as if from `peer`; returns the status code and the stop flag after it.
async fn stop_from(peer: &str) -> (StatusCode, bool) {
    stop_with(peer, true).await
}

async fn stop_with(peer: &str, header: bool) -> (StatusCode, bool) {
    let stop = Arc::new(AtomicBool::new(false));
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        stop.clone(),
    );
    let mut b = Request::post("/api/stop");
    if header {
        b = b.header("X-WallBridge-Stop", "1");
    }
    let mut req = b.body(Body::empty()).unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    let res = app.oneshot(req).await.unwrap();
    (res.status(), stop.load(Ordering::SeqCst))
}

#[tokio::test]
async fn stop_from_loopback_asks_the_engine_to_stop() {
    // The installer asks for a graceful stop so the engine never dies holding Arena's
    // SpoutAccessMutex (13.11. 04:30Z: an abandoned mutex Arena kept, wall black, #20).
    assert_eq!(
        stop_from("127.0.0.1:50000").await,
        (StatusCode::ACCEPTED, true)
    );
    assert_eq!(stop_from("[::1]:50000").await, (StatusCode::ACCEPTED, true));
}

#[tokio::test]
async fn stop_from_the_lan_is_refused() {
    // The API listens on 0.0.0.0 for the dashboard; nobody on the LAN may stop the wall.
    assert_eq!(
        stop_from("10.77.9.195:50000").await,
        (StatusCode::FORBIDDEN, false)
    );
}

#[tokio::test]
async fn stop_needs_post() {
    let (code, _) = get("/api/stop").await;
    assert_eq!(code, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn stop_without_the_header_is_refused() {
    // A web page in a browser on the PC can POST to 127.0.0.1 without preflight; a custom
    // header cannot be sent cross-site without CORS, which the API does not grant.
    assert_eq!(
        stop_with("127.0.0.1:50000", false).await,
        (StatusCode::FORBIDDEN, false)
    );
}

#[tokio::test]
async fn only_hashed_assets_are_cached_forever() {
    let (_, _, body) = get_typed("/").await;
    let html = String::from_utf8(body).unwrap();
    let end = html.find("_bg.wasm").unwrap() + "_bg.wasm".len();
    let wasm = &html[html[..end].rfind('/').unwrap()..end];
    let cache = |path: String| async move {
        let app = router(
            Arc::new(RwLock::new(status())),
            windows(),
            Arc::default(),
            presets(),
            inventory(),
            Default::default(),
            Arc::new(AtomicBool::new(false)),
        );
        let res = app
            .oneshot(Request::get(path.as_str()).body(Body::empty()).unwrap())
            .await
            .unwrap();
        res.headers()["cache-control"].to_str().unwrap().to_string()
    };
    assert!(cache(wasm.to_string()).await.contains("immutable"));
    for p in ["/", "/sw.js", "/manifest.webmanifest", "/icon.svg"] {
        assert_eq!(cache(p.to_string()).await, "no-cache", "{p}");
    }
}

#[tokio::test]
async fn ws_connections_are_capped() {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let url = format!("ws://127.0.0.1:{port}/api/ws");
    let mut open = vec![];
    for _ in 0..wb_service::api::MAX_SOCKETS {
        open.push(tokio_tungstenite::connect_async(&url).await.unwrap());
    }
    assert!(tokio_tungstenite::connect_async(&url).await.is_err());
    drop(open.pop());
    // The freed slot is usable again once the server notices the close.
    let mut ok = false;
    for _ in 0..30 {
        if tokio_tungstenite::connect_async(&url).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(ok, "slot not freed");
}

#[tokio::test]
async fn ws_answers_a_client_close() {
    use futures_util::{SinkExt, StreamExt};
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/api/ws"))
        .await
        .unwrap();
    ws.next().await.unwrap().unwrap();
    // The browser closes a silent socket and waits for the server's Close before it fires
    // onclose (and reconnects); the server must answer it.
    ws.send(tokio_tungstenite::tungstenite::Message::Close(None))
        .await
        .unwrap();
    let answered = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while let Some(m) = ws.next().await {
            match m {
                Ok(tokio_tungstenite::tungstenite::Message::Close(_)) | Err(_) => return true,
                Ok(_) => continue,
            }
        }
        true
    })
    .await;
    assert_eq!(answered, Ok(true), "no Close from the server within 3 s");
}

fn led(monitor: &str) -> SeenDisplay {
    use wb_core::connector::{Connector, ConnectorKind};
    SeenDisplay {
        monitor: monitor.into(),
        name: "LED".into(),
        vendor: 0x10de,
        modes: vec![(1920, 1080, 60_000)],
        connector: Some(Connector {
            kind: ConnectorKind::Hdmi,
            number: Some(1),
        }),
        on_desktop: false,
    }
}

fn inventory() -> Arc<InventorySource> {
    Arc::new(InventorySource::new(
        Config::default(),
        |_| Some(vec![led("LED1")]),
        || {
            vec![SenderInfo {
                name: "Arena - 4K".into(),
                width: 3840,
                height: 2160,
            }]
        },
    ))
}

async fn put_presets(store: &Arc<PresetStore>, header: bool, body: String) -> (StatusCode, String) {
    send(store, Request::put("/api/presets"), header, body).await
}

/// A change of the presets from a LAN host, with or without the edit header.
async fn send(
    store: &Arc<PresetStore>,
    b: axum::http::request::Builder,
    header: bool,
    body: String,
) -> (StatusCode, String) {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        store.clone(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let mut b = b.header("content-type", "application/json");
    if header {
        b = b.header("X-WallBridge-Edit", "1");
    }
    let mut req = b.body(Body::from(body)).unwrap();
    req.extensions_mut().insert(ConnectInfo(
        "10.77.9.50:5000".parse::<SocketAddr>().unwrap(),
    ));
    let res = app.oneshot(req).await.unwrap();
    let code = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (code, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn presets_are_saved_over_the_api_and_read_back() {
    let dir = std::env::temp_dir().join(format!("wb-api-put-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(PresetStore::open(
        dir.join("presets.json"),
        &Config::default(),
    ));
    let mut list = store.get().presets;
    list.push(list[0].clone());
    list[1].name = "Akcia".into();
    let base = store.get().presets;
    let body = serde_json::json!({ "base": base, "presets": list }).to_string();

    let (code, _) = put_presets(&store, false, body.clone()).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert_eq!(store.get().presets.len(), 1);

    let (code, text) = put_presets(&store, true, body.clone()).await;
    assert_eq!(code, StatusCode::OK, "{text}");
    // The same again comes from a list that is no longer there.
    let (code, text) = put_presets(&store, true, body).await;
    assert_eq!(code, StatusCode::PRECONDITION_FAILED);
    assert!(text.contains("zmenil niekto iný"), "{text}");
    // An edit of the running preset is not saved, only tried.
    let mut edited = store.get().presets;
    edited[0].outputs[0].source = None;
    let body = serde_json::json!({ "base": store.get().presets, "presets": edited }).to_string();
    let (code, text) = put_presets(&store, true, body).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(text.contains("Uložiť a zapnúť"), "{text}");
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        store.clone(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let res = app
        .oneshot(Request::get("/api/presets").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.headers()["cache-control"], "no-store");
    let read = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&read).unwrap();
    assert_eq!(v["active"], "SNV");
    assert_eq!(v["presets"][1]["name"], "Akcia");
    assert_eq!(v["presets"][0]["outputs"][0]["mode"]["width"], 7680);

    // Activation: the header, a known name, then it is the active one.
    let act = |header, name: &str| {
        let body = serde_json::json!({ "name": name }).to_string();
        let store = store.clone();
        async move { send(&store, Request::post("/api/presets/activate"), header, body).await }
    };
    assert_eq!(act(false, "Akcia").await.0, StatusCode::FORBIDDEN);
    assert_eq!(act(true, "Nie").await.0, StatusCode::NOT_FOUND);
    assert_eq!(store.get().active, "SNV");
    assert_eq!(act(true, "Akcia").await.0, StatusCode::OK);
    assert_eq!(store.get().active, "Akcia");

    // An invalid list names its fault and changes nothing.
    let body = serde_json::json!({ "base": store.get().presets, "presets": [] }).to_string();
    let (code, text) = put_presets(&store, true, body).await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(text.contains("NoActive"), "{text}");
    assert_eq!(store.get().presets.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_damaged_presets_file_answers_409() {
    let path = std::env::temp_dir().join(format!("wb-api-damaged-{}.json", std::process::id()));
    std::fs::write(&path, "{").unwrap();
    let store = Arc::new(PresetStore::open(path.clone(), &Config::default()));
    let body = serde_json::json!({ "base": store.get().presets, "presets": store.get().presets })
        .to_string();
    let (code, _) = put_presets(&store, true, body).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{");
    let _ = std::fs::remove_file(&path);
}

/// A read of the card costs the running wall 1-2 refreshes (measured on SNV, #40), so an open
/// page never causes one; a new display and the button cause one each.
#[tokio::test]
async fn an_open_page_never_reads_the_card_and_a_new_display_reads_it_once() {
    use std::sync::atomic::AtomicUsize;
    let (reads, looks) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (r, l) = (reads.clone(), looks.clone());
    let known = Arc::new(Mutex::new(vec![]));
    let k = known.clone();
    let src = Arc::new(InventorySource::new(
        Config::default(),
        move |keep| {
            *k.lock().unwrap() = keep.iter().map(|d| d.monitor.clone()).collect::<Vec<_>>();
            match r.fetch_add(1, Ordering::SeqCst) {
                0 => Some(vec![led("LED1")]),
                _ => Some(vec![led("LED1"), led("LED2")]),
            }
        },
        move || {
            l.fetch_add(1, Ordering::SeqCst);
            vec![]
        },
    ));
    let count = || reads.load(Ordering::SeqCst);
    // At the engine's start, before anyone asks.
    assert_eq!(count(), 1);
    let mut st = status();
    st.outputs = vec![OutputStatus {
        hopeless: false,
        frozen_since_ms: None,
        monitor: "LED1".into(),
        lead: true,
        state: State::Ok,
        error: None,
        display: status().display,
        sender: None,
        pacing: PacingWindow::default(),
    }];
    let app = router(
        Arc::new(RwLock::new(st)),
        windows(),
        Arc::default(),
        presets(),
        src.clone(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let ask = |b: axum::http::request::Builder, header: bool| {
        let app = app.clone();
        let b = if header {
            b.header("X-WallBridge-Edit", "1")
        } else {
            b
        };
        let mut req = b.body(Body::empty()).unwrap();
        let peer: SocketAddr = "10.77.9.5:50000".parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));
        async move {
            let res = app.oneshot(req).await.unwrap();
            let code = res.status();
            let read = res.into_body().collect().await.unwrap().to_bytes();
            let displays = serde_json::from_slice::<Inventory>(&read).map(|i| i.displays);
            (code, displays.unwrap_or_default())
        }
    };
    let get = || ask(Request::get("/api/inventory"), false);
    for _ in 0..50 {
        assert_eq!(get().await.1.len(), 1);
    }
    assert_eq!(count(), 1);
    // Requests close together share the look at the senders.
    assert_eq!(looks.load(Ordering::SeqCst), 1);
    std::thread::sleep(wb_service::inventory::KEEP + Duration::from_millis(50));
    get().await;
    assert_eq!(looks.load(Ordering::SeqCst), 2);
    assert_eq!(count(), 1);

    // Windows sees a second display.
    let line = |id: &str, usage| format!("{id} usage={usage} connected=true");
    let two = [line("LED1", 2), line("LED2", 2)];
    for _ in 0..5 {
        src.look(&two);
    }
    assert_eq!(count(), 2);
    // What is known is not asked for again.
    assert_eq!(*known.lock().unwrap(), ["LED1"]);
    assert_eq!(get().await.1.len(), 2);
    // One goes to the desktop, then away: the list follows without a read.
    for _ in 0..2 {
        src.look(&[line("LED1", 1), line("LED2", 2)]);
    }
    assert!(get().await.1[0].on_desktop);
    for _ in 0..2 {
        src.look(&two[1..]);
    }
    assert_eq!(get().await.1.len(), 1);
    assert_eq!(count(), 2);

    // The button: a wish of the user, so with the header; two at once are one read, which
    // leaves out what runs.
    for _ in 0..2 {
        src.look(&two);
    }
    assert_eq!(count(), 3);
    std::thread::sleep(wb_service::inventory::KEEP + Duration::from_millis(50));
    let again = |header| ask(Request::post("/api/inventory/displays"), header);
    assert_eq!(again(false).await.0, StatusCode::FORBIDDEN);
    assert_eq!(count(), 3);
    let (a, b) = tokio::join!(again(true), again(true));
    assert_eq!((a.0, a.1.len()), (StatusCode::OK, 2));
    assert_eq!(b.1.len(), 2);
    assert_eq!(count(), 4);
    assert_eq!(*known.lock().unwrap(), ["LED1"]);
}

/// A failed read keeps what is known and is not tried again and again.
#[test]
fn a_failed_read_of_the_displays_keeps_the_last_ones() {
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let r = reads.clone();
    let src = InventorySource::new(
        Config::default(),
        move |_| (r.fetch_add(1, Ordering::SeqCst) == 0).then(|| vec![led("LED1")]),
        Vec::new,
    );
    let two = ["LED1", "LED2"].map(|i| format!("{i} usage=2 connected=true"));
    for _ in 0..5 {
        src.look(&two);
    }
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(src.get().displays.len(), 1);
}

#[tokio::test]
async fn the_inventory_lists_what_is_there() {
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::default(),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let res = app
        .oneshot(Request::get("/api/inventory").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let read = res.into_body().collect().await.unwrap().to_bytes();
    let v: Inventory = serde_json::from_slice(&read).unwrap();
    assert_eq!(v.senders[0].name, "Arena - 4K");
    // The page's names for the sockets, beside the fields that were there before.
    let v: serde_json::Value = serde_json::from_slice(&read).unwrap();
    let hdmi = serde_json::json!({ "kind": "hdmi", "number": 1 });
    assert_eq!(v["displays"][0]["connector"], hdmi);
    assert_eq!(v["displays"][0]["monitor"], "LED1");
}

/// With an engine an activation is answered when the engine has decided, and only the engine
/// makes the preset the active one on disk (#40).
#[tokio::test]
async fn an_activation_waits_for_the_engine_and_tells_why_it_was_refused() {
    let dir = std::env::temp_dir().join(format!("wb-api-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Arc::new(PresetStore::open(
        dir.join("presets.json"),
        &Config::default(),
    ));
    let mut list = store.get().presets;
    list.push(list[0].clone());
    list[1].name = "Akcia".into();
    store.save(&store.get().presets, list).unwrap();
    let requests = store.connect_engine();
    let post = |name: &str| {
        let store = store.clone();
        let body = serde_json::json!({ "name": name }).to_string();
        tokio::spawn(async move {
            send(&store, Request::post("/api/presets/activate"), true, body).await
        })
    };
    let next = || async {
        loop {
            match requests.try_recv() {
                Ok(r) => return r,
                Err(_) => tokio::task::yield_now().await,
            }
        }
    };

    let answer = post("Akcia");
    let r = next().await;
    assert_eq!(r.preset.name, "Akcia");
    assert!(!answer.is_finished());
    r.reply
        .send(Err("Displej LED1 nie je pripojený.".into()))
        .unwrap();
    let (code, text) = answer.await.unwrap();
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(text, "Displej LED1 nie je pripojený.");
    assert_eq!(store.get().active, "SNV");

    let answer = post("Akcia");
    let r = next().await;
    store.confirm(&r.preset).unwrap();
    r.reply.send(Ok(())).unwrap();
    let (code, text) = answer.await.unwrap();
    assert_eq!(code, StatusCode::OK);
    assert!(text.contains(r#""active":"Akcia""#), "{text}");

    // An unknown name never reaches the engine; one that stops answers too.
    assert_eq!(post("Nie").await.unwrap().0, StatusCode::NOT_FOUND);
    let answer = post("SNV");
    drop(next().await);
    assert_eq!(answer.await.unwrap().0, StatusCode::CONFLICT);
    assert!(requests.try_recv().is_err());
    drop(requests);
    assert_eq!(post("SNV").await.unwrap().0, StatusCode::CONFLICT);
    assert_eq!(store.get().active, "Akcia");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The page sends the displays in the order of its cards; a worker finds its number once for
/// each request (#40).
#[tokio::test]
async fn the_running_outputs_are_asked_to_show_the_numbers_of_their_cards() {
    let numbers = Arc::new(Numbers::default());
    let output = |monitor: &str, target_acquired| OutputStatus {
        hopeless: false,
        frozen_since_ms: None,
        monitor: monitor.into(),
        lead: false,
        state: State::Ok,
        error: None,
        display: DisplayState {
            target_acquired,
            ..status().display
        },
        sender: None,
        pacing: PacingWindow::default(),
    };
    let mut st = status();
    st.outputs = vec![output("LED1", true), output("LED2", false)];
    let st = Arc::new(RwLock::new(st));
    let post = |header: bool, body: &str| {
        let app = router(
            st.clone(),
            windows(),
            Arc::default(),
            presets(),
            inventory(),
            Asked {
                numbers: numbers.clone(),
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false)),
        );
        let mut req =
            Request::post("/api/outputs/numbers").header("content-type", "application/json");
        if header {
            req = req.header("X-WallBridge-Edit", "1");
        }
        let mut req = req.body(Body::from(body.to_string())).unwrap();
        let peer: SocketAddr = "10.77.9.5:50000".parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));
        async move {
            let res = app.oneshot(req).await.unwrap();
            let code = res.status();
            let text = res.into_body().collect().await.unwrap().to_bytes();
            (code, String::from_utf8(text.to_vec()).unwrap())
        }
    };
    let cards = r#"{"monitors":["LED2","LED1"]}"#;
    let mut seen = 0;

    // Without the header, and for displays that do not run, nothing reaches the outputs.
    assert_eq!(post(false, cards).await.0, StatusCode::FORBIDDEN);
    let (code, why) = post(true, r#"{"monitors":["LED2"]}"#).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(why, "Žiadny z týchto výstupov teraz nie je zapnutý.");
    assert_eq!(numbers.newer(&mut seen, "LED2"), None);
    assert_eq!(seen, 0);

    assert_eq!(post(true, cards).await.0, StatusCode::NO_CONTENT);
    assert_eq!(numbers.newer(&mut seen, "LED1").map(|n| n.0), Some(2));
    assert_eq!(numbers.newer(&mut seen, "LED1"), None);
    // A second press counts again; another worker has its own `seen`.
    assert_eq!(post(true, cards).await.0, StatusCode::NO_CONTENT);
    assert_eq!(numbers.newer(&mut seen, "LED1").map(|n| n.0), Some(2));
    assert_eq!(numbers.newer(&mut 0, "LED2").map(|n| n.0), Some(1));
    assert_eq!(numbers.newer(&mut 0, "LED3"), None);
}

#[tokio::test]
async fn api_arrivals_gives_the_pictures_in_the_pcs_counter() {
    let mut log = wb_core::arrivals::ArrivalLog::default();
    let now = wb_service::qpc::now();
    for (qpc, late_max_us, exact) in [(now - 2, 900, true), (now - 1, 4_000, false)] {
        let a = wb_core::arrivals::Arrival {
            qpc,
            late_max_us,
            read_us: 300,
            exact,
        };
        log.push("Arena", a);
    }
    let app = router(
        Arc::new(RwLock::new(status())),
        windows(),
        Arc::new(std::sync::Mutex::new(log)),
        presets(),
        inventory(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let req = Request::get("/api/arrivals").body(Body::empty()).unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["sender"], "Arena");
    assert_eq!(v["qpc_hz"], wb_service::qpc::hz());
    assert!(v["qpc_now"].as_i64().unwrap() >= now);
    assert_eq!(
        v["arrivals"],
        serde_json::json!([
            {"qpc": now - 2, "late_max_us": 900, "read_us": 300, "exact": true},
            {"qpc": now - 1, "late_max_us": 4_000, "read_us": 300, "exact": false}
        ])
    );
}

/// A display that restarts just while the user has the displays read is found afterwards.
#[test]
fn a_display_missed_by_the_button_is_read_when_it_is_back() {
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let r = reads.clone();
    let src = InventorySource::new(
        Config::default(),
        move |_| match r.fetch_add(1, Ordering::SeqCst) {
            1 => Some(vec![led("LED1")]),
            _ => Some(vec![led("LED1"), led("LED2")]),
        },
        Vec::new,
    );
    let two = ["LED1", "LED2"].map(|i| format!("{i} usage=2 connected=true"));
    for _ in 0..3 {
        src.look(&two);
    }
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    std::thread::sleep(wb_service::inventory::KEEP + Duration::from_millis(50));
    assert_eq!(src.read_again(&[]).displays.len(), 1);
    for _ in 0..3 {
        src.look(&two);
    }
    assert_eq!(src.get().displays.len(), 2);
    assert_eq!(reads.load(Ordering::SeqCst), 3);
}

/// The button that ends a frozen picture (#48).
#[tokio::test]
async fn the_live_picture_is_asked_for_only_with_the_edit_header() {
    let board = Arc::new(Board::default());
    for (header, code, asked) in [
        (false, StatusCode::FORBIDDEN, 0),
        (true, StatusCode::NO_CONTENT, 1),
        (true, StatusCode::NO_CONTENT, 2),
    ] {
        let app = router(
            Arc::new(RwLock::new(status())),
            windows(),
            Arc::default(),
            presets(),
            inventory(),
            Asked {
                freeze: board.clone(),
                ..Default::default()
            },
            Arc::new(AtomicBool::new(false)),
        );
        let mut req = Request::post("/api/outputs/live");
        if header {
            req = req.header("X-WallBridge-Edit", "1");
        }
        let mut req = req.body(Body::empty()).unwrap();
        let peer: SocketAddr = "10.77.9.5:50000".parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));
        assert_eq!(app.oneshot(req).await.unwrap().status(), code);
        assert_eq!(board.live_asked(), asked);
    }
}

/// The overview of the card's sockets (#47), on what the driver answered on SNV.
#[tokio::test]
async fn api_sockets_tells_what_hangs_on_the_card() {
    use wb_core::edid::Edid;
    use wb_core::sockets::{Display, OutputId, Overview};
    let ids = [(0x8006_1083, 0x61, 3), (0x8006_1086, 0x46, 0)].map(|(id, kind, at)| OutputId {
        id,
        connector: Some((kind, at)),
    });
    let source = Arc::new(
        InventorySource::new(
            Config::default(),
            |_| Some(vec![led("GSM7794575846_01_07EA_8A")]),
            Vec::new,
        )
        .with_sockets(&ids),
    );
    let mut st = status();
    st.begin(&wb_core::plan::config_wall(&Config::default()), false);
    let app = router(
        Arc::new(RwLock::new(st)),
        windows(),
        Arc::default(),
        presets(),
        source.clone(),
        Default::default(),
        Arc::new(AtomicBool::new(false)),
    );
    let ask = |path: &'static str| {
        let app = app.clone();
        async move {
            let req = Request::get(path).body(Body::empty()).unwrap();
            let res = app.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(res.headers()["cache-control"], "no-store");
            res.into_body().collect().await.unwrap().to_bytes()
        }
    };
    let get = || async { serde_json::from_slice::<Overview>(&ask("/api/sockets").await).unwrap() };
    let socket = || async {
        let inv: Inventory = serde_json::from_slice(&ask("/api/inventory").await).unwrap();
        inv.displays[0].connector.unwrap().label()
    };
    // Nothing read yet.
    assert_eq!(get().await, Overview::default());
    assert_eq!(socket().await, "HDMI 1");

    let panel = Display {
        id: 0x8006_1086,
        edid: Some(Edid {
            key: "GSM7794575846_01_07EA_".into(),
            name: Some("LG ULTRAWIDE".into()),
            best: None,
        }),
        now: None,
    };
    source.look_at_sockets(Ok(vec![panel]));
    let o = get().await;
    assert_eq!(o.cards.len(), 3);
    let line = |i: usize| (o.cards[i].title(), o.cards[i].state().1);
    assert_eq!(line(0), ("HDMI 1".into(), "chýba displej"));
    assert_eq!(line(1), ("DisplayPort 1".into(), "pripojený"));
    assert_eq!(line(2), ("Neznáma zásuvka".into(), "chýba displej"));
    let rows = o.cards[1].display.as_ref().unwrap().rows().map(|r| r.1);
    assert_eq!(
        rows,
        [
            "neznáme",
            "neznáme",
            "spojená stena, 1. zľava",
            "žiadny, výstup nebeží"
        ]
    );
    // The preset page calls its socket the same.
    assert_eq!(socket().await, "DisplayPort 1");

    for _ in 0..2 {
        source.look_at_sockets(Err("GetEDID = -1".into()));
    }
    assert_eq!(get().await, Overview::default());
}
