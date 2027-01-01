//! Draws the wall, sixty pictures a second, each at its time.

use crate::beat::Beat;
use crate::lines::Lines;
use crate::patience::Waiting;
use crate::pictures;
use crate::pulse::Pulse;
use crate::send::{self, Going};
use anyhow::{Context, anyhow};
use gpu_card::{Card, Ring, Still};
use ndi_stream::Stream;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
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
    /// This scene comes, as if it had been there long ago or in its time.
    Scene(Arc<Started>, bool),
    /// Opens the card and the sender, and draws.
    On,
    /// Gives back all that is open, and waits.
    Off,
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
    pub stream: Option<Stream>,
}

/// Why the drawing has come to an end.
enum End {
    Off,
    /// Nobody can give orders any more.
    Over,
}

impl Tools {
    fn wall(&self) -> anyhow::Result<Wall> {
        let wall = Wall::new(&self.card, &self.media, &self.fonts).map_err(|why| anyhow!(why))?;
        let pictures = pictures::open(&self.card, &self.pictures);
        Ok(wall.with(pictures.context("the pictures of other programs")?))
    }
}

/// Draws and sends whenever it is on, until nobody can give orders any more, or something breaks.
pub fn run(
    open: impl Fn() -> anyhow::Result<Tools>,
    orders: &Receiver<Order>,
    lines: &Lines,
    mut asked: mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
    is_on: &watch::Sender<bool>,
    pulse: &Pulse,
) -> anyhow::Result<()> {
    while let Ok(order) = orders.recv() {
        if !matches!(order, Order::On) {
            continue;
        }
        let tools = open()?;
        info!(card = tools.card.name, "the wall is on");
        pulse.beat();
        lines.is_old.store(true, Ordering::Release);
        is_on.send_replace(true);
        let end = work(tools, orders, lines, &mut asked, news, pulse)?;
        if matches!(end, End::Over) {
            break;
        }
        info!("the wall is off");
        is_on.send_replace(false);
    }
    Ok(())
}

fn work(
    mut tools: Tools,
    orders: &Receiver<Order>,
    lines: &Lines,
    asked: &mut mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
    pulse: &Pulse,
) -> anyhow::Result<End> {
    let stream = tools.stream.take();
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
                send::run(&take, stream.as_ref(), asked, news, pulse)
            })?;
        let drawn = draw(card, &ring, wall, orders, lines, news, |going| {
            give.send(going).is_ok()
        });
        drop(give);
        let sent = sending
            .join()
            .map_err(|_| anyhow!("the sending broke down"))?;
        // The reason for the end is most likely on the side where it began.
        drawn.and_then(|end| sent.map(|()| end))
    })
}

fn draw(
    card: &Card,
    ring: &Ring,
    mut wall: Wall,
    orders: &Receiver<Order>,
    lines: &Lines,
    news: &mpsc::UnboundedSender<News>,
    mut give: impl FnMut(Going) -> bool,
) -> anyhow::Result<End> {
    let start = Instant::now();
    let mut beat = Beat::new(RATE);
    let mut stage = Stage::default();
    // Waits until all of it can be drawn.
    let mut coming: Waiting<(Arc<Started>, bool)> = Waiting::none();
    // The newest of it waits for its letters.
    let mut words = Said::default();
    let mut new_words = Waiting::none();
    let mut said = lines.said.subscribe();
    said.mark_changed();
    let mut troubles = Vec::new();
    loop {
        let due = beat.next(start.elapsed());
        let now = due.as_secs_f64();
        wall.look_ahead(&stage.at(now), now);
        thread::sleep(due.saturating_sub(start.elapsed()));
        let began = Instant::now();
        let late = began.duration_since(start).saturating_sub(due);
        loop {
            match orders.try_recv() {
                Ok(Order::Scene(next, is_old)) => {
                    wall.try_again();
                    coming.instead((next, is_old), now);
                }
                Ok(Order::On) => {}
                Ok(Order::Off) => return Ok(End::Off),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(End::Over),
            }
        }
        // Who says it holds this only as long as a change of a text takes.
        if !lines.is_old.load(Ordering::Acquire) && said.has_changed().unwrap_or(false) {
            words.clone_from(&said.borrow_and_update());
            new_words.beside((), now);
        }
        let ready = new_words.take(now, |()| wall.get_ready(stage.listeners(), &words));
        if ready.is_some() {
            stage.hear(&words, now);
        }
        let ready = coming.take(now, |(next, _)| {
            let lacks = stage.lacks(&next.scene, &next.look, now).into_iter();
            let lacks = lacks.map(|element| (element, &*next.look));
            wall.get_ready(lacks, &words)
        });
        if let Some(((next, is_old), is_ready)) = ready {
            info!(scene = next.key, day = %next.day, is_ready, "on the wall");
            let fades = next.scene.elements.iter().filter_map(|one| one.fade);
            let longest = fades.fold(next.scene.fade, f32::max);
            let ago = if is_old { longest } else { 0.0 };
            stage.go(next.scene.clone(), &next.look, now - f64::from(ago));
            let _ = news.send(News::On(next));
        }
        // After a restart those who show the wall have its last picture. They keep it until the scene
        // is there, and get no dark one.
        if coming.what().is_some_and(|(_, is_old)| *is_old) {
            continue;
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
        let drawn = ring.send(encoder, room).context("the card")?;
        let going = Going {
            late,
            began,
            wrote: began.elapsed(),
            missed: beat.missed(),
            drawn,
        };
        wall.sent();
        // Who sends has the reason.
        if !give(going) {
            return Ok(End::Over);
        }
    }
}
