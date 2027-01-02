//! What can be asked over the network: for every show the door of `wstack_state` with the state and the
//! commands, and the pictures.

use crate::arena::Arena;
use crate::doors::{Behind, Doors};
use crate::films::NoPart;
use crate::mcp::{self, Tools};
use crate::owner::failed;
use crate::rig::{Rig, Status};
use crate::store::{SaveError, Store};
use crate::views::View;
use aide::axum::ApiRouter;
use aide::axum::routing::{get_with, post_with, put_with};
use aide::openapi::Info;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State as Shared};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HOST};
use axum::http::uri::Authority;
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any_service, get, put};
use axum::{Json, Router};
use rig_service::{PowerState, state_from_json};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, PoisonError};
use std::time::Duration;
use tokio::time::timeout;
use tower::ServiceExt;
use tracing::{error, info};
use wall_api::{ArenaDeck, ArenaHas, Code, Command, Draft, FromArena, Preset, Wall};
use wall_core::Day;
use wstack_state::{Body, Door, Failed, Link, Outcome, Place, Refused, Who};

/// The card and the sender are open or closed in this time.
const TURNING: Duration = Duration::from_secs(20);
/// A part of a film that the page sends may have so many bytes.
const PART: usize = 16 << 20;

fn picture(packed: Bytes, kept: &'static str) -> Response {
    let headers = [(CONTENT_TYPE, "image/jpeg"), (CACHE_CONTROL, kept)];
    (headers, packed).into_response()
}

#[derive(Clone)]
struct Own {
    door: Door<Wall>,
    store: Arc<Store>,
    behind: Behind,
}

#[derive(Deserialize, JsonSchema)]
struct Which {
    day: Day,
    /// Its key.
    scene: String,
}

#[derive(Deserialize, JsonSchema)]
struct Composition {
    composition: String,
}

#[derive(Deserialize, JsonSchema)]
struct Name {
    file: String,
}

/// A place that a film fills.
#[derive(Deserialize, JsonSchema)]
struct Room {
    width: u32,
    height: u32,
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
    Ok(picture(own.behind.views.wall().await?, "no-store"))
}

/// How a scene will be.
async fn scene(Shared(own): Shared<Own>, Place(which): Place<Which>) -> Answer {
    let book = own.store.now();
    let view = own
        .behind
        .views
        .scene(&book, &which.scene, which.day, None)
        .await;
    Ok(shown(view?))
}

/// How a scene is while somebody changes it.
async fn draft(Shared(own): Shared<Own>, Body(draft): Body<Draft>) -> Answer {
    let view = own.behind.views.draft(&own.store.now(), draft).await?;
    Ok(picture(view.packed, "no-store"))
}

/// A film or a still alone, for who chooses one.
async fn medium(Shared(own): Shared<Own>, Place(Name { file }): Place<Name>) -> Answer {
    let book = own.store.now();
    Ok(shown(own.behind.views.medium(&book, file, None).await?))
}

/// The same as it fills a place of another shape.
async fn fitted(Shared(own): Shared<Own>, Place(room): Place<Room>) -> Answer {
    let Room {
        width,
        height,
        file,
    } = room;
    if width == 0 || height == 0 {
        return Err(Failed::new(Code::BadRequest, "a place has a size"));
    }
    let size = Some([width as f32, height as f32]);
    let book = own.store.now();
    Ok(shown(own.behind.views.medium(&book, file, size).await?))
}

/// A film comes, one part after the other. How it goes on is in the state.
async fn bring(
    Shared(own): Shared<Own>,
    Place(Part { file, from, of }): Place<Part>,
    part: Bytes,
) -> Result<(), Failed<Code>> {
    let (films, name) = (own.behind.films.clone(), file.clone());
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
        tokio::task::spawn_blocking(move || own.behind.films.convert(&file, &own.store));
    }
    Ok(())
}

/// The page puts a mark of what is in the scene into the address. What was missing can come later.
fn shown(View { packed, is_whole }: View) -> Response {
    let keep = "private, max-age=86400, immutable";
    picture(packed, if is_whole { keep } else { "no-store" })
}

/// Who sends over NDI in the network now.
async fn senders(Shared(own): Shared<Own>) -> Result<Json<Vec<String>>, Failed<Code>> {
    let names = own.behind.views.senders.names().await;
    names.map(Json).map_err(|why| unavailable(&why))
}

/// What an output preset of Arena says of a stage. Nothing is changed by it.
async fn preset(text: String) -> Result<Json<Preset>, Failed<Code>> {
    let read = wall_arena::stage(&text);
    let read = read.map_err(|why| Failed::new(Code::Unfit, why.to_string()))?;
    let wrong = read.layout.check().into_iter().map(|one| one.to_string());
    let notes = read.notes.into_iter().chain(wrong).collect();
    info!(stage = ?read.layout, ?notes, "a preset of Arena");
    Ok(Json(Preset {
        stage: read.layout,
        notes,
    }))
}

/// Reads files of Arena, or makes something out of them. It takes a while.
async fn arena<T: Send + 'static>(
    own: &Own,
    what: impl FnOnce(&Arena, &Store) -> Result<T, SaveError> + Send + 'static,
) -> Result<T, Failed<Code>> {
    let (arena, store) = (own.behind.arena.clone(), own.store.clone());
    let done = tokio::task::spawn_blocking(move || what(&arena, &store)).await;
    done.map_err(|_| unavailable("the files of Arena were not read"))?
        .map_err(failed)
}

async fn arena_has(Shared(own): Shared<Own>) -> Result<Json<ArenaHas>, Failed<Code>> {
    arena(&own, |arena, _| arena.has()).await.map(Json)
}

async fn arena_decks(
    Shared(own): Shared<Own>,
    Place(Composition { composition }): Place<Composition>,
) -> Result<Json<Vec<ArenaDeck>>, Failed<Code>> {
    let decks = arena(&own, move |arena, _| arena.decks(&composition)).await;
    decks.map(Json)
}

/// The show is there with the answer, and its films come after that.
async fn arena_make(
    Shared(own): Shared<Own>,
    Body(from): Body<FromArena>,
) -> Result<(), Failed<Code>> {
    let key = from.key.clone();
    let films = arena(&own, move |arena, store| arena.make(&from, store)).await?;
    let arena = own.behind.arena.clone();
    tokio::task::spawn_blocking(move || arena.bring(&key, &films));
    Ok(())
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

/// What no page needs is not there under a public name: from outside that way leads through a tunnel, which
/// ends on this computer, so the address of who asks says nothing.
async fn near(request: Request, next: Next) -> Response {
    let host = request.headers().get(HOST);
    let host = host.and_then(|host| host.to_str().ok()?.parse::<Authority>().ok());
    if host.is_some_and(|host| is_near(host.host())) {
        return next.run(request).await;
    }
    Refused::not_found("this is only for the same network").into_response()
}

/// A name that is given out only in the network of the hall.
fn is_near(host: &str) -> bool {
    let address = host.trim_start_matches('[').trim_end_matches(']');
    let end = host.rsplit_once('.').map(|(_, end)| end);
    address.parse::<IpAddr>().is_ok()
        || end.is_none_or(|end| {
            ["lan", "local"]
                .iter()
                .any(|of| end.eq_ignore_ascii_case(of))
        })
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
        .behind
        .end
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    end.map(|end| end.send(()));
    Ok(())
}

/// The show that an address is of, and what is asked of it.
fn show_of(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/show/")?;
    Some(rest.find('/').map_or((rest, ""), |at| rest.split_at(at)))
}

/// Leads to the door of the show that is asked for.
async fn lead(Shared(doors): Shared<Arc<Doors>>, mut request: Request) -> Response {
    let to = |key: &str| Redirect::temporary(&format!("/show/{key}/")).into_response();
    let path = request.uri().path().to_owned();
    let key = match show_of(&path) {
        // The page keeps the show that it was opened with.
        None if path == "/" => return to(&doors.wall()),
        None => doors.wall(),
        Some((key, "")) => return to(key),
        Some((key, rest)) => {
            let query = request.uri().query().map(|query| format!("?{query}"));
            let rest = format!("{rest}{}", query.unwrap_or_default());
            let Ok(rest) = rest.parse() else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            *request.uri_mut() = rest;
            key.to_owned()
        }
    };
    match doors.open(&key).await {
        Ok(Some(show)) => match show.router.clone().oneshot(request).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        },
        // Who has the address of its page gets to one that is there.
        Ok(None) if request.uri().path() == "/" => to(&doors.wall()),
        Ok(None) => Refused::not_found("there is no such show").into_response(),
        Err(why) => {
            error!(show = key, %why, "it cannot be opened");
            unavailable("the show cannot be read").into_response()
        }
    }
}

/// All that the program answers.
pub fn router(doors: Arc<Doors>) -> Router {
    Router::new().fallback(lead).with_state(doors)
}

/// The door of one show.
pub fn show(link: Link<Wall>, store: Arc<Store>, behind: Behind, tools: Tools) -> Router {
    let door = Door::new(link.clone()).domains(&["newlevel.media"]);
    let door = door.domains(behind.name.as_deref().as_slice());
    let rig = behind.rig.clone();
    let own = Own {
        door: door.clone(),
        store,
        behind,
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
            "/draft",
            post_with(draft, |op| {
                op.summary("A picture of a scene that may not be saved. Nothing is changed by it")
            }),
        )
        .api_route(
            "/media/{file}",
            get_with(medium, |op| {
                op.summary("A film alone, as it fills all of the stage")
            }),
        )
        .api_route(
            "/fitted/{width}/{height}/{file}",
            get_with(fitted, |op| {
                op.summary("A film alone, as it fills a place of this shape")
            }),
        )
        .api_route(
            "/media/{file}/{from}/{of}",
            put_with(bring, |op| op.summary("A part of a new film"))
                .layer(DefaultBodyLimit::max(PART)),
        )
        .api_route(
            "/senders",
            get_with(senders, |op| {
                op.summary("The names of all sources of NDI that are in the network now")
            }),
        )
        .api_route(
            "/preset",
            post_with(preset, |op| {
                op.summary("An output preset of Resolume Arena as a stage, which is not saved")
            }),
        )
        .api_route(
            "/arena",
            get_with(arena_has, |op| {
                op.summary("The compositions and the presets that Resolume Arena has here")
            })
            .post_with(arena_make, |op| {
                op.summary(
                    "Makes another show out of a deck of Arena, with its films and its fonts",
                )
            }),
        )
        .api_route(
            "/arena/{composition}",
            get_with(arena_decks, |op| {
                op.summary("The decks of a composition of Arena")
            }),
        )
        .route("/stop", axum::routing::post(stop).layer(from_fn(near)))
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
        .route(
            "/mcp",
            any_service(mcp::service(tools)).layer(from_fn(near)),
        )
        .fallback(page);
    door.router(about, own, beside)
}
