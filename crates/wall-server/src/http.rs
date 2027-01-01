//! What can be asked over the network: the door of `wstack_state` with the state and the commands, and
//! the pictures.

use crate::draw::SIZE;
use crate::films::{Films, NoPart};
use crate::owner;
use crate::rig::{Rig, Status};
use crate::stills::Asked;
use crate::store::Store;
use aide::axum::ApiRouter;
use aide::axum::routing::{get_with, post_with, put_with};
use aide::openapi::Info;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State as Shared};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use gpu_card::Still;
use jpeg_encoder::{ColorType, Encoder};
use rig_service::{PowerState, state_from_json};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout};
use tracing::info;
use wall_api::{Code, Command, Wall};
use wall_core::{CANVAS, Day, Element, Fit, Look, Paint, Scene, Source};
use wstack_state::{Body, Door, Failed, Link, Outcome, Place, Refused, Who};

/// A picture on the page is this large: half of the wall.
const SMALL: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const QUALITY: u8 = 85;
/// The picture of the wall is made so often at most, however many pages look at it.
const FRESH: Duration = Duration::from_millis(400);
/// A still waits for those before it, and for its films.
const PATIENCE: Duration = Duration::from_secs(60);
/// The card and the sender are open or closed in this time.
const TURNING: Duration = Duration::from_secs(20);
/// A part of a film that the page sends may have so many bytes.
const PART: usize = 16 << 20;

/// Where pictures come from.
#[derive(Clone)]
pub struct Pictures {
    wall: mpsc::Sender<oneshot::Sender<Still>>,
    stills: mpsc::Sender<Asked>,
    /// The last one of the wall.
    last: Arc<tokio::sync::Mutex<Option<(Instant, Bytes)>>>,
}

impl Pictures {
    pub fn new(
        wall: mpsc::Sender<oneshot::Sender<Still>>,
        stills: mpsc::Sender<Asked>,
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
        last.take_if(|(when, _)| when.elapsed() >= FRESH);
        if let Some((_, picture)) = &*last {
            return Some(picture.clone());
        }
        let asked = async {
            let (who, still) = oneshot::channel();
            self.wall.send(who).await.ok()?;
            still.await.ok()
        };
        // Nobody answers while the wall is off.
        let still = timeout(Duration::from_secs(1), asked).await.ok()??;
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
    films: Arc<Films>,
    pictures: Pictures,
    end: Arc<Mutex<Option<oneshot::Sender<()>>>>,
}

#[derive(Deserialize, JsonSchema)]
struct Which {
    day: Day,
    /// Its key.
    scene: String,
}

#[derive(Deserialize, JsonSchema)]
struct Name {
    file: String,
}

#[derive(Deserialize, JsonSchema)]
struct Part {
    file: String,
    /// It begins at this byte of the film.
    from: u64,
    /// So many the whole film has.
    of: u64,
}

/// What turns the wall on and off. One at a time.
#[derive(Clone)]
struct Turning {
    door: Door<Wall>,
    link: Link<Wall>,
    rig: Rig,
    one: Arc<tokio::sync::Mutex<()>>,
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

/// How a scene will be.
async fn scene(Shared(own): Shared<Own>, Place(which): Place<Which>) -> Answer {
    let started = owner::prepared(&own.store.now(), &which.scene, which.day);
    let started = started.ok_or_else(|| {
        let what = format!("there is no scene {:?}", which.scene);
        Failed::new(Code::NotFound, what)
    })?;
    let what = format!("{} {}", which.day, which.scene);
    still(&own, what, started.scene, started.look).await
}

/// A film or a still alone on the wall, for who chooses one.
async fn medium(Shared(own): Shared<Own>, Place(Name { file }): Place<Name>) -> Answer {
    if !own.store.now().media.contains(&file) {
        let what = format!("there is no film {file:?}");
        return Err(Failed::new(Code::NotFound, what));
    }
    let alone = Element {
        name: file.clone(),
        source: Source::File(file.clone()),
        place: wall_core::Place {
            left: 0.0,
            top: 0.0,
            width: CANVAS[0],
            height: CANVAS[1],
            turn: 0.0,
        },
        fit: Fit::Cover,
        style: None,
        paint: Paint::default(),
        prepared: false,
        gives_way: false,
        fade: None,
    };
    let alone = Scene {
        name: String::new(),
        fade: 0.0,
        order: 0,
        elements: vec![alone],
    };
    still(&own, file, alone, Arc::default()).await
}

/// A film comes, one part after the other. How it goes on is in the state.
async fn bring(
    Shared(own): Shared<Own>,
    Place(Part { file, from, of }): Place<Part>,
    part: Bytes,
) -> Result<(), Failed<Code>> {
    let (films, name) = (own.films.clone(), file.clone());
    let taken = tokio::task::spawn_blocking(move || films.take(&name, from, of, &part)).await;
    let taken = taken.map_err(|_| unavailable("the part was not written"))?;
    let is_all = taken.map_err(|why| {
        let code = match why {
            NoPart::Name(_) => Code::BadRequest,
            NoPart::Order => Code::Changed,
            NoPart::File(_) | NoPart::Full => Code::NotSaved,
        };
        Failed::new(code, why.to_string())
    })?;
    if is_all {
        tokio::task::spawn_blocking(move || own.films.convert(&file));
    }
    Ok(())
}

async fn still(own: &Own, what: String, scene: Scene, look: Arc<Look>) -> Answer {
    let (who, still) = oneshot::channel();
    let asked = Asked {
        what,
        scene,
        look,
        who,
    };
    let asked = own.pictures.stills.send(asked).await;
    asked.map_err(|_| unavailable("nobody draws stills"))?;
    let still = timeout(PATIENCE, still).await.ok().and_then(Result::ok);
    let (still, is_whole) = still.ok_or_else(|| unavailable("no still could be drawn"))?;
    let packed = jpeg(still).await;
    let packed = packed.ok_or_else(|| unavailable("the still could not be packed"))?;
    // The page puts a mark of what is in the scene into the address. What was missing can come later.
    let keep = "private, max-age=86400, immutable";
    Ok(picture(packed, if is_whole { keep } else { "no-store" }))
}

/// How the program is, for the icon beside the clock and for who watches over the rig.
async fn status(Shared((rig, link)): Shared<(Rig, Link<Wall>)>) -> Json<Status> {
    let watch = link.watch().await;
    Json(rig.status(watch.ok().map(|watch| watch.state)))
}

/// Turns the wall on or off, and answers when it is so.
async fn turn(
    Shared(own): Shared<Turning>,
    who: Who,
    text: String,
) -> Result<(StatusCode, Json<Status>), (StatusCode, Json<Value>)> {
    let no = |status, why: &str| (status, Json(json!({ "error": why })));
    let to = state_from_json(&text);
    let to = to.map_err(|why| no(StatusCode::BAD_REQUEST, &why))?;
    let one = own.one.try_lock();
    let _one = one.map_err(|_| no(StatusCode::CONFLICT, "it is being turned already"))?;
    let on = to == PowerState::On;
    match own.door.run(&who, Command::Turn { on }).await {
        Outcome::Done(_) => {}
        failed => {
            let why = serde_json::to_string(&failed).unwrap_or_default();
            return Err(no(StatusCode::INTERNAL_SERVER_ERROR, &why));
        }
    }
    let mut is_on = own.rig.is_on.clone();
    let turned = timeout(TURNING, is_on.wait_for(|is_on| *is_on == on)).await;
    if !turned.is_ok_and(|turned| turned.is_ok()) {
        let why = "the wall did not follow in time, its log says why";
        return Err(no(StatusCode::INTERNAL_SERVER_ERROR, why));
    }
    let told = status(Shared((own.rig, own.link))).await;
    Ok((StatusCode::ACCEPTED, told))
}

/// The page, which Trunk built and the program carries.
#[derive(rust_embed::Embed)]
#[folder = "../wall-ui/dist"]
#[exclude = ".*"]
struct Page;

async fn page(request: Request) -> Response {
    let file = |name: &str| Page::get(name).map(|file| file.data);
    let answer = wstack_page::answer(file, &request);
    answer.unwrap_or_else(|| StatusCode::NOT_FOUND.into_response())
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
    films: Arc<Films>,
    pictures: Pictures,
    rig: Rig,
    end: oneshot::Sender<()>,
) -> Router {
    let door = Door::new(link.clone()).domains(&["newlevel.media"]);
    let own = Own {
        door: door.clone(),
        store,
        films,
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
            get_with(scene, |op| {
                op.summary("How a scene will be, as it is prepared for this day")
            }),
        )
        .api_route(
            "/media/{file}",
            get_with(medium, |op| {
                op.summary("A film alone, as the wall shows it")
            }),
        )
        .api_route(
            "/media/{file}/{from}/{of}",
            put_with(bring, |op| op.summary("A part of a new film"))
                .layer(DefaultBodyLimit::max(PART)),
        )
        .route("/stop", axum::routing::post(stop))
        .with_state(own);
    let about = Info {
        title: "wall-bridge".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        description: Some("The scenes of the LED wall.".into()),
        ..Info::default()
    };
    let turning = Turning {
        door: door.clone(),
        link: link.clone(),
        rig: rig.clone(),
        one: Arc::default(),
    };
    let beside = Router::new()
        .route("/api/state", put(turn))
        .with_state(turning)
        .route("/api/status", get(status))
        .with_state((rig, link))
        .fallback(page);
    door.router(about, own, beside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[tokio::test(start_paused = true)]
    async fn one_picture_of_the_wall_is_for_all_who_ask_at_about_the_same_time() {
        let (wall, mut asked) = mpsc::channel::<oneshot::Sender<Still>>(8);
        let pictures = Pictures::new(wall, mpsc::channel(1).0);
        let taken = Arc::new(AtomicUsize::new(0));
        let count = taken.clone();
        tokio::spawn(async move {
            while let Some(who) = asked.recv().await {
                count.fetch_add(1, SeqCst);
                let [width, height] = SIZE;
                let rgba = vec![0; (width * height * 4) as usize];
                let _ = who.send(Still {
                    width,
                    height,
                    rgba,
                });
            }
        });
        let ask = async || {
            assert!(pictures.of_the_wall().await.is_some());
            taken.load(SeqCst)
        };
        assert_eq!([ask().await, ask().await], [1, 1]);
        tokio::time::advance(FRESH - Duration::from_millis(1)).await;
        assert_eq!(ask().await, 1);
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!([ask().await, ask().await], [2, 2]);
    }
}
