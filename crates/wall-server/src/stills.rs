//! Draws for the page how a scene will be. It has a card of its own, so nothing here can hold up the
//! wall, and one thread, so the page gets one still after another.

use gpu_card::Still;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};
use wall_core::{Layout, Look, Scene};
use wall_draw::Stills;

pub struct Asked {
    /// For the log.
    pub what: String,
    /// The stage that it is on.
    pub layout: Arc<Layout>,
    pub scene: Scene,
    /// What is in the layers that it shows.
    pub behind: Vec<Scene>,
    pub look: Arc<Look>,
    /// See [`wall_api::Draft::at`].
    pub at: Option<f32>,
    /// Gets also whether all of it is there.
    pub who: oneshot::Sender<(Still, bool)>,
}

/// Where stills are asked for. Nothing ends it.
pub type Ask = mpsc::Sender<Option<Asked>>;

/// It is to be waited for when the program ends: until then it has a card open.
pub fn start(
    card: Option<String>,
    media: PathBuf,
    fonts: PathBuf,
) -> io::Result<(Ask, JoinHandle<()>)> {
    let (ask, mut asked) = mpsc::channel::<Option<Asked>>(64);
    let open = move |view: &Arc<Layout>| {
        let card = crate::card(card.as_deref()).map_err(|why| why.to_string())?;
        Stills::new(&card, view, &media, &fonts)
    };
    let work = move || {
        let mut stills: Option<Stills> = None;
        while let Some(Some(asked)) = asked.blocking_recv() {
            let Asked {
                what,
                layout,
                scene,
                behind,
                look,
                at,
                who,
            } = asked;
            // The page that asked is somewhere else by now.
            if who.is_closed() {
                continue;
            }
            let view = Arc::new(layout.view());
            if stills.is_none() {
                match open(&view) {
                    Ok(opened) => stills = Some(opened),
                    Err(why) => {
                        warn!(why, "no card for stills");
                        continue;
                    }
                }
            }
            let Some(by) = &mut stills else { continue };
            let stood = by.stand(&view);
            let taken = stood.and_then(|()| {
                let taken = by.take_with(&scene, &look, &behind, at);
                taken.map_err(|why| why.to_string())
            });
            match taken {
                Ok((still, troubles)) => {
                    // Who looks at a move asks for many of them every second.
                    if at.is_none() {
                        info!(what, ?troubles, "a still");
                    }
                    let _ = who.send((still, troubles.is_empty()));
                }
                Err(why) => {
                    warn!(why, what, "no still");
                    // The next one gets a new card.
                    stills = None;
                }
            }
        }
    };
    let thread = thread::Builder::new().name("stills".into()).spawn(work)?;
    Ok((ask, thread))
}
