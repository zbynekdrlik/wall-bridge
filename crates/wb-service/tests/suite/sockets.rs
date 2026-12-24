//! `/api/sockets` and the names it gives the preset page (#47), on what the driver answered on SNV.
use crate::api::{led, presets, status, windows};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use tower::ServiceExt;
use wb_core::config::Config;
use wb_core::edid::Edid;
use wb_core::preset_edit::Inventory;
use wb_core::sockets::{CardLine, Display, OutputId, Overview};
use wb_service::api::router;
use wb_service::card::follow;
use wb_service::inventory::InventorySource;

#[tokio::test]
async fn api_sockets_tells_what_hangs_on_the_card() {
    let ids = [(0x8006_1083, 0x61, 3), (0x8006_1086, 0x46, 0)].map(|(id, kind, at)| OutputId {
        id,
        connector: Some((kind, at)),
    });
    let source = Arc::new(InventorySource::new(
        Config::default(),
        |_| Some(vec![led("GSM7794575846_01_07EA_8A")]),
        Vec::new,
    ));
    let says = |line: CardLine| {
        let line = serde_json::to_string(&line).unwrap() + "\n";
        follow(&source, line.as_bytes())
    };
    assert_eq!(says(CardLine::Ids(ids.to_vec())), "sockets process ended");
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
        answered: true,
        edid: Some(Edid {
            key: "GSM7794575846_01_07EA_".into(),
            name: Some("LG ULTRAWIDE".into()),
            best: None,
        }),
        now: None,
    };
    says(CardLine::Read(Ok(vec![panel])));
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
        says(CardLine::Read(Err("GetEDID = -1".into())));
    }
    assert_eq!(get().await, Overview::default());
    // What nobody understands ends the process instead of being skipped.
    let why = follow(&source, "hello\n".as_bytes());
    assert!(why.starts_with("sockets process said \"hello\""), "{why}");
}
