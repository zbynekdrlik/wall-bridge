//! Draws the wall, sixty pictures a second, each at its time.

use crate::beat::Beat;
use crate::ndi::Sender;
use crate::send::{self, Going};
use anyhow::{Context, anyhow};
use gpu_card::{Card, Ring, Still};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{info, warn};
use wall_api::Output;
use wall_core::{CANVAS, Day, Look, Said, Scene, Stage};
use wall_draw::{FORMAT, Trouble, Wall};

pub const SIZE: [u32; 2] = [CANVAS[0] as u32, CANVAS[1] as u32];
pub const RATE: u32 = 60;
/// So many seconds a scene waits for its films, and a text for its letters. Then it comes, and what is
/// not there yet comes later.
const PATIENCE: f64 = 1.0;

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

/// Draws and sends until nobody can give orders any more, or something breaks.
pub fn run(
    card: &Card,
    [media, fonts]: [&Path; 2],
    orders: &Receiver<Order>,
    said: watch::Receiver<Said>,
    sender: Option<Sender>,
    mut asked: mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
) -> anyhow::Result<()> {
    let ring = Ring::new(card, FORMAT, SIZE[0], SIZE[1]).solid();
    let wall = Wall::new(card, media, fonts).map_err(|why| anyhow!(why))?;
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
    let mut coming: Option<(Arc<Started>, f64)> = None;
    // The newest of it, and until when it waits for its letters.
    let mut words = Said::default();
    let mut waits: Option<f64> = None;
    said.mark_changed();
    let mut troubles = Vec::new();
    // Those that the sending was not told of yet.
    let mut missed = 0;
    loop {
        let (due, left_out) = beat.next(start.elapsed());
        missed += left_out;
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
                Ok(Order::Scene(next, false)) => coming = Some((next, now + PATIENCE)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // Who says it holds this only as long as a change of a text takes.
        if said.has_changed().unwrap_or(false) {
            words.clone_from(&said.borrow_and_update());
            waits = waits.or(Some(now + PATIENCE));
        }
        if let Some(until) = waits
            && (wall.get_ready(stage.listeners(), &words) || now >= until)
        {
            stage.hear(&words, now);
            waits = None;
        }
        let is_ready = |(next, until): &mut (Arc<Started>, f64)| {
            let lacks = stage.lacks(&next.scene, &next.look).into_iter();
            let lacks = lacks.map(|element| (element, &*next.look));
            let is_ready = wall.get_ready(lacks, &words);
            if !is_ready && now >= *until {
                warn!(scene = next.key, "it comes although not all of it is ready");
            }
            is_ready || now >= *until
        };
        if let Some((next, _)) = coming.take_if(is_ready) {
            info!(scene = next.key, day = %next.day, "on the wall");
            stage.go(next.scene.clone(), &next.look, now);
            let _ = news.send(News::On(next));
        }
        let Some(room) = ring.room()? else {
            missed += 1;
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
            missed: std::mem::take(&mut missed),
            drawn: ring.send(encoder, room).context("the card")?,
        };
        if !give(going) {
            return Ok(());
        }
    }
}
