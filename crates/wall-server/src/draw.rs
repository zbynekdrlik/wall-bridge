//! Draws the wall, sixty pictures a second, each at its time.

use crate::beat::Beat;
use crate::ndi::Sender;
use crate::patience::Waiting;
use crate::pictures;
use crate::send::{self, Going};
use anyhow::{Context, anyhow};
use gpu_card::{Card, Ring, Still};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::info;
use wall_api::Output;
use wall_core::{CANVAS, Day, Look, Said, Scene, Stage};
use wall_draw::{Trouble, Wall};

pub const SIZE: [u32; 2] = [CANVAS[0] as u32, CANVAS[1] as u32];
pub const RATE: u32 = 60;

/// A scene as it is to be on the wall.
#[derive(Debug)]
pub struct Started {
    pub key: String,
    pub day: Day,
    /// With what was prepared for the day.
    pub scene: Scene,
    pub look: Arc<Look>,
}

pub enum Order {
    /// This scene comes, at once or in its time.
    Scene(Arc<Started>, bool),
}

/// What the owner of the state is told.
pub enum News {
    On(Arc<Started>),
    Troubles(Vec<Trouble>),
    Output(Output),
}

/// What the wall is drawn with.
pub struct Tools {
    pub card: Card,
    pub media: PathBuf,
    pub fonts: PathBuf,
    /// The senders of pictures, by their names in the scenes.
    pub pictures: BTreeMap<String, String>,
    pub sender: Option<Sender>,
}

impl Tools {
    fn wall(&self) -> anyhow::Result<Wall> {
        let wall = Wall::new(&self.card, &self.media, &self.fonts).map_err(|why| anyhow!(why))?;
        let pictures = pictures::open(&self.card, &self.pictures);
        Ok(wall.with(pictures.context("the pictures of other programs")?))
    }
}

/// Draws and sends until nobody can give orders any more, or something breaks.
pub fn run(
    mut tools: Tools,
    orders: &Receiver<Order>,
    said: watch::Receiver<Said>,
    mut asked: mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
) -> anyhow::Result<()> {
    let sender = tools.sender.take();
    let card = &tools.card;
    let ring = Ring::new(card, SIZE[0], SIZE[1]).solid();
    // Not every picture of another program can go to another thread, so it is made here.
    let wall = tools.wall()?;
    thread::scope(|scope| {
        // As many as the ring has: who draws never waits here.
        let (give, take) = sync_channel(gpu_card::RING);
        let sending = thread::Builder::new()
            .name("send".into())
            .spawn_scoped(scope, move || {
                send::run(&take, sender.as_ref(), &mut asked, news)
            })?;
        let drawn = draw(card, &ring, wall, orders, said, news, |going| {
            give.send(going).is_ok()
        });
        drop(give);
        let sent = sending
            .join()
            .map_err(|_| anyhow!("the sending broke down"))?;
        // The reason for the end is most likely on the side where it began.
        drawn.and(sent)
    })
}

fn draw(
    card: &Card,
    ring: &Ring,
    mut wall: Wall,
    orders: &Receiver<Order>,
    mut said: watch::Receiver<Said>,
    news: &mpsc::UnboundedSender<News>,
    mut give: impl FnMut(Going) -> bool,
) -> anyhow::Result<()> {
    let start = Instant::now();
    let mut beat = Beat::new(RATE);
    let mut stage = Stage::default();
    // Waits until all of it can be drawn.
    let mut coming: Waiting<Arc<Started>> = Waiting::none();
    // The newest of it waits for its letters.
    let mut words = Said::default();
    let mut new_words = Waiting::none();
    said.mark_changed();
    let mut troubles = Vec::new();
    loop {
        let due = beat.next(start.elapsed());
        let now = due.as_secs_f64();
        wall.look_ahead(&stage.at(now), now);
        thread::sleep(due.saturating_sub(start.elapsed()));
        let began = Instant::now();
        loop {
            match orders.try_recv() {
                Ok(Order::Scene(next, true)) => {
                    // As if it had come long ago.
                    let fades = next.scene.elements.iter().filter_map(|one| one.fade);
                    let longest = fades.fold(next.scene.fade, f32::max);
                    stage.go(next.scene.clone(), &next.look, now - f64::from(longest));
                    let _ = news.send(News::On(next));
                }
                Ok(Order::Scene(next, false)) => coming.instead(next, now),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // Who says it holds this only as long as a change of a text takes.
        if said.has_changed().unwrap_or(false) {
            words.clone_from(&said.borrow_and_update());
            new_words.beside((), now);
        }
        let ready = new_words.take(now, |()| wall.get_ready(stage.listeners(), &words));
        if ready.is_some() {
            stage.hear(&words, now);
        }
        let ready = coming.take(now, |next| {
            let lacks = stage.lacks(&next.scene, &next.look).into_iter();
            let lacks = lacks.map(|element| (element, &*next.look));
            wall.get_ready(lacks, &words)
        });
        if let Some((next, is_ready)) = ready {
            info!(scene = next.key, day = %next.day, is_ready, "on the wall");
            stage.go(next.scene.clone(), &next.look, now);
            let _ = news.send(News::On(next));
        }
        let Some(room) = ring.room()? else {
            beat.leave_out();
            continue;
        };
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let found = wall.draw(&mut encoder, &ring.view, &stage.at(now), now);
        if found != troubles {
            troubles.clone_from(&found);
            let _ = news.send(News::Troubles(found));
        }
        let going = Going {
            began,
            missed: beat.missed(),
            drawn: ring.send(encoder, room).context("the card")?,
        };
        wall.sent();
        if !give(going) {
            return Ok(());
        }
    }
}
