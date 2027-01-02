//! The pictures that people look at: of the wall as it is, and of how something will be on it.

use crate::ndi::Senders;
use crate::owner;
use crate::stills::{Ask, Asked};
use crate::store::Book;
use axum::body::Bytes;
use gpu_card::Still;
use jpeg_encoder::{ColorType, Encoder};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout};
use wall_api::{Code, Draft};
use wall_core::{Day, Element, Layout, Lies, Look, Place, Scene, Source};
use wall_draw::Alone;
use wstack_state::Failed;

/// A picture on the page fits into this: half of the wall of the hall is as wide.
const SMALL: [f32; 2] = [1290.0, 720.0];
const QUALITY: u8 = 85;
/// The picture of the wall is made so often at most, however many pages look at it.
const FRESH: Duration = Duration::from_millis(400);
/// A still waits for those before it, and for its films.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where pictures come from.
#[derive(Clone)]
pub struct Views {
    wall: mpsc::Sender<oneshot::Sender<Still>>,
    stills: Ask,
    pub senders: Senders,
    /// The last one of the wall.
    last: Arc<tokio::sync::Mutex<Option<(Instant, Bytes)>>>,
}

impl Views {
    pub fn new(wall: mpsc::Sender<oneshot::Sender<Still>>, stills: Ask, senders: Senders) -> Views {
        Views {
            wall,
            stills,
            senders,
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

    /// What is on it now.
    pub async fn wall(&self) -> Result<Bytes, Failed<Code>> {
        let packed = self.of_the_wall().await;
        packed.ok_or_else(|| unavailable("no picture came from the wall"))
    }

    /// How a scene will be on this day. For `at` see [`Draft::at`].
    pub async fn scene(
        &self,
        book: &Book,
        key: &str,
        day: Day,
        at: Option<f32>,
    ) -> Result<View, Failed<Code>> {
        let started = owner::prepared(book, key, day)
            .ok_or_else(|| Failed::new(Code::NotFound, format!("there is no scene {key:?}")))?;
        let what = format!("{day} {key}");
        let alone = Alone {
            lies: lies(book, &started.scene),
            behind: behind(book, &started.scene, Some(day)),
            scene: started.scene,
        };
        let layout = book.stage.clone();
        self.still(what, layout, alone, started.look, at).await
    }

    /// How a scene is that somebody is still at.
    pub async fn draft(&self, book: &Book, draft: Draft) -> Result<View, Failed<Code>> {
        let what = format!("a draft of {}", draft.scene.name);
        let look = Arc::new(draft.look);
        let layout = match draft.stage {
            None => book.stage.clone(),
            Some(stage) => {
                let wrong = stage.check();
                if !wrong.is_empty() {
                    let wrong: Vec<_> = wrong.iter().map(ToString::to_string).collect();
                    return Err(Failed::new(Code::Unfit, wrong.join("; ")));
                }
                Arc::new(*stage)
            }
        };
        let behind = draft.behind;
        let behind = behind.unwrap_or_else(|| self::behind(book, &draft.scene, None));
        let alone = Alone {
            lies: lies(book, &draft.scene),
            behind,
            scene: draft.scene,
        };
        self.still(what, layout, alone, look, draft.at).await
    }

    /// A film or a still alone, as it fills a place of this size, or all of the stage.
    pub async fn medium(
        &self,
        book: &Book,
        file: String,
        size: Option<[f32; 2]>,
    ) -> Result<View, Failed<Code>> {
        if !book.media.contains(&file) {
            let what = format!("there is no film {file:?}");
            return Err(Failed::new(Code::NotFound, what));
        }
        // Not as the panels show it: without the gaps between them.
        let plain = Layout::plain(size.unwrap_or(book.stage.size));
        let [width, height] = plain.size;
        let all = Place::from([0.0, 0.0, width, height]);
        let alone = Element::new(&file, Source::File(file.clone()), all);
        let alone = Alone {
            scene: Scene {
                elements: vec![alone],
                ..Scene::default()
            },
            ..Alone::default()
        };
        self.still(file, plain.into(), alone, Arc::default(), None)
            .await
    }

    async fn still(
        &self,
        what: String,
        layout: Arc<Layout>,
        alone: Alone,
        look: Arc<Look>,
        at: Option<f32>,
    ) -> Result<View, Failed<Code>> {
        let (who, still) = oneshot::channel();
        let asked = Asked {
            what,
            layout,
            alone,
            look,
            at,
            who,
        };
        let asked = self.stills.send(Some(asked)).await;
        asked.map_err(|_| unavailable("nobody draws stills"))?;
        let still = timeout(PATIENCE, still).await.ok().and_then(Result::ok);
        let (still, is_whole) = still.ok_or_else(|| unavailable("no still could be drawn"))?;
        let packed = jpeg(still).await;
        let packed = packed.ok_or_else(|| unavailable("the still could not be packed"))?;
        Ok(View { packed, is_whole })
    }
}

/// How the layer of a scene lies for it alone. That of one that only others show is seen here too.
fn lies(book: &Book, scene: &Scene) -> Lies {
    let layer = book.layers.iter().find(|layer| layer.key == scene.layer);
    match layer.map(wall_core::Layer::lies) {
        Some(Lies::Apart | Lies::Aside) => Lies::Apart,
        _ => Lies::Open,
    }
}

/// The scenes that are seen in this one, as they are prepared for a day when there is one.
fn behind(book: &Book, scene: &Scene, day: Option<Day>) -> Vec<Scene> {
    let behind = wall_core::behind(scene, &book.layers, &book.in_order().collect::<Vec<_>>());
    let of = |(key, scene): (&str, &Scene)| Scene {
        // That of one which is not there any more is the one of none.
        layer: wall_core::Layer::of(&book.layers, scene).into(),
        ..match day {
            Some(day) => book.days.resolve(day, key, scene),
            None => scene.clone(),
        }
    };
    behind.into_iter().map(of).collect()
}

/// How something will be.
pub struct View {
    /// As JPEG.
    pub packed: Bytes,
    /// Nothing of it is missing.
    pub is_whole: bool,
}

fn unavailable(what: &str) -> Failed<Code> {
    Failed::new(Code::Unavailable, what)
}

/// As large as it is on the page, in points.
fn small(size: [u32; 2]) -> [u32; 2] {
    let parts = [0, 1].map(|side| SMALL[side] / size[side] as f32);
    let scale = parts[0].min(parts[1]).min(1.0);
    size.map(|side| ((side as f32 * scale).round() as u32).max(1))
}

/// Smaller and packed, beside everything else.
async fn jpeg(still: Still) -> Option<Bytes> {
    let pack = move || {
        let size = small([still.width, still.height]);
        let small = still.smaller(size);
        let mut packed = Vec::new();
        let [width, height] = size.map(|side| side as u16);
        let encoder = Encoder::new(&mut packed, QUALITY);
        let done = encoder.encode(&small.rgba, width, height, ColorType::Rgba);
        done.ok().map(|()| Bytes::from(packed))
    };
    tokio::task::spawn_blocking(pack).await.ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[test]
    fn a_picture_is_as_large_as_the_page_needs_it() {
        assert_eq!(small([2580, 360]), [1290, 180]);
        assert_eq!(small([1920, 1080]), [1280, 720]);
        assert_eq!(small([700, 300]), [700, 300]);
        assert_eq!(small([8192, 1]), [1290, 1]);
    }

    #[tokio::test(start_paused = true)]
    async fn one_picture_of_the_wall_is_for_all_who_ask_at_about_the_same_time() {
        let (wall, mut asked) = mpsc::channel::<oneshot::Sender<Still>>(8);
        let views = Views::new(wall, mpsc::channel(1).0, Senders::new(None));
        let taken = Arc::new(AtomicUsize::new(0));
        let count = taken.clone();
        tokio::spawn(async move {
            while let Some(who) = asked.recv().await {
                count.fetch_add(1, SeqCst);
                let [width, height] = [2580, 360];
                let rgba = vec![0; (width * height * 4) as usize];
                let _ = who.send(Still {
                    width,
                    height,
                    rgba,
                });
            }
        });
        let ask = async || {
            assert!(views.of_the_wall().await.is_some());
            taken.load(SeqCst)
        };
        assert_eq!([ask().await, ask().await], [1, 1]);
        tokio::time::advance(FRESH - Duration::from_millis(1)).await;
        assert_eq!(ask().await, 1);
        tokio::time::advance(Duration::from_millis(1)).await;
        assert_eq!([ask().await, ask().await], [2, 2]);
    }
}
