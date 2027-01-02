//! Draws the wall, sixty pictures a second, each at its time.

use crate::beat::Beat;
use crate::lines::Lines;
use crate::patience::Waiting;
use crate::pulse::Pulse;
use crate::send::{self, Going, Others, Part};
use crate::{ndi, pictures};
use anyhow::{Context, anyhow};
use gpu_card::{Card, Ring, Still};
use ndi_stream::Stream;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::info;
use wall_api::Output;
use wall_core::{Day, Layer, Layout, Look, Mix, Said, Scene};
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
    Layers(Vec<Layer>),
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
    /// It is told when that has come, see [`News::Stood`].
    Stand(Arc<Layout>, BTreeMap<String, String>),
    /// Gives back all that is open, and waits.
    Off,
    /// What is told from here on goes to somebody else, who knows nothing of what was told before.
    Hear(mpsc::UnboundedSender<News>),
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
    /// The stage is the one that was ordered. What was told before this has the names of the one before.
    Stood,
    Troubles(Vec<Trouble>),
    Output(Output),
}

/// Who is told the news now.
pub struct Told(Mutex<mpsc::UnboundedSender<News>>);

impl Told {
    /// Nobody.
    fn none() -> Told {
        Told(Mutex::new(mpsc::unbounded_channel().0))
    }

    fn lock(&self) -> MutexGuard<'_, mpsc::UnboundedSender<News>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// They may be gone: another show has the wall then, and says so itself.
    pub fn send(&self, news: News) {
        let _ = self.lock().send(news);
    }
}

/// What the wall is drawn with.
pub struct Tools {
    pub card: Card,
    pub media: PathBuf,
    pub fonts: PathBuf,
    /// The senders of pictures, by their names in the scenes.
    pub pictures: BTreeMap<String, String>,
    /// What sends over the network, and receives.
    pub ndi: Option<PathBuf>,
    /// One for each output, or none at all.
    pub streams: Vec<Stream>,
}

/// Where the outputs lie in the picture that is drawn.
#[derive(Debug, PartialEq, Eq)]
struct Cut {
    size: [u32; 2],
    /// The one that is only for the page comes last, and nobody sends it.
    outputs: Vec<Part>,
    /// What people look at.
    view: Part,
}

impl Cut {
    /// Of a stage as it is drawn.
    fn of(layout: &Layout) -> Cut {
        let part = |(begin, output): ([u32; 2], &wall_core::Output)| Part {
            begin,
            size: output.size,
        };
        let view = layout.whole().map(part);
        Cut {
            size: layout.points(),
            outputs: layout.places().map(part).collect(),
            view: view.expect("what is drawn has a view of all"),
        }
    }
}

/// Why the drawing has come to an end.
enum End {
    Off,
    /// The outputs lie elsewhere in the picture from now on, or it has another size.
    Recut(Arc<Layout>),
    /// Nobody can give orders any more.
    Over,
}

impl Tools {
    fn wall(&self, layout: &Arc<Layout>) -> anyhow::Result<Wall> {
        let wall = Wall::new(&self.card, layout, &self.media, &self.fonts);
        let wall = wall.map_err(|why| anyhow!(why))?;
        let pictures = pictures::open(&self.card, &self.pictures);
        let wall = wall.with(pictures.context("the pictures of other programs")?);
        Ok(wall.with_network(ndi::open(&self.card, self.ndi.as_deref())?))
    }
}

/// Draws and sends whenever it is on, until nobody can give orders any more, or something breaks.
pub fn run(
    open: impl Fn(&Layout) -> anyhow::Result<Tools>,
    orders: &Receiver<Order>,
    lines: &Lines,
    mut asked: mpsc::Receiver<oneshot::Sender<Still>>,
    is_on: &watch::Sender<bool>,
    pulse: &Pulse,
) -> anyhow::Result<()> {
    let news = Told::none();
    while let Ok(order) = orders.recv() {
        let layout = match order {
            Order::On(layout) => layout,
            Order::Hear(by) => {
                *news.lock() = by;
                continue;
            }
            _ => continue,
        };
        let tools = open(&layout)?;
        info!(card = tools.card.name, "the wall is on");
        pulse.beat();
        lines.is_old.store(true, Ordering::Release);
        is_on.send_replace(true);
        let end = work(tools, &layout, orders, lines, &mut asked, &news, pulse)?;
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
    news: &Told,
    pulse: &Pulse,
) -> anyhow::Result<End> {
    let streams = std::mem::take(&mut tools.streams);
    let card = &tools.card;
    let mut layout = Arc::new(layout.drawn());
    // Not every picture of another program can go to another thread, so it is made here.
    let mut drawing = Drawing::new(tools.wall(&layout)?, &layout, lines, news);
    loop {
        // The streams go on while it is drawn into another picture: who shows them keeps the last one for
        // the few that are missing.
        let cut = Cut::of(&layout);
        let streams: Vec<_> = cut.outputs.iter().copied().zip(&streams).collect();
        let [width, height] = cut.size;
        let ring = Ring::new(card, width, height).solid();
        let others = Others {
            view: cut.view,
            asked: &mut *asked,
            news,
            pulse,
        };
        let end = thread::scope(|scope| {
            // As many as the ring has: who draws never waits here.
            let (give, take) = sync_channel(gpu_card::RING);
            let sending = thread::Builder::new()
                .name("send".into())
                .spawn_scoped(scope, move || send::run(&take, &streams, others))?;
            let drawn = drawing.go_on(card, &ring, &cut, orders, |going| give.send(going).is_ok());
            drop(give);
            let sent = sending
                .join()
                .map_err(|_| anyhow!("the sending broke down"))?;
            // The reason for the end is most likely on the side where it began.
            drawn.and_then(|end| sent.map(|()| end))
        })?;
        match end {
            End::Recut(next) => {
                info!(before = ?cut, "the outputs lie elsewhere in the picture");
                layout = next;
            }
            end => return Ok(end),
        }
    }
}

/// A scene that waits until all of it can be drawn.
struct Coming {
    scene: Arc<Started>,
    /// It was there long ago.
    is_old: bool,
    /// It takes away what says which panel is which.
    ends_panels: bool,
}

/// What goes on also when the outputs lie elsewhere in the picture.
struct Drawing<'a> {
    lines: &'a Lines,
    news: &'a Told,
    wall: Wall,
    mix: Mix,
    start: Instant,
    beat: Beat,
    /// By the key of its layer.
    coming: BTreeMap<String, Waiting<Coming>>,
    panels: Waiting<Box<(Scene, Arc<Look>)>>,
    words: Said,
    /// The newest of it waits for its letters.
    new_words: Waiting<()>,
    said: watch::Receiver<Said>,
    troubles: Vec<Trouble>,
}

impl Drawing<'_> {
    fn new<'a>(wall: Wall, layout: &Arc<Layout>, lines: &'a Lines, news: &'a Told) -> Drawing<'a> {
        let mut mix = Mix::default();
        mix.stand(layout, 0.0);
        let mut said = lines.said.subscribe();
        said.mark_changed();
        Drawing {
            lines,
            news,
            wall,
            mix,
            start: Instant::now(),
            beat: Beat::new(RATE),
            coming: BTreeMap::new(),
            panels: Waiting::none(),
            words: Said::default(),
            new_words: Waiting::none(),
            said,
            troubles: Vec::new(),
        }
    }

    /// Takes over another stage. Gives it as it is drawn.
    fn stand(
        &mut self,
        layout: &Layout,
        renamed: &BTreeMap<String, String>,
        now: f64,
    ) -> anyhow::Result<Arc<Layout>> {
        let layout = Arc::new(layout.drawn());
        let stood = self.wall.stand(&layout);
        stood.map_err(|why| anyhow!(why).context("the new stage"))?;
        self.mix.rename_places(renamed);
        for next in self.coming.values_mut().filter_map(Waiting::what_mut) {
            Arc::make_mut(&mut next.scene).scene.rename_places(renamed);
        }
        self.mix.stand(&layout, now);
        Ok(layout)
    }

    /// Draws into this ring until nobody takes the pictures any more, or something else has to be done.
    fn go_on(
        &mut self,
        card: &Card,
        ring: &Ring,
        cut: &Cut,
        orders: &Receiver<Order>,
        mut give: impl FnMut(Going) -> bool,
    ) -> anyhow::Result<End> {
        loop {
            let due = self.beat.next(self.start.elapsed());
            let now = due.as_secs_f64();
            self.wall.look_ahead(&self.mix.at(now), now);
            thread::sleep(due.saturating_sub(self.start.elapsed()));
            let began = Instant::now();
            let late = began.duration_since(self.start).saturating_sub(due);
            loop {
                match orders.try_recv() {
                    Ok(Order::Scene(scene, is_old)) => {
                        self.wall.try_again();
                        let into = self.coming.entry(scene.layer.clone());
                        let next = Coming {
                            scene,
                            is_old,
                            ends_panels: !is_old,
                        };
                        into.or_insert_with(Waiting::none).instead(next, now);
                    }
                    Ok(Order::Layers(layers)) => {
                        self.mix.arrange(&layers);
                        self.coming.retain(|key, _| self.mix.has(key));
                    }
                    Ok(Order::Clear(layer, time)) => {
                        self.coming.remove(&layer);
                        self.mix.clear(&layer, time, now);
                        self.news.send(News::Cleared(layer));
                    }
                    Ok(Order::Fade(fade)) => {
                        let element = fade.element.as_deref();
                        self.mix.fade(&fade.layer, element, fade.to, fade.time, now);
                        self.news.send(News::Faded(fade));
                    }
                    Ok(Order::Panels(pattern)) => {
                        self.panels.instead(pattern, now);
                        for next in self.coming.values_mut().filter_map(Waiting::what_mut) {
                            next.ends_panels = false;
                        }
                    }
                    Ok(Order::NoPanels) => {
                        self.panels = Waiting::none();
                        self.mix.hide_panels(0.0, now);
                        self.news.send(News::Panels(false));
                    }
                    Ok(Order::On(_)) => {}
                    Ok(Order::Stand(layout, renamed)) => {
                        let layout = self.stand(&layout, &renamed, now)?;
                        self.news.send(News::Stood);
                        if Cut::of(&layout) != *cut {
                            return Ok(End::Recut(layout));
                        }
                    }
                    Ok(Order::Off) => return Ok(End::Off),
                    Ok(Order::Hear(by)) => {
                        *self.news.lock() = by;
                        // What is wrong is told when it is something else than before.
                        self.troubles.clear();
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(End::Over),
                }
            }
            if let Some(news) = self.lines.news(&mut self.said) {
                self.words = news;
                self.new_words.beside((), now);
            }
            let ready = self.new_words.take(now, |()| {
                self.wall.get_ready(self.mix.listeners(), &self.words)
            });
            if ready.is_some() {
                self.mix.hear(&self.words, now);
            }
            for (layer, waiting) in &mut self.coming {
                let ready = waiting.take(now, |next| {
                    let Started { scene, look, .. } = &*next.scene;
                    let lacks = self.mix.lacks(layer, scene, look, now);
                    self.wall
                        .get_ready(lacks.iter().map(|laid| (laid, &**look)), &self.words)
                });
                let Some((next, is_ready)) = ready else {
                    continue;
                };
                let (started, scene) = (&next.scene, &next.scene.scene);
                info!(scene = started.key, layer, day = %started.day, is_ready, "on the wall");
                let fades = scene.elements.iter().filter_map(|one| one.fade);
                let longest = fades.fold(scene.fade, f32::max);
                let ago = if next.is_old { longest } else { 0.0 };
                self.mix
                    .go(layer, scene.clone(), &started.look, now - f64::from(ago));
                if next.ends_panels {
                    self.mix.hide_panels(scene.fade, now);
                    self.news.send(News::Panels(false));
                }
                self.news.send(News::On(next.scene));
            }
            let ready = self.panels.take(now, |pattern| {
                let (scene, look) = &**pattern;
                let laid = self.mix.lay(scene);
                self.wall
                    .get_ready(laid.iter().map(|laid| (laid, &**look)), &self.words)
            });
            if let Some((pattern, _)) = ready {
                let (scene, look) = *pattern;
                self.mix.show_panels(scene, &look, now);
                self.news.send(News::Panels(true));
            }
            // After a restart those who show the wall have its last picture. They keep it until the scenes
            // are there, and get no dark one.
            if (self.coming.values().filter_map(Waiting::what)).any(|next| next.is_old) {
                continue;
            }
            let Some(room) = ring.room()? else {
                self.beat.leave_out();
                continue;
            };
            let mut encoder = card.device.create_command_encoder(&Default::default());
            let found = self
                .wall
                .draw(&mut encoder, &ring.view, &self.mix.at(now), now);
            if found != self.troubles {
                self.troubles.clone_from(&found);
                self.news.send(News::Troubles(found));
            }
            let drawn = ring.send(encoder, room).context("the card")?;
            let going = Going {
                late,
                began,
                wrote: began.elapsed(),
                missed: self.beat.missed(),
                drawn,
            };
            self.wall.sent();
            // Who sends has the reason.
            if !give(going) {
                return Ok(End::Over);
            }
        }
    }
}
