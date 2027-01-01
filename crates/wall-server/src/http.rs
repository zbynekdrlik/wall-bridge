//! What can be asked over the network: the door of `wstack_state` with the state and the commands, and
//! the pictures.

use crate::draw::SIZE;
use crate::owner;
use crate::stills;
use crate::store::Store;
use aide::axum::ApiRouter;
use aide::axum::routing::{get_with, post_with};
use aide::openapi::Info;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State as Shared};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use gpu_card::Still;
use jpeg_encoder::{ColorType, Encoder};
use schemars::JsonSchema;
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tracing::info;
use wall_api::{Code, Command, Wall};
use wall_core::Day;
use wstack_state::{Body, Door, Failed, Link, Outcome, Place, Refused, Who};

/// A picture on the page is this large: half of the wall.
const SMALL: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const QUALITY: u8 = 85;
/// The picture of the wall is made so often at most, however many pages look at it.
const FRESH: Duration = Duration::from_millis(400);
/// A still waits for those before it, and for its films.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where pictures come from.
#[derive(Clone)]
pub struct Pictures {
    wall: mpsc::Sender<oneshot::Sender<Still>>,
    stills: mpsc::Sender<stills::Asked>,
    /// The last one of the wall.
    last: Arc<tokio::sync::Mutex<Option<(Instant, Bytes)>>>,
}

impl Pictures {
    pub fn new(
        wall: mpsc::Sender<oneshot::Sender<Still>>,
        stills: mpsc::Sender<stills::Asked>,
    ) -> Pictures {
        Pictures {
            wall,
            stills,
            last: Arc::default(),
        }
    }

    async fn of_the_wall(&self) -> Option<Bytes> {
        // One asks for all who came meanwhile.
        let mut last = self.last.lock().await;
        if let Some((when, picture)) = &*last
            && when.elapsed() < FRESH
        {
            return Some(picture.clone());
        }
        let (who, still) = oneshot::channel();
        self.wall.send(who).await.ok()?;
        let still = timeout(Duration::from_secs(1), still).await.ok()?.ok()?;
        let picture = jpeg(still).await?;
        *last = Some((Instant::now(), picture.clone()));
        Some(picture)
    }
}

/// Smaller and packed, beside everything else.
async fn jpeg(still: Still) -> Option<Bytes> {
    let pack = move || {
        let small = still.smaller(SMALL);
        let mut packed = Vec::new();
        let [width, height] = SMALL.map(|side| side as u16);
        let encoder = Encoder::new(&mut packed, QUALITY);
        let done = encoder.encode(&small.rgba, width, height, ColorType::Rgba);
        done.ok().map(|()| Bytes::from(packed))
    };
    tokio::task::spawn_blocking(pack).await.ok()?
}

fn picture(packed: Bytes, kept: &'static str) -> Response {
    let headers = [(CONTENT_TYPE, "image/jpeg"), (CACHE_CONTROL, kept)];
    (headers, packed).into_response()
}

#[derive(Clone)]
struct Own {
    door: Door<Wall>,
    store: Arc<Store>,
    pictures: Pictures,
    end: Arc<Mutex<Option<oneshot::Sender<()>>>>,
}

#[derive(Deserialize, JsonSchema)]
struct Which {
    day: Day,
    /// Its key.
    scene: String,
}

type Answer = Result<Response, Failed<Code>>;

fn unavailable(what: &str) -> Failed<Code> {
    Failed::new(Code::Unavailable, what)
}

async fn command(
    Shared(own): Shared<Own>,
    who: Who,
    Body(command): Body<Command>,
) -> Outcome<Code, wstack_state::Never> {
    own.door.run(&who, command).await
}

async fn wall(Shared(own): Shared<Own>) -> Answer {
    let packed = own.pictures.of_the_wall().await;
    let packed = packed.ok_or_else(|| unavailable("no picture came from the wall"))?;
    Ok(picture(packed, "no-store"))
}

async fn still(Shared(own): Shared<Own>, Place(which): Place<Which>) -> Answer {
    let started = owner::prepared(&own.store.now(), &which.scene, which.day);
    let started = started.ok_or_else(|| {
        let what = format!("there is no scene {:?}", which.scene);
        Failed::new(Code::NotFound, what)
    })?;
    let (who, still) = oneshot::channel();
    let asked = own.pictures.stills.send((started, who)).await;
    asked.map_err(|_| unavailable("nobody draws stills"))?;
    let still = timeout(PATIENCE, still).await.ok().and_then(Result::ok);
    let still = still.ok_or_else(|| unavailable("no still could be drawn"))?;
    let packed = jpeg(still).await;
    let packed = packed.ok_or_else(|| unavailable("the still could not be packed"))?;
    // The page puts a mark of what is in the scene into the address.
    Ok(picture(packed, "private, max-age=86400, immutable"))
}

/// Only for the installer, which runs on the same computer.
async fn stop(
    Shared(own): Shared<Own>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
) -> Result<(), Refused> {
    if !address.ip().is_loopback() {
        return Err(Refused::not_found("this is only for the same computer"));
    }
    info!("asked to end");
    let end = own
        .end
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    end.map(|end| end.send(()));
    Ok(())
}

pub fn router(
    link: Link<Wall>,
    store: Arc<Store>,
    pictures: Pictures,
    end: oneshot::Sender<()>,
) -> Router {
    let door = Door::new(link).domains(&["newlevel.media"]);
    let own = Own {
        door: door.clone(),
        store,
        pictures,
        end: Arc::new(Mutex::new(Some(end))),
    };
    let own = ApiRouter::new()
        .api_route(
            "/command",
            post_with(command, |op| op.summary("A command, as over the WebSocket")),
        )
        .api_route(
            "/wall.jpg",
            get_with(wall, |op| op.summary("What is on the wall now")),
        )
        .api_route(
            "/still/{day}/{scene}",
            get_with(still, |op| {
                op.summary("How a scene will be, as it is prepared for this day")
            }),
        )
        .route("/stop", axum::routing::post(stop))
        .with_state(own);
    let about = Info {
        title: "wall-bridge".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        description: Some("The scenes of the LED wall.".into()),
        ..Info::default()
    };
    door.router(about, own, Router::new())
}
