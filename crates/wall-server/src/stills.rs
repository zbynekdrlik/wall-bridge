//! Draws for the page how a scene will be. It has a card of its own, so nothing here can hold up the
//! wall, and one thread, so the page gets one still after another.

use crate::draw::Started;
use gpu_card::Still;
use std::io;
use std::path::PathBuf;
use std::thread;
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};
use wall_draw::Stills;

pub type Asked = (Started, oneshot::Sender<Still>);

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
        while let Some((what, who)) = asked.blocking_recv() {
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
            match by.take(&what.scene, &what.look) {
                Ok((still, troubles)) => {
                    info!(scene = what.key, day = %what.day, ?troubles, "a still");
                    let _ = who.send(still);
                }
                Err(why) => {
                    warn!(%why, scene = what.key, "no still");
                    // The next one gets a new card.
                    stills = None;
                }
            }
        }
    };
    thread::Builder::new().name("stills".into()).spawn(work)?;
    Ok(ask)
}
