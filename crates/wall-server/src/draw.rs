//! Draws the wall, sixty pictures a second, each at its time.

use crate::beat::Beat;
use crate::lines::Lines;
use crate::patience::Waiting;
use crate::pictures;
use crate::pulse::Pulse;
use crate::send::{self, Going, Others, Part};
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
use wall_core::{Day, Layout, Look, Mix, Said, Scene};
use wall_draw::{Trouble, Wall};

pub const RATE: u32 = 60;

/// A scene as it is to be on the wall.
#[derive(Debug, Clone)]
pub struct Started {
    pub key: String,
    /// The key of the layer that it comes into.
    pub layer: String,
    pub day: Day,
    /// With what was prepared for the day.
    pub scene: Scene,
    pub look: Arc<Look>,
}

pub enum Order {
    /// This scene comes, as if it had been there long ago or in its time.
    Scene(Arc<Started>, bool),
    /// There are these layers now, see [`Mix::arrange`].
    Layers(Vec<String>),
    /// What is in a layer goes, or comes no more, see [`Mix::clear`].
    Clear(String, Option<f32>),
    Fade(Fade),
    /// Every panel shows which one it is, until a scene is asked for.
    Panels(Box<(Scene, Arc<Look>)>),
    /// Or until this.
    NoPanels,
    /// Opens the card and the senders, and draws this stage.
    On(Arc<Layout>),
    /// Another stage with the same outputs, and the new names of what is on it, each with the one before.
    Stand(Arc<Layout>, BTreeMap<String, String>),
    /// Gives back all that is open, and waits.
    Off,
}

/// A fader goes, see [`Mix::fade`].
#[derive(Debug, Clone, PartialEq)]
pub struct Fade {
    pub layer: String,
    pub element: Option<String>,
    pub to: f32,
    pub time: f32,
}

/// What the owner of the state is told.
pub enum News {
    On(Arc<Started>),
    /// This layer is empty, or on the way to that.
    Cleared(String),
    Faded(Fade),
    /// Whether the panels show which one each is.
    Panels(bool),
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
    /// One for each output, or none at all.
    pub streams: Vec<Stream>,
}

/// Why the drawing has come to an end.
enum End {
    Off,
    /// Nobody can give orders any more.
    Over,
}

impl Tools {
    fn wall(&self, layout: &Arc<Layout>) -> anyhow::Result<Wall> {
        let wall = Wall::new(&self.card, layout, &self.media, &self.fonts);
        let wall = wall.map_err(|why| anyhow!(why))?;
        let pictures = pictures::open(&self.card, &self.pictures);
        Ok(wall.with(pictures.context("the pictures of other programs")?))
    }
}

/// Draws and sends whenever it is on, until nobody can give orders any more, or something breaks.
pub fn run(
    open: impl Fn(&Layout) -> anyhow::Result<Tools>,
    orders: &Receiver<Order>,
    lines: &Lines,
    mut asked: mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
    is_on: &watch::Sender<bool>,
    pulse: &Pulse,
) -> anyhow::Result<()> {
    while let Ok(order) = orders.recv() {
        let Order::On(layout) = order else {
            continue;
        };
        let tools = open(&layout)?;
        info!(card = tools.card.name, "the wall is on");
        pulse.beat();
        lines.is_old.store(true, Ordering::Release);
        is_on.send_replace(true);
        let end = work(tools, &layout, orders, lines, &mut asked, news, pulse)?;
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
    layout: &Layout,
    orders: &Receiver<Order>,
    lines: &Lines,
    asked: &mut mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
    pulse: &Pulse,
) -> anyhow::Result<End> {
    let streams = std::mem::take(&mut tools.streams);
    let card = &tools.card;
    let layout = Arc::new(layout.drawn());
    let part = |(begin, output): ([u32; 2], &wall_core::Output)| Part {
        begin,
        size: output.size,
    };
    // The one that is only for the page comes last, and nobody sends it.
    let streams: Vec<_> = layout.places().map(part).zip(streams).collect();
    let view = layout.whole().map(part);
    let view = view.expect("what is drawn has a view of all");
    let [width, height] = layout.points();
    let ring = Ring::new(card, width, height).solid();
    // Not every picture of another program can go to another thread, so it is made here.
    let wall = tools.wall(&layout)?;
    let mut mix = Mix::default();
    mix.stand(&layout, 0.0);
    thread::scope(|scope| {
        // As many as the ring has: who draws never waits here.
        let (give, take) = sync_channel(gpu_card::RING);
        let sending =
            thread::Builder::new()
                .name("send".into())
                .spawn_scoped(scope, move || {
                    let others = Others {
                        view,
                        asked,
                        news,
                        pulse,
                    };
                    send::run(&take, &streams, others)
                })?;
        let drawn = draw(card, &ring, (wall, mix), orders, lines, news, |going| {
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

/// A scene that waits until all of it can be drawn.
struct Coming {
    scene: Arc<Started>,
    /// It was there long ago.
    is_old: bool,
    /// It takes away what says which panel is which.
    ends_panels: bool,
}

fn draw(
    card: &Card,
    ring: &Ring,
    (mut wall, mut mix): (Wall, Mix),
    orders: &Receiver<Order>,
    lines: &Lines,
    news: &mpsc::UnboundedSender<News>,
    mut give: impl FnMut(Going) -> bool,
) -> anyhow::Result<End> {
    let start = Instant::now();
    let mut beat = Beat::new(RATE);
    // By the key of its layer.
    let mut coming: BTreeMap<String, Waiting<Coming>> = BTreeMap::new();
    let mut panels: Waiting<Box<(Scene, Arc<Look>)>> = Waiting::none();
    // The newest of it waits for its letters.
    let mut words = Said::default();
    let mut new_words = Waiting::none();
    let mut said = lines.said.subscribe();
    said.mark_changed();
    let mut troubles = Vec::new();
    loop {
        let due = beat.next(start.elapsed());
        let now = due.as_secs_f64();
        wall.look_ahead(&mix.at(now), now);
        thread::sleep(due.saturating_sub(start.elapsed()));
        let began = Instant::now();
        let late = began.duration_since(start).saturating_sub(due);
        loop {
            match orders.try_recv() {
                Ok(Order::Scene(scene, is_old)) => {
                    wall.try_again();
                    let into = coming.entry(scene.layer.clone());
                    let next = Coming {
                        scene,
                        is_old,
                        ends_panels: !is_old,
                    };
                    into.or_insert_with(Waiting::none).instead(next, now);
                }
                Ok(Order::Layers(keys)) => {
                    mix.arrange(&keys);
                    coming.retain(|key, _| key.is_empty() || keys.contains(key));
                }
                Ok(Order::Clear(layer, time)) => {
                    coming.remove(&layer);
                    mix.clear(&layer, time, now);
                    let _ = news.send(News::Cleared(layer));
                }
                Ok(Order::Fade(fade)) => {
                    let element = fade.element.as_deref();
                    mix.fade(&fade.layer, element, fade.to, fade.time, now);
                    let _ = news.send(News::Faded(fade));
                }
                Ok(Order::Panels(pattern)) => {
                    panels.instead(pattern, now);
                    for next in coming.values_mut().filter_map(Waiting::what_mut) {
                        next.ends_panels = false;
                    }
                }
                Ok(Order::NoPanels) => {
                    panels = Waiting::none();
                    mix.hide_panels(0.0, now);
                    let _ = news.send(News::Panels(false));
                }
                Ok(Order::On(_)) => {}
                Ok(Order::Stand(layout, renamed)) => {
                    let layout = Arc::new(layout.drawn());
                    let stood = wall.stand(&layout);
                    stood.map_err(|why| anyhow!(why).context("the new stage"))?;
                    mix.rename_places(&renamed);
                    for next in coming.values_mut().filter_map(Waiting::what_mut) {
                        Arc::make_mut(&mut next.scene).scene.rename_places(&renamed);
                    }
                    mix.stand(&layout, now);
                }
                Ok(Order::Off) => return Ok(End::Off),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(End::Over),
            }
        }
        if let Some(news) = lines.news(&mut said) {
            words = news;
            new_words.beside((), now);
        }
        let ready = new_words.take(now, |()| wall.get_ready(mix.listeners(), &words));
        if ready.is_some() {
            mix.hear(&words, now);
        }
        for (layer, waiting) in &mut coming {
            let ready = waiting.take(now, |next| {
                let Started { scene, look, .. } = &*next.scene;
                let lacks = mix.lacks(layer, scene, look, now);
                wall.get_ready(lacks.iter().map(|laid| (laid, &**look)), &words)
            });
            let Some((next, is_ready)) = ready else {
                continue;
            };
            let (started, scene) = (&next.scene, &next.scene.scene);
            info!(scene = started.key, layer, day = %started.day, is_ready, "on the wall");
            let fades = scene.elements.iter().filter_map(|one| one.fade);
            let longest = fades.fold(scene.fade, f32::max);
            let ago = if next.is_old { longest } else { 0.0 };
            mix.go(layer, scene.clone(), &started.look, now - f64::from(ago));
            if next.ends_panels {
                mix.hide_panels(scene.fade, now);
                let _ = news.send(News::Panels(false));
            }
            let _ = news.send(News::On(next.scene));
        }
        let ready = panels.take(now, |pattern| {
            let (scene, look) = &**pattern;
            let laid = mix.lay(scene);
            wall.get_ready(laid.iter().map(|laid| (laid, &**look)), &words)
        });
        if let Some((pattern, _)) = ready {
            let (scene, look) = *pattern;
            mix.show_panels(scene, &look, now);
            let _ = news.send(News::Panels(true));
        }
        // After a restart those who show the wall have its last picture. They keep it until the scenes
        // are there, and get no dark one.
        if (coming.values().filter_map(Waiting::what)).any(|next| next.is_old) {
            continue;
        }
        let Some(room) = ring.room()? else {
            beat.leave_out();
            continue;
        };
        let mut encoder = card.device.create_command_encoder(&Default::default());
        let found = wall.draw(&mut encoder, &ring.view, &mix.at(now), now);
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
