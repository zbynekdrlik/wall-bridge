//! The program of the wall. See `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`.
//!
//! Three threads keep the wall alive, and nothing that a page asks for can hold them up: one draws
//! ([`draw`]), one takes the pictures back from the card and sends them ([`send`]), and one draws the
//! stills for the page on a card of its own ([`stills`]). The state has one owner ([`owner`]).

mod beat;
mod count;
mod draw;
pub mod films;
mod http;
pub mod lines;
mod memory;
#[cfg(windows)]
mod memory_windows;
mod ndi;
mod owner;
mod patience;
mod pictures;
mod send;
pub mod sources;
#[cfg(windows)]
mod spout;
mod stills;
pub mod store;

use anyhow::{Context, anyhow};
use draw::Tools;
use films::Films;
use gpu_card::{Card, Wanted};
use lines::{Lines, Pace, Program};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use store::Store;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::{error, info};
use wall_core::Day;
use wstack_state::Link;

/// The folder is looked at so often for what was changed by hand.
const LOOK: Duration = Duration::from_secs(2);
/// A film of which nothing more comes for so long is given up.
const SILENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Settings {
    /// The folder with the scenes, films and everything else.
    pub data: PathBuf,
    /// The name of the NDI source, and the library that sends it.
    pub ndi: Option<(String, PathBuf)>,
    /// The program that makes films into DXV, from version 8 on.
    pub ffmpeg: PathBuf,
    /// A part of the name of the graphics card, where there are more.
    pub card: Option<String>,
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
    let store = Store::open(&settings.data)
        .with_context(|| format!("the folder {}", settings.data.display()))?;
    let store = Arc::new(store);
    let own = card(settings.card.as_deref())?;
    info!(card = own.name, data = %settings.data.display(), "the wall starts");
    let sender = match &settings.ndi {
        Some((name, library)) => Some(ndi::Sender::open(library, name).map_err(|e| anyhow!(e))?),
        None => None,
    };

    let (orders, to_draw) = std::sync::mpsc::channel();
    let (news, heard) = mpsc::unbounded_channel();
    let (pictures, asked) = mpsc::channel(8);
    let (broke, mut broken) = oneshot::channel();
    let (media, fonts) = (store.folder("media"), store.folder("fonts"));
    let lines = Arc::new(Lines::default());
    let sources = store.now().sources.clone();
    let wall = {
        let tools = Tools {
            card: own,
            media: media.clone(),
            fonts: fonts.clone(),
            pictures: sources.pictures,
            sender,
        };
        let said = lines.said.subscribe();
        // Both threads end with the last sender of orders.
        let work = move || {
            let done = draw::run(tools, &to_draw, said, asked, &news);
            let _ = broke.send(done);
        };
        thread::Builder::new().name("wall".into()).spawn(work)?
    };
    let stills = stills::start(settings.card.clone(), media, fonts)?;

    let films = Arc::new(Films::new(store.clone(), settings.ffmpeg)?);
    let (link, requests) = Link::new();
    let programs = [
        (Program::Presenter, sources.presenter),
        (Program::SongPlayer, sources.songplayer),
    ];
    // They end with this.
    let mut listening = JoinSet::new();
    for (program, address) in programs {
        if let Some(address) = address {
            listening.spawn(lines::follow(
                program,
                address,
                lines.clone(),
                Pace::default(),
            ));
        }
    }
    let silent = lines.silent.subscribe();
    let owner = owner::Owner::new(store.clone(), orders, films.watch(), silent, settings.today);
    let owner = tokio::spawn(owner.run(requests, heard));
    let looks = {
        let (store, films) = (store.clone(), films.clone());
        tokio::spawn(async move {
            let mut rounds = tokio::time::interval(LOOK);
            loop {
                rounds.tick().await;
                let (store, films) = (store.clone(), films.clone());
                let look = move || {
                    store.look_again();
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
    let (end, ended) = oneshot::channel();
    let pictures = http::Pictures::new(pictures, stills);
    let router = http::router(link, store, films.clone(), pictures, end);
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let done = tokio::select! {
        served = axum::serve(listener, service).into_future() => served.context("the network"),
        drawn = &mut broken => drawn.context("the wall broke down").and_then(|done| done),
        () = stop => Ok(()),
        _ = ended => Ok(()),
    };
    films.end();
    looks.abort();
    owner.abort();
    // With the owner goes the last sender of orders, and with it the wall ends: first the picture that
    // is being sent, and then the source.
    let _ = owner.await;
    let joined = tokio::task::spawn_blocking(move || wall.join()).await;
    let joined = joined.ok().and_then(Result::ok);
    let done = done.and(joined.context("the wall did not end well"));
    info!(?done, "the wall ends");
    done
}
