//! The sources of NDI in the network: their pictures for the wall, and their names for who chooses one.

use crate::pictures::{OnCall, Seen, Sender};
use anyhow::Context;
use gpu_card::Card;
use ndi_in::{Live, Receiver, Sources};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Nearly all sources answer within this time.
const FIRST: Duration = Duration::from_secs(1);
/// When nobody has asked for so long, nobody looks any more.
const KEPT: Duration = Duration::from_secs(20);
const NO_LIBRARY: &str = "v config.toml nie je [ndi], tak zdroje zo siete nevidno";

impl Sender for Result<Live, String> {
    fn look(&mut self) -> Result<Seen, String> {
        let live = self.as_mut().map_err(|why| why.clone())?;
        let seen = live.look().map_err(|why| why.to_string())?;
        Ok(Seen {
            is_there: seen != ndi_in::Seen::Nothing,
            is_new: seen == ndi_in::Seen::New,
        })
    }

    fn newest(&mut self) -> Option<wgpu::Texture> {
        self.as_mut().ok()?.newest()
    }

    /// Nothing is written into what was given as long as it is the newest one.
    fn used(&mut self, _: wgpu::SubmissionIndex) {}
}

/// Receives what the scenes show. `library` is the one that the wall is sent with.
pub fn open(card: &Card, library: Option<&Path>) -> anyhow::Result<Box<dyn wall_draw::Live>> {
    let Some(library) = library else {
        return Ok(Box::new(OnCall::new(|_: &str| Err(NO_LIBRARY.to_owned()))));
    };
    let (ndi, _) = ndi_in::start(Some(library)).context("the library of NDI")?;
    // It goes with the last of what it follows.
    let mut receiver = Receiver::new(card, &ndi);
    let follow = move |name: &str| {
        info!(name, "is received");
        receiver.follow(name).map_err(|why| why.to_string())
    };
    Ok(Box::new(OnCall::new(follow)))
}

/// Who sends in the network now.
#[derive(Clone)]
pub struct Senders {
    library: Option<PathBuf>,
    /// Only while somebody chooses one.
    look: Arc<Mutex<Option<Look<Sources>>>>,
}

struct Look<T> {
    sources: T,
    asked: Instant,
}

/// Ends the look when nobody has asked for it for so long. Otherwise says when that can be.
fn end<T>(look: &mut Option<Look<T>>, now: Instant) -> Option<Duration> {
    let left = KEPT.saturating_sub(now.duration_since(look.as_ref()?.asked));
    if left.is_zero() {
        *look = None;
        return None;
    }
    Some(left)
}

impl Senders {
    pub fn new(library: Option<PathBuf>) -> Senders {
        Senders {
            library,
            look: Arc::default(),
        }
    }

    fn look(&self) -> MutexGuard<'_, Option<Look<Sources>>> {
        self.look.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins to look, unless somebody did already. True when this was the first.
    fn begin(&self) -> Result<bool, String> {
        let library = self.library.as_deref().ok_or(NO_LIBRARY)?;
        let mut look = self.look();
        let asked = Instant::now();
        if let Some(look) = &mut *look {
            look.asked = asked;
            return Ok(false);
        }
        let (ndi, _) = ndi_in::start(Some(library)).map_err(|why| why.to_string())?;
        let sources = Sources::look(&ndi).map_err(|why| why.to_string())?;
        *look = Some(Look { sources, asked });
        Ok(true)
    }

    /// Their whole names, in the order of the alphabet. The first answer takes a second.
    pub async fn names(&self) -> Result<Vec<String>, String> {
        let own = self.clone();
        let began = tokio::task::spawn_blocking(move || own.begin()).await;
        let is_first = began.map_err(|why| why.to_string()).flatten();
        let is_first = is_first.inspect_err(|why| warn!(why, "nobody sees who sends"))?;
        if is_first {
            let own = self.clone();
            tokio::spawn(async move {
                loop {
                    let left = end(&mut own.look(), Instant::now());
                    let Some(left) = left else { return };
                    tokio::time::sleep(left).await;
                }
            });
            tokio::time::sleep(FIRST).await;
        }
        let look = self.look();
        let names = look.as_ref().map(|look| look.sources.names());
        names
            .unwrap_or(Ok(Vec::new()))
            .map_err(|why| why.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_looks_any_more_when_nobody_has_asked_for_a_while() {
        let began = Instant::now();
        let after = |seconds: u64| began + Duration::from_secs(seconds);
        let mut look = Some(Look {
            sources: (),
            asked: began,
        });
        assert_eq!(end(&mut look, after(5)), Some(Duration::from_secs(15)));
        // Somebody still has the list before them.
        look.as_mut().unwrap().asked = after(5);
        assert_eq!(end(&mut look, after(20)), Some(Duration::from_secs(5)));
        assert!(look.is_some());
        assert_eq!(end(&mut look, after(25)), None);
        assert!(look.is_none());
        assert_eq!(end(&mut look, after(26)), None);
    }
}
