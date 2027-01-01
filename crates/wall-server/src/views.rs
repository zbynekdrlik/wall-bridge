//! The pictures that people look at: of the wall as it is, and of how something will be on it.

use crate::draw::SIZE;
use crate::owner;
use crate::stills::Asked;
use crate::store::Book;
use axum::body::Bytes;
use gpu_card::Still;
use jpeg_encoder::{ColorType, Encoder};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout};
use wall_api::Code;
use wall_core::{CANVAS, Day, Element, Fit, Look, Paint, Place, Scene, Source};
use wstack_state::Failed;

/// A picture on the page is this large: half of the wall.
const SMALL: [u32; 2] = [SIZE[0] / 2, SIZE[1] / 2];
const QUALITY: u8 = 85;
/// The picture of the wall is made so often at most, however many pages look at it.
const FRESH: Duration = Duration::from_millis(400);
/// A still waits for those before it, and for its films.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where pictures come from.
#[derive(Clone)]
pub struct Views {
    wall: mpsc::Sender<oneshot::Sender<Still>>,
    stills: mpsc::Sender<Asked>,
    /// The last one of the wall.
    last: Arc<tokio::sync::Mutex<Option<(Instant, Bytes)>>>,
}

impl Views {
    pub fn new(wall: mpsc::Sender<oneshot::Sender<Still>>, stills: mpsc::Sender<Asked>) -> Views {
        Views {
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

    /// What is on it now.
    pub async fn wall(&self) -> Result<Bytes, Failed<Code>> {
        let packed = self.of_the_wall().await;
        packed.ok_or_else(|| unavailable("no picture came from the wall"))
    }

    /// How a scene will be on this day.
    pub async fn scene(&self, book: &Book, key: &str, day: Day) -> Result<View, Failed<Code>> {
        let started = owner::prepared(book, key, day)
            .ok_or_else(|| Failed::new(Code::NotFound, format!("there is no scene {key:?}")))?;
        let what = format!("{day} {key}");
        self.still(what, started.scene, started.look).await
    }

    /// A film or a still alone on the wall.
    pub async fn medium(&self, book: &Book, file: String) -> Result<View, Failed<Code>> {
        if !book.media.contains(&file) {
            let what = format!("there is no film {file:?}");
            return Err(Failed::new(Code::NotFound, what));
        }
        let alone = Element {
            name: file.clone(),
            source: Source::File(file.clone()),
            place: Place {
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
            swells: false,
        };
        let alone = Scene {
            name: String::new(),
            fade: 0.0,
            order: 0,
            elements: vec![alone],
        };
        self.still(file, alone, Arc::default()).await
    }

    async fn still(
        &self,
        what: String,
        scene: Scene,
        look: Arc<Look>,
    ) -> Result<View, Failed<Code>> {
        let (who, still) = oneshot::channel();
        let asked = Asked {
            what,
            scene,
            look,
            who,
        };
        let asked = self.stills.send(asked).await;
        asked.map_err(|_| unavailable("nobody draws stills"))?;
        let still = timeout(PATIENCE, still).await.ok().and_then(Result::ok);
        let (still, is_whole) = still.ok_or_else(|| unavailable("no still could be drawn"))?;
        let packed = jpeg(still).await;
        let packed = packed.ok_or_else(|| unavailable("the still could not be packed"))?;
        Ok(View { packed, is_whole })
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[tokio::test(start_paused = true)]
    async fn one_picture_of_the_wall_is_for_all_who_ask_at_about_the_same_time() {
        let (wall, mut asked) = mpsc::channel::<oneshot::Sender<Still>>(8);
        let views = Views::new(wall, mpsc::channel(1).0);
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
