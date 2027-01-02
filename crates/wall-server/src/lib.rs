//! The program of the wall. See `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`.
//!
//! Three threads keep the wall alive, and nothing that a page asks for can hold them up: one draws
//! ([`draw`]), one takes the pictures back from the card and sends them ([`send`]), and one draws the
//! stills for the page on a card of its own ([`stills`]). The state has one owner ([`owner`]).

mod arena;
mod beat;
pub mod config;
mod count;
mod doors;
mod draw;
pub mod films;
mod folder;
mod http;
pub mod lines;
mod mcp;
mod memory;
#[cfg(windows)]
mod memory_windows;
mod ndi;
mod owner;
mod patience;
mod pictures;
mod pulse;
mod rig;
mod send;
mod shows;
pub mod sources;
#[cfg(windows)]
mod spout;
mod stills;
pub mod store;
mod typefaces;
mod views;

use anyhow::Context;
use arena::Arena;
use axum::Router;
use axum::serve::ListenerExt;
use config::{Config, Tls};
use doors::{Behind, Doors};
use draw::Tools;
use films::Films;
use gpu_card::{Card, Wanted};
use lines::{Lines, Pace, Program};
use ndi::Senders;
use ndi_stream::Stream;
use owner::Common;
use pulse::Pulse;
use rig::Rig;
use shows::{HALL, Shows};
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::future::{Future, pending};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tracing::{error, info, warn};
use views::Views;
use wall_core::{Day, Layout, Said};
use wstack_https::{Https, Site, Store as Secrets};

/// The folder is looked at so often for what was changed by hand.
const LOOK: Duration = Duration::from_secs(2);
/// A film of which nothing more comes for so long is given up.
const SILENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Settings {
    /// The folder with the scenes, films and everything else.
    pub data: PathBuf,
    /// The folder with the certificate of the public name and what gets it.
    pub secrets: PathBuf,
    pub config: Config,
    pub today: fn() -> Day,
}

/// The card that is asked for, with what films need.
fn card(part: Option<&str>) -> Result<Card, gpu_card::GpuError> {
    let fits = |adapter: &wgpu::Adapter| {
        let name = adapter.get_info().name;
        part.is_none_or(|part| name.contains(part))
    };
    Card::wanted(Wanted {
        features: wgpu::Features::TEXTURE_COMPRESSION_BC,
        backends: cfg!(windows).then_some(wgpu::Backends::DX12),
        fits: Some(&fits),
    })
}

/// Runs until `stop` comes, or until something breaks that only a new start repairs.
pub async fn run(
    settings: Settings,
    listener: TcpListener,
    stop: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let (orders, to_draw) = std::sync::mpsc::channel();
    let shows = Shows::open(&settings.data, orders);
    // What all shows have together can be read from any of them.
    let read = shows.and_then(|shows| {
        let store = shows.store(HALL)?;
        Ok((shows, store))
    });
    let read = read.with_context(|| format!("the folder {}", settings.data.display()));
    let (shows, store) = read?;
    let config = settings.config;
    info!(data = %settings.data.display(), ?config, "the wall starts");

    let (pictures, asked) = mpsc::channel(8);
    let (broke, mut broken) = oneshot::channel();
    let (media, fonts) = (store.folder("media"), store.folder("fonts"));
    let lines = Arc::new(Lines::default());
    let sources = store.now().sources.clone();
    let (turned, is_on) = watch::channel(false);
    let pulse = Pulse::new();
    let wall = {
        let (media, fonts) = (media.clone(), fonts.clone());
        let (part, ndi, pictures) = (config.card.clone(), config.ndi.clone(), sources.pictures);
        let open = move |layout: &Layout| {
            let mut streams = Vec::new();
            for (ndi, (number, output)) in (ndi.iter())
                .flat_map(|ndi| layout.outputs.iter().enumerate().map(move |it| (ndi, it)))
            {
                let (name, port) = ndi.source(number, &output.name);
                info!(output = output.name, name, port, "goes out");
                streams.push(Stream::open(&name, port, draw::RATE, Some(&ndi.library))?);
            }
            Ok(Tools {
                card: card(part.as_deref())?,
                media: media.clone(),
                fonts: fonts.clone(),
                pictures: pictures.clone(),
                ndi: ndi.as_ref().map(|ndi| ndi.library.clone()),
                streams,
            })
        };
        let (lines, beats) = (lines.clone(), pulse.clone());
        // Both threads end with the last sender of orders.
        let work = move || {
            let done = draw::run(open, &to_draw, &lines, asked, &turned, &beats);
            let _ = broke.send(done);
        };
        thread::Builder::new().name("wall".into()).spawn(work)?
    };
    let (stills, drawn_stills) = stills::start(config.card.clone(), media, fonts)?;

    let films = Films::new(&store, config.ffmpeg.clone(), config.keep_free_gb)?;
    let films = Arc::new(films);
    let programs = [
        (Program::Presenter, sources.presenter),
        (Program::SongPlayer, sources.songplayer),
    ];
    let programs = programs.map(|(program, address)| address.map(|address| (program, address)));
    let programs: Vec<_> = programs.into_iter().flatten().collect();
    let listening = tokio::spawn(listen(programs.clone(), lines.clone(), is_on.clone()));
    let (end, ended) = oneshot::channel();
    let senders = Senders::new(config.ndi.as_ref().map(|ndi| ndi.library.clone()));
    let (told, https) = watch::channel(None);
    let silent = lines.silent.subscribe();
    let shows = Arc::new(shows);
    let behind = Behind {
        films: films.clone(),
        arena: Arena::new(config.arena.clone(), shows.clone(), films.clone()),
        views: Views::new(pictures, stills.clone(), senders),
        rig: Rig::new(&config, programs, silent, is_on.clone(), pulse, https),
        end: Arc::new(Mutex::new(Some(end))),
        name: config.tls.as_ref().map(|tls| tls.name.clone()),
    };
    let common = Common {
        shows,
        films: films.watch(),
        silent: lines.silent.subscribe(),
        is_on,
        today: settings.today,
    };
    let doors = Doors::new(common, behind);
    let on_the_wall = doors.wall();
    let opened = doors.open(&on_the_wall).await;
    opened.with_context(|| format!("the show {on_the_wall:?}"))?;
    let looks = {
        let (doors, films) = (doors.clone(), films.clone());
        tokio::spawn(async move {
            let mut rounds = tokio::time::interval(LOOK);
            loop {
                rounds.tick().await;
                let (doors, films) = (doors.clone(), films.clone());
                let look = move || {
                    doors.look_again();
                    films.give_up(SILENCE);
                };
                let looked = tokio::task::spawn_blocking(look).await;
                if let Err(why) = looked {
                    error!(%why, "the folder could not be looked at");
                }
            }
        })
    };
    info!(address = %listener.local_addr()?, "listens");
    let router = http::router(doors.clone());
    let public = public(
        config.tls,
        Secrets::new(&settings.secrets),
        router.clone(),
        told,
    );
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    // A change and the answer that it is done are two small messages. Otherwise the system holds the second
    // one back until the page has confirmed the first: 40 ms on Linux. `wstack_https` does it by itself.
    let listener = listener.tap_io(|stream| {
        if let Err(why) = stream.set_nodelay(true) {
            warn!(%why, "answers to this connection come late");
        }
    });
    let done = tokio::select! {
        served = axum::serve(listener, service).into_future() => served.context("the network"),
        drawn = &mut broken => drawn.context("the wall broke down").and_then(|done| done),
        never = public => match never {},
        () = stop => Ok(()),
        _ = ended => Ok(()),
    };
    films.end();
    looks.abort();
    listening.abort();
    // With this nobody gives orders any more, and so the wall ends: first the picture that is being sent, and
    // then the source.
    doors.end();
    // Pages may still be connected and ask.
    let _ = stills.send(None).await;
    let join = move || wall.join().and(drawn_stills.join());
    let joined = tokio::task::spawn_blocking(join).await;
    let joined = joined.ok().and_then(Result::ok);
    let done = done.and(joined.context("the wall did not end well"));
    info!(?done, "the wall ends");
    done
}

/// The page under its public name too, when it has one.
async fn public(
    tls: Option<Tls>,
    secrets: Secrets,
    page: Router,
    told: watch::Sender<Option<Https>>,
) -> Infallible {
    let (name, port) = match tls {
        Some(Tls { name, port }) => (name, port),
        None => pending().await,
    };
    let site = Site {
        name,
        address: (Ipv4Addr::UNSPECIFIED, port).into(),
        app: "wall-bridge".into(),
        no_token: "there is no token of Cloudflare: `--cloudflare-token` takes it".into(),
    };
    wstack_https::serve(site, secrets, page, move |https| tell(&told, https)).await
}

/// It is called again every few seconds while the port is taken.
fn tell(told: &watch::Sender<Option<Https>>, https: Https) {
    let https = Some(https);
    if *told.borrow() != https {
        info!(?https, "the public name");
        told.send_replace(https);
    }
}

/// Listens to the programs as long as the wall is on.
async fn listen(
    programs: Vec<(Program, String)>,
    lines: Arc<Lines>,
    mut is_on: watch::Receiver<bool>,
) {
    while is_on.wait_for(|is_on| *is_on).await.is_ok() {
        // No line is open now. What was said is of another time, and the programs tell all that is so.
        lines.said.send_replace(Said::default());
        lines.is_old.store(false, Ordering::Release);
        // They end with this.
        let mut listening = JoinSet::new();
        for (program, address) in programs.clone() {
            let (lines, pace) = (lines.clone(), Pace::default());
            listening.spawn(lines::follow(program, address, lines, pace));
        }
        // Any change is an end. The value may be as it was: it can be on again before this looks.
        if is_on.changed().await.is_err() {
            return;
        }
        listening.shutdown().await;
        // Nobody asks them, so nobody misses them.
        lines.silent.send_replace(BTreeSet::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::Words;

    /// Presenter tells only what is on, so nobody would ever take such a verse away again.
    #[tokio::test]
    async fn words_from_before_it_was_off_are_forgotten_however_short_that_was() {
        let lines = Arc::new(Lines::default());
        let (turned, is_on) = watch::channel(true);
        let listening = tokio::spawn(listen(Vec::new(), lines.clone(), is_on));
        tokio::task::yield_now().await;
        let verse = |said: &mut Said| said.set(Words::Verse, "POKOJ");
        lines.said.send_modify(verse);
        // Who listens has not had a moment to see it.
        turned.send_replace(false);
        turned.send_replace(true);
        let mut said = lines.said.subscribe();
        let is_gone = said.wait_for(|said| said.get(Words::Verse).is_empty());
        let is_gone = tokio::time::timeout(Duration::from_secs(5), is_gone).await;
        assert!(is_gone.is_ok(), "{:?}", lines.said.borrow());
        listening.abort();
    }

    #[test]
    fn how_the_public_name_is_goes_on_only_when_it_is_new() {
        let (told, mut heard) = watch::channel(None);
        let mut is_new = |error: &str| {
            let error = Some(error.into());
            let https = Https {
                name: "wall.example.org".into(),
                until: None,
                error,
            };
            tell(&told, https.clone());
            let is_new = heard.has_changed().unwrap();
            assert_eq!(*heard.borrow_and_update(), Some(https));
            is_new
        };
        assert!(is_new("the port is taken"));
        assert!(!is_new("the port is taken"));
        assert!(is_new("there is no token"));
    }
}
