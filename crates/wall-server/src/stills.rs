//! Draws for the page how a scene will be. It has a card of its own, so nothing here can hold up the
//! wall, and one thread, so the page gets one still after another.

use gpu_card::Still;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};
use wall_core::{Look, Scene};
use wall_draw::Stills;

pub struct Asked {
    /// For the log.
    pub what: String,
    pub scene: Scene,
    pub look: Arc<Look>,
    /// Gets also whether all of it is there.
    pub who: oneshot::Sender<(Still, bool)>,
}

/// It ends when nobody can ask any more.
pub fn start(
    card: Option<String>,
    media: PathBuf,
    fonts: PathBuf,
) -> io::Result<mpsc::Sender<Asked>> {
    let (ask, mut asked) = mpsc::channel::<Asked>(64);
    let open = move || {
        let card = crate::card(card.as_deref()).map_err(|why| why.to_string())?;
        Stills::new(&card, &media, &fonts)
    };
    let work = move || {
        let mut stills: Option<Stills> = None;
        while let Some(asked) = asked.blocking_recv() {
            let Asked {
                what,
                scene,
                look,
                who,
            } = asked;
            // The page that asked is somewhere else by now.
            if who.is_closed() {
                continue;
            }
            if stills.is_none() {
                match open() {
                    Ok(opened) => stills = Some(opened),
                    Err(why) => {
                        warn!(why, "no card for stills");
                        continue;
                    }
                }
            }
            let Some(by) = &mut stills else { continue };
            match by.take(&scene, &look) {
                Ok((still, troubles)) => {
                    info!(what, ?troubles, "a still");
                    let _ = who.send((still, troubles.is_empty()));
                }
                Err(why) => {
                    warn!(%why, what, "no still");
                    // The next one gets a new card.
                    stills = None;
                }
            }
        }
    };
    thread::Builder::new().name("stills".into()).spawn(work)?;
    Ok(ask)
}
