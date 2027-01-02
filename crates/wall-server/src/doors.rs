//! Every show has a door of its own: its files, their owner, and the page and the interface to them under
//! `/show/<key>`. What is asked for without that is for the show that has the wall.

use crate::arena::Arena;
use crate::films::Films;
use crate::http;
use crate::mcp::Tools;
use crate::owner::{Common, Owner};
use crate::rig::Rig;
use crate::store::Store;
use crate::views::Views;
use axum::Router;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use tokio::sync::{OnceCell, oneshot};
use tokio::task::{JoinHandle, spawn_blocking};
use tracing::info;
use wall_api::Wall;
use wstack_state::Link;

/// What is behind all doors.
#[derive(Clone)]
pub struct Behind {
    pub films: Arc<Films>,
    pub arena: Arena,
    pub views: Views,
    pub rig: Rig,
    /// Ends the program.
    pub end: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    /// The public one, when the page is served under it here.
    pub name: Option<String>,
}

/// A show that somebody has asked for.
pub struct Opened {
    pub link: Link<Wall>,
    pub store: Arc<Store>,
    pub router: Router,
    owner: JoinHandle<()>,
}

/// It may be on the way.
type Cell = Arc<OnceCell<Arc<Opened>>>;

pub struct Doors {
    me: Weak<Doors>,
    common: Common,
    pub behind: Behind,
    opened: Mutex<BTreeMap<String, Cell>>,
}

impl Doors {
    pub fn new(common: Common, behind: Behind) -> Arc<Doors> {
        Arc::new_cyclic(|me| Doors {
            me: me.clone(),
            common,
            behind,
            opened: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Cell>> {
        self.opened.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The key of the show that has the wall.
    pub fn wall(&self) -> String {
        self.common.shows.now().wall.clone()
    }

    /// The door of a show, None when there is no such one. It is opened when somebody asks for it first:
    /// nobody needs all of them at a time.
    pub async fn open(&self, key: &str) -> io::Result<Option<Arc<Opened>>> {
        let shows = &self.common.shows;
        if shows.now().get(key).is_none() {
            return Ok(None);
        }
        let cell = self.lock().entry(key.into()).or_default().clone();
        let open = async || {
            let (shows, of) = (shows.clone(), key.to_owned());
            let store = spawn_blocking(move || shows.store(&of)).await;
            let store = Arc::new(store.map_err(io::Error::other)??);
            info!(show = key, "opened");
            let (link, requests) = Link::new();
            let owner = Owner::new(key.into(), store.clone(), self.common.clone());
            let tools = Tools::new(self.me.clone(), key);
            Ok::<_, io::Error>(Arc::new(Opened {
                router: http::show(link.clone(), store.clone(), self.behind.clone(), tools),
                link,
                store,
                owner: tokio::spawn(owner.run(requests)),
            }))
        };
        cell.get_or_try_init(open).await.cloned().map(Some)
    }

    /// Reads again what somebody may have changed by hand, and closes the shows that are not there any more.
    pub fn look_again(&self) {
        let shows = &self.common.shows;
        shows.look_again();
        let all = shows.now();
        let mut opened = self.lock();
        for (key, gone) in opened.extract_if(.., |key, _| all.get(key).is_none()) {
            info!(show = key, "it is not there any more");
            gone.get().inspect(|gone| gone.owner.abort());
        }
        let stores: Vec<_> = opened.values().filter_map(|cell| cell.get()).collect();
        let stores: Vec<_> = stores.into_iter().map(|one| one.store.clone()).collect();
        // Nobody waits at a door for this.
        drop(opened);
        for store in stores {
            store.look_again();
        }
    }

    /// Closes all of them.
    pub fn end(&self) {
        for one in self.lock().values().filter_map(|cell| cell.get()) {
            one.owner.abort();
        }
        self.common.shows.end();
    }
}
