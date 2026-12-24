//! wall-bridge dashboard (#31): Leptos CSR, built to WASM by Trunk and embedded in
//! `wall-bridge.exe`. Live state comes over the `/api/ws` WebSocket; what is shown comes from
//! `wb_core::dashboard`, so the text is tested on Linux.

pub mod presets;
pub mod sockets;

use crate::presets::{send, EDIT_HEADER};
use gloo_net::http::Request;
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::prelude::*;
use wb_core::dashboard::{frozen_line, headline, preset_line, rows, StatusView};

/// The version the page was built with (the same workspace version as the engine).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Delay before reconnecting after the socket closed, doubling up to the last value.
pub const RECONNECT_MS: [u64; 4] = [500, 1000, 2000, 5000];

/// Shown while no status arrives.
pub const DOWN_TEXT: &str = "Služba neodpovedá";

/// The reconnect attempt after a close: back to the first delay when the socket had opened,
/// else one step further.
pub fn next_attempt(opened: bool, attempt: usize) -> usize {
    if opened {
        0
    } else {
        attempt + 1
    }
}

/// Delay before reconnect attempt `attempt`.
pub fn reconnect_delay(attempt: usize) -> Duration {
    Duration::from_millis(RECONNECT_MS[attempt.min(RECONNECT_MS.len() - 1)])
}

/// Parses one WebSocket message (the `/api/status` JSON).
pub fn parse(msg: &str) -> Option<StatusView> {
    serde_json::from_str(msg).ok()
}

/// "14:03:22" in the reader's time zone.
fn local_time(unix_ms: u64) -> String {
    let d = js_sys::Date::new(&JsValue::from_f64(unix_ms as f64));
    let (h, m, s) = (d.get_hours(), d.get_minutes(), d.get_seconds());
    format!("{h:02}:{m:02}:{s:02}")
}

/// Shown while an output holds the last picture after an Arena crash (#48), with the button that
/// ends it.
#[component]
fn Frozen(status: ReadSignal<Option<StatusView>>) -> impl IntoView {
    let failed = RwSignal::new(None::<String>);
    let line = Memo::new(move |_| status.with(|s| frozen_line(s.as_ref()?, local_time)));
    let show_live = move |_| {
        failed.set(None);
        leptos::task::spawn_local(async move {
            let asked = Request::post("/api/outputs/live")
                .header(EDIT_HEADER, "1")
                .build();
            if let Err(e) = send(asked).await {
                failed.set(Some(format!("Živý obraz sa nezapol: {}", e.text)));
            }
        });
    };
    move || {
        line.get().map(|text| {
            view! {
                <div id="frozen" class="row">
                    <strong class="degraded">{text}</strong>
                    <button id="show-live" on:click=show_live>"Ukázať živý obraz hneď"</button>
                    {move || failed.get().map(|t| view! { <span role="status" class="warn">{t}</span> })}
                </div>
            }
        })
    }
}

/// The page for a given status (`None` = the service does not answer).
#[component]
pub fn Dashboard(status: ReadSignal<Option<StatusView>>) -> impl IntoView {
    let line = move || match status.get() {
        Some(s) => headline(&s),
        None => ("down".to_string(), DOWN_TEXT.to_string()),
    };
    let table = move || {
        status
            .get()
            .map(|s| rows(&s))
            .unwrap_or_default()
            .into_iter()
            .map(|(label, value)| view! { <tr><td>{label}</td><td>{value}</td></tr> })
            .collect_view()
    };
    view! {
        <h1>"wall-bridge " <span id="version">{format!("v{VERSION}")}</span></h1>
        {move || status.get().and_then(|s| preset_line(&s)).map(|(class, text, why)| view! {
            <div id="running" class=class>{text}</div>
            {why.map(|w| view! { <div id="not-running" class="warn">{w}</div> })}
        })}
        <div id="state" class=move || line().0>{move || line().1}</div>
        <Frozen status=status/>
        <table id="rows">{table}</table>
    }
}

fn ws_url() -> Option<String> {
    let loc = web_sys::window()?.location();
    let scheme = if loc.protocol().ok()? == "https:" {
        "wss"
    } else {
        "ws"
    };
    Some(format!("{scheme}://{}/api/ws", loc.host().ok()?))
}

/// A socket that sent nothing for this long is closed and reconnected (the server pushes every
/// second; a dead network fires no close for minutes, and the page must not keep showing a
/// stale "Stena OK").
pub const STALE_MS: f64 = 3500.0;

/// No message for [`STALE_MS`] or longer.
pub fn is_stale(now_ms: f64, last_ms: f64) -> bool {
    now_ms - last_ms >= STALE_MS
}

fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or(0.0)
}

/// The callbacks and watchdog of one socket, dropped when it closes (no leak per reconnect).
struct Conn {
    _on_msg: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_open: Closure<dyn FnMut()>,
    watchdog: Option<IntervalHandle>,
}

/// Opens the status socket; on close, clears the status and reconnects with back-off.
fn connect(set: WriteSignal<Option<StatusView>>, attempt: usize) {
    let Some(url) = ws_url() else { return };
    let ws = match web_sys::WebSocket::new(&url) {
        Ok(ws) => ws,
        Err(_) => {
            retry(set, attempt);
            return;
        }
    };
    let last = Rc::new(Cell::new(now_ms()));
    let opened = Rc::new(Cell::new(false));
    let on_msg = {
        let last = last.clone();
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            last.set(now_ms());
            if let Some(text) = e.data().as_string() {
                if let Some(s) = parse(&text) {
                    set.set(Some(s));
                }
            }
        })
    };
    ws.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));
    let on_open = {
        let (last, opened) = (last.clone(), opened.clone());
        Closure::<dyn FnMut()>::new(move || {
            opened.set(true);
            last.set(now_ms());
        })
    };
    ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    let conn: Rc<RefCell<Option<Conn>>> = Rc::new(RefCell::new(None));
    let drop_conn = |conn: &Rc<RefCell<Option<Conn>>>| {
        if let Some(c) = conn.borrow_mut().take() {
            if let Some(h) = c.watchdog {
                h.clear();
            }
        }
    };
    let watchdog = {
        let (ws, conn, opened) = (ws.clone(), conn.clone(), opened.clone());
        set_interval_with_handle(
            move || {
                if is_stale(now_ms(), last.get()) {
                    // A dead link may never fire onclose: show it, drop this socket and
                    // reconnect now.
                    set.set(None);
                    ws.set_onclose(None);
                    let _ = ws.close();
                    drop_conn(&conn);
                    retry(set, next_attempt(opened.get(), attempt));
                }
            },
            Duration::from_millis(1000),
        )
        .ok()
    };
    *conn.borrow_mut() = Some(Conn {
        _on_msg: on_msg,
        _on_open: on_open,
        watchdog,
    });
    let on_close = Closure::once_into_js(move |_e: web_sys::CloseEvent| {
        drop_conn(&conn);
        set.set(None);
        retry(set, next_attempt(opened.get(), attempt));
    });
    ws.set_onclose(Some(on_close.unchecked_ref()));
}

fn retry(set: WriteSignal<Option<StatusView>>, attempt: usize) {
    set_timeout(move || connect(set, attempt), reconnect_delay(attempt));
}

/// Registers the PWA service worker. Browsers expose `navigator.serviceWorker` only in a secure
/// context (https or localhost); SNV serves the page over plain http by IP, so there it is
/// skipped (calling it threw "Cannot read properties of undefined", #31).
fn register_service_worker() {
    let Some(w) = web_sys::window() else { return };
    if !w.is_secure_context() {
        return;
    }
    // The promise is not awaited: without a service worker the page still works.
    let _ = w.navigator().service_worker().register("/sw.js");
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    let (status, set_status) = signal(None::<StatusView>);
    mount_to_body(
        move || view! { <Dashboard status=status/> <sockets::Sockets/> <presets::Presets status=status/> },
    );
    connect(set_status, 0);
    register_service_worker();
}
