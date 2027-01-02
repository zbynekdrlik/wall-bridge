//! Draws what is on the wall at a moment.
//!
//! Whoever draws waits for nobody: films are read and letters are painted on threads of their own.
//! Before a scene comes, [`Wall::get_ready`] says whether all of it is there.

mod form;
mod gradient;
mod letters;
mod lines;
mod live;
mod reels;
mod seen;
mod shape;

mod still;
mod toned;
mod upright;

use form::Forms;
use gpu_card::Card;
use gradient::Gradients;
use layers::{Blend, Composer, Cut, Form, Ground, Layer, LayerError, Picture, Rim, Share, Window};
use letters::{Letters, Room, Written};
pub use live::{Live, Newest};
use live::{Origin, Sources};
use reels::{Frame, Now, Reels, Which};
use seen::{Onto, Seen, View};
use std::path::Path;
use std::sync::Arc;
pub use still::{Alone, Stills};
use wall_core::{
    Colour, Element, Fit, Flip, LARGEST, Laid, Layout, Lies, Look, MaskBy, Paint, Place, Play,
    Said, Shadow, Shown, Source, Style,
};

/// What the wall is drawn into.
pub use gpu_card::FORMAT;

/// Why an element is not as it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trouble {
    pub element: String,
    pub what: String,
}

/// Work with nothing in it: it takes what was written to the card, and is done when all before it is.
fn nothing(card: &Card) -> Option<wgpu::SubmissionIndex> {
    card.submit(card.device.create_command_encoder(&Default::default()))
}

/// What is needed to draw the wall, kept from one picture to the next.
pub struct Wall {
    card: Card,
    layout: Arc<Layout>,
    /// For each window of the layout, when its panel has no lights everywhere: black over that part.
    dark: Vec<Option<Picture>>,
    composer: Composer,
    reels: Reels,
    letters: Letters,
    gradients: Gradients,
    forms: Forms,
    live: Sources,
    /// As large as the picture of all outputs: in each of them something is put together before it goes
    /// there, the elements of a change, or a layer that others show.
    rooms: Vec<(wgpu::TextureView, Picture)>,
}

/// Each with what it does with what is under it.
type Groups<'a> = Vec<(Blend, Vec<Piece<'a>>)>;

/// What is drawn for an element, or for several that turn into each other.
#[derive(Clone)]
struct Piece<'a> {
    layer: Layer,
    /// Without one it was put together before, and is in each window what it has there.
    laid: Option<&'a Laid>,
}

impl Piece<'_> {
    /// It was put together before.
    fn put(picture: Picture) -> Self {
        let layer = Layer {
            picture,
            ..Default::default()
        };
        Piece { layer, laid: None }
    }
}

impl Wall {
    /// The films and stills lie in `media`, the fonts in `fonts`. What it draws into has the points of the
    /// layout, see [`Layout::points`].
    pub fn new(
        card: &Card,
        layout: &Arc<Layout>,
        media: &Path,
        fonts: &Path,
    ) -> Result<Wall, String> {
        let points = layout.points();
        let composer = Composer::new(&card.device, points, FORMAT);
        Ok(Wall {
            card: card.clone(),
            layout: layout.clone(),
            dark: dark(card, layout)?,
            composer: composer.map_err(|why| why.to_string())?,
            reels: Reels::new(card, media),
            letters: Letters::new(card, fonts),
            gradients: Gradients::new(card),
            forms: Forms::new(card),
            live: Sources::default(),
            rooms: Vec::new(),
        })
    }

    /// With the pictures of other programs. Without them their elements are left out.
    pub fn with(mut self, programs: Box<dyn Live>) -> Wall {
        self.live.programs = Some(programs);
        self
    }

    /// With what comes over the network. Without it its elements are left out.
    pub fn with_network(mut self, network: Box<dyn Live>) -> Wall {
        self.live.network = Some(network);
        self
    }

    /// The stage is another one from now on. What it draws into has to have the points of this one.
    pub fn stand(&mut self, layout: &Arc<Layout>) -> Result<(), String> {
        let points = layout.points();
        if points != self.layout.points() {
            let composer = Composer::new(&self.card.device, points, FORMAT);
            self.composer = composer.map_err(|why| why.to_string())?;
            self.rooms.clear();
        }
        self.dark = dark(&self.card, layout)?;
        self.layout = layout.clone();
        Ok(())
    }

    /// The letters of an element. None when no panel shows it.
    fn written(
        &mut self,
        text: &str,
        style: &Style,
        laid: &Laid,
        seam: f32,
    ) -> Option<Written<'_>> {
        let room = Room::of(&self.layout, laid, style, seam)?;
        Some(self.letters.text(text, style, &room))
    }

    /// Opens the films of these elements and paints their letters, with the words of `said`. True when
    /// all of them can be drawn, or never will be. To be asked again before each picture until then.
    pub fn get_ready<'a>(
        &mut self,
        elements: impl IntoIterator<Item = (&'a Laid, &'a Look)>,
        said: &Said,
    ) -> bool {
        let mut is_ready = |(laid, look): (&Laid, &Look)| {
            let mut is_read = |file: &str, play: Play| {
                let since = None;
                let which = Which { file, play, since };
                let now = self.reels.at(which, points(&self.layout, laid), 0.0);
                now.frame.is_some() || now.trouble.is_some()
            };
            // Both have to begin.
            let has_mask = laid
                .element
                .mask
                .as_ref()
                .is_none_or(|one| is_read(&one.file, Play::default()));
            let text = match &laid.element.source {
                Source::File(file) => return is_read(file, laid.element.play) && has_mask,
                Source::Text(text) => text,
                Source::Words(which) => said.get(*which),
                Source::Live(name) => return self.live.is_ready(Origin::Program, name) && has_mask,
                Source::Ndi(name) => return self.live.is_ready(Origin::Ndi, name) && has_mask,
                Source::Colour(_)
                | Source::Gradient(_)
                | Source::Shape(_)
                | Source::Layer(_)
                | Source::FilmOf(_) => {
                    return has_mask;
                }
            };
            let style = laid.element.style.as_ref();
            let Some(style) = style.and_then(|name| look.styles.get(name)) else {
                return has_mask;
            };
            let written = self.written(text, style, laid, look.seam);
            written.is_none_or(|written| written.is_done) && has_mask
        };
        // All of them have to begin, so this does not stop at the first one.
        let missing = elements.into_iter().filter(|one| !is_ready(*one)).count();
        let is_there = |(frame, trouble): (Option<Frame>, Option<String>)| {
            frame.is_some() || trouble.is_some()
        };
        self.photo().is_none_or(is_there) && missing == 0
    }

    /// The photo of the stage. None when nobody sees it.
    fn photo(&mut self) -> Option<(Option<Frame>, Option<String>)> {
        let size = photo_size(&self.layout)?;
        let which = Which {
            file: &self.layout.backdrop.as_ref()?.file,
            play: Play::default(),
            since: Some(0.0),
        };
        let Now { frame, trouble } = self.reels.at(which, size, 0.0);
        Some((frame, trouble))
    }

    /// What lies under the panels where people look at all of the stage: its photo, and the panels
    /// themselves, dark.
    fn under(&mut self, tell: &mut impl FnMut(String)) -> Vec<(Window, Vec<Layer>)> {
        let Some((frame, trouble)) = self.photo() else {
            return Vec::new();
        };
        trouble.into_iter().for_each(tell);
        let (Some(backdrop), Some(frame)) = (&self.layout.backdrop, frame) else {
            return Vec::new();
        };
        let mut views = Vec::new();
        for (from, to) in self.layout.backdrops() {
            let (place, cut) = fit(Fit::Cover, &backdrop.place.unwrap_or(from), frame.size);
            let photo = Layer {
                share: share(backdrop.brightness),
                ..over(frame.picture.clone(), place, cut)
            };
            let (from, to) = (four(from), four(to));
            views.push((Window { from, to }, vec![photo]));
        }
        let windows = self.layout.windows().into_iter();
        views.extend(windows.filter(|window| window.is_overview).map(|window| {
            let black = over(Picture::colour([0.0; 3]), window.from, Cut::default());
            let (from, to) = (four(window.from), four(window.to));
            (Window { from, to }, vec![black])
        }));
        views
    }

    /// Looks again for the films and fonts that could not be had. To be called when somebody asks for a
    /// scene: what was missing may have been brought since.
    pub fn try_again(&mut self) {
        self.reels.try_again();
        self.letters.try_again();
    }

    /// Brings the pictures of films and of other programs for this moment to the card. To be called as
    /// soon as the picture before is on its way: they are large, and then drawing does not wait for them.
    pub fn look_ahead(&mut self, shown: &[Shown], now: f64) {
        let (mut programs, mut network): (Vec<&str>, Vec<&str>) = Default::default();
        for one in shown {
            let element = &one.laid.element;
            let mask = element.mask.as_ref();
            let mut files = Vec::from_iter(mask.map(|mask| (&mask.file, Play::default())));
            match &element.source {
                Source::File(file) => files.push((file, element.play)),
                Source::Live(name) => programs.push(name),
                Source::Ndi(name) => network.push(name),
                _ => {}
            }
            for (file, play) in files {
                let which = Which {
                    file,
                    play,
                    since: Some(one.since),
                };
                // What is wrong with it is told when it is drawn.
                self.reels.at(which, points(&self.layout, one.laid), now);
            }
        }
        self.live.look(Origin::Program, &programs, now);
        self.live.look(Origin::Ndi, &network, now);
        nothing(&self.card);
    }

    /// To be called when the work that [`Wall::draw`] wrote is with the card. Until it is done, no other
    /// program writes into the pictures in it.
    pub fn sent(&mut self) {
        self.live.sent(&self.card);
    }

    /// Writes the work for one picture into `encoder`. What is not there yet is left out.
    pub fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        to: &wgpu::TextureView,
        shown: &[Shown],
        now: f64,
    ) -> Vec<Trouble> {
        let mut troubles = Vec::new();
        self.gradients.begin();
        self.forms.begin();
        let mut seen = Seen::of(&self.layout, shown);
        let mut rooms = 0;
        let lanes = shown.chunk_by(|one, other| one.layer == other.layer);
        let lanes: Vec<&[Shown]> = lanes.collect();
        let mut drawn: Vec<Groups> = lanes.iter().map(|_| Vec::new()).collect();
        for at in seen::order(&lanes) {
            let lane = lanes[at];
            let its = self.groups(lane, &seen, now, &mut troubles);
            let is_its = |view: &&mut View| Some(view.key) == lane[0].layer;
            for view in seen.views.iter_mut().filter(is_its) {
                let (from, to) = (view.from, view.to);
                let onto = Onto::Part { from, to };
                let pieces = self.flat(encoder, its.clone(), onto, &mut rooms, &mut troubles);
                match self.put(encoder, onto, &pieces, &mut rooms) {
                    Ok(picture) => view.picture = Some(picture),
                    Err(why) => troubles.push(Trouble {
                        element: String::new(),
                        what: why.to_string(),
                    }),
                }
            }
            let lies = lane[0].laid.lies;
            if lies == Lies::Apart && mixes(&its) {
                let onto = Onto::Outputs;
                let pieces = self.flat(encoder, its, onto, &mut rooms, &mut troubles);
                match self.put(encoder, onto, &pieces, &mut rooms) {
                    Ok(picture) => drawn[at] = vec![(Blend::Over, vec![Piece::put(picture)])],
                    Err(why) => troubles.push(Trouble {
                        element: String::new(),
                        what: why.to_string(),
                    }),
                }
            } else if lies != Lies::Aside {
                drawn[at] = its;
            }
        }
        self.letters.forget();
        let groups = drawn.into_iter().flatten().collect();
        let pieces = self.flat(encoder, groups, Onto::Outputs, &mut rooms, &mut troubles);
        let mut views = self.under(&mut |what| {
            troubles.push(Trouble {
                element: "fotka pódia".into(),
                what,
            });
        });
        self.reels.forget();
        views.extend(crate::views(&self.layout, &pieces));
        finish(&self.layout, &self.dark, &mut views);
        self.compose(encoder, to, Ground::Black, &views);
        troubles
    }

    /// What is drawn for the elements of one layer. Those that turn into each other are together, when
    /// they do the same with what is under them.
    fn groups<'a>(
        &mut self,
        shown: &[Shown<'a>],
        seen: &Seen,
        now: f64,
        troubles: &mut Vec<Trouble>,
    ) -> Groups<'a> {
        let mut groups: Groups = Vec::with_capacity(shown.len());
        for one in shown {
            let mut tell = |what| {
                troubles.push(Trouble {
                    element: one.laid.element.name.clone(),
                    what,
                });
            };
            let layer = self.layer(one, seen, now, &mut tell);
            let layer = layer.unwrap_or_else(|why| {
                tell(why);
                None
            });
            // What is not seen yet was only to be looked for.
            let layer = layer.filter(|layer| layer.share != Share::NOTHING);
            let piece = layer.map(|layer| Piece {
                layer,
                laid: Some(one.laid),
            });
            let blend = blend(one.laid.element.blend);
            match groups
                .last_mut()
                .filter(|(its, _)| one.adds && *its == blend)
            {
                Some((_, group)) => group.extend(piece),
                None => groups.push((blend, piece.into_iter().collect())),
            }
        }
        groups
    }

    /// Each group as one piece. What turns into each other is put together first.
    fn flat<'a>(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        groups: Groups<'a>,
        onto: Onto,
        rooms: &mut usize,
        troubles: &mut Vec<Trouble>,
    ) -> Vec<Piece<'a>> {
        let mut pieces = Vec::with_capacity(groups.len());
        for (blend, mut group) in groups {
            // One alone is drawn at once, without a picture of its own.
            if let [_, _, ..] = group[..] {
                for piece in &mut group {
                    piece.layer.blend = Blend::Add;
                }
                match self.put(encoder, onto, &group, rooms) {
                    Ok(picture) => {
                        let mut piece = Piece::put(picture);
                        piece.layer.blend = blend;
                        group = vec![piece];
                    }
                    Err(why) => troubles.push(Trouble {
                        element: String::new(),
                        what: why.to_string(),
                    }),
                }
            }
            pieces.extend(group);
        }
        pieces
    }

    fn compose(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        to: &wgpu::TextureView,
        ground: Ground,
        views: &[(Window, Vec<Layer>)],
    ) {
        let views = views.iter().map(|(window, layers)| (*window, &layers[..]));
        let views: Vec<_> = views.collect();
        self.composer.draw_windows(encoder, to, ground, &views);
    }

    /// Puts these together in the next room, where they are as they will be `onto` something.
    fn put(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        onto: Onto,
        pieces: &[Piece],
        rooms: &mut usize,
    ) -> Result<Picture, LayerError> {
        let size = self.layout.points();
        if *rooms == self.rooms.len() {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING;
            let texture = self.card.target("a room", FORMAT, size, usage);
            let picture = Picture::new(&texture, size, Form::Drawn)?;
            let view = texture.create_view(&Default::default());
            self.rooms.push((view, picture));
        }
        let (view, picture) = self.rooms[*rooms].clone();
        *rooms += 1;
        let views = match onto {
            Onto::Outputs => views(&self.layout, pieces),
            Onto::Part { from, to } => seen::views(&self.layout, from, to, pieces),
        };
        self.compose(encoder, &view, Ground::Nothing, &views);
        Ok(picture)
    }

    /// Nothing when it is not there yet. `tell` gets what is not as it should be, although it is seen.
    fn layer(
        &mut self,
        one: &Shown,
        seen: &Seen,
        now: f64,
        tell: &mut impl FnMut(String),
    ) -> Result<Option<Layer>, String> {
        let (laid, look) = (one.laid, one.look);
        let element = &laid.element;
        let moved = &one.moved;
        let mut shadow = element.paint.shadow;
        let mut part = one.share * element.paint.share;
        let all = moved.place(&laid.place);
        let mask = match &element.mask {
            Some(mask) => match self.mask(mask, one, now, tell) {
                Some(mask) => Some(mask),
                // Without it more would be seen than is meant.
                None => return Ok(None),
            },
            None => None,
        };
        let mut has_letters = false;
        let (picture, mut place, mut cut) = match &element.source {
            Source::File(file) => {
                let which = Which {
                    file,
                    play: element.play,
                    since: Some(one.since),
                };
                let points = points(&self.layout, laid);
                let Now { frame, trouble } = self.reels.at(which, points, now);
                if let Some(what) = trouble {
                    tell(what);
                }
                let Some(Frame { picture, size }) = frame else {
                    return Ok(None);
                };
                let (place, cut) = cropped(element, &all, size);
                (picture, place, cut)
            }
            Source::Text(_) | Source::Words(_) => {
                let text = match &element.source {
                    Source::Text(text) => text,
                    _ => one.text,
                };
                let style = style(element, look)?;
                shadow = shadow.or(style.shadow);
                let Some(written) = self.written(text, style, laid, look.seam) else {
                    return Ok(None);
                };
                if let Some(what) = written.trouble {
                    tell(what.into());
                }
                let Some((picture, place)) = written.picture else {
                    return Ok(None);
                };
                has_letters = true;
                // They were written for where the element is without its moves.
                let place = Place {
                    left: place.left + all.left - laid.place.left,
                    top: place.top + all.top - laid.place.top,
                    ..*place
                };
                (picture.clone(), place, Cut::default())
            }
            Source::Colour(colour) => {
                let picture = Picture::colour(number(*colour));
                (picture, all, Cut::default())
            }
            Source::Gradient(gradient) => {
                let shape = [all.width, all.height];
                let picture = self.gradients.next(moved.gradient(gradient), shape);
                let picture = picture.map_err(|why| why.to_string())?;
                (picture, all, Cut::default())
            }
            Source::Shape(shape) => {
                let size = points(&self.layout, laid);
                let grain = self.layout.grain(laid);
                let picture = self.forms.next(shape, size, grain, chance(now));
                let picture = picture.map_err(|why| why.to_string())?;
                let (place, cut) = cropped(element, &all, size);
                (picture, place, cut)
            }
            Source::Layer(of) => {
                let Some((picture, its)) = seen.picture(&self.layout, of) else {
                    return Ok(None);
                };
                let (place, cut) = cropped(element, &all, its.size);
                (picture, place, its.part(cut))
            }
            // Which film that is stands in the scene that was made for the day.
            Source::FilmOf(name) => return Err(format!("prvok „{name}“ film nemá")),
            Source::Live(name) | Source::Ndi(name) => {
                let from = match &element.source {
                    Source::Ndi(_) => Origin::Ndi,
                    _ => Origin::Program,
                };
                let newest = self.live.newest(from, name);
                if let Some(what) = newest.trouble {
                    tell(what);
                }
                part *= 1.0 - newest.faded;
                let Some(texture) = newest.picture else {
                    return Ok(None);
                };
                let Frame { picture, size } = live::frame(&texture)?;
                let (place, cut) = cropped(element, &all, size);
                (picture, place, cut)
            }
        };
        cut = mirrored(element.flip, cut);
        if has_letters {
            place = across(element.flip, &place, &all);
        }
        let mask = mask.map(|(picture, at, mask)| layers::Mask {
            picture,
            at: mirrored(element.flip, on(&at, &place)),
            by: match mask.by {
                MaskBy::Light => layers::MaskBy::Light,
                MaskBy::Cover => layers::MaskBy::Cover,
            },
            inverted: mask.inverted,
        });
        if has_letters {
            place = turned(&place, &all);
        }
        let place = grown(&place, &all, one.size);
        Ok(Some(Layer {
            picture,
            place: placed(place),
            cut,
            mask,
            blend: blend(element.blend),
            share: share(part),
            look: layers::Look {
                shadow: shadow.map(|one| shade(&moved.shadow(&one))),
                // Nothing of them is at their edges.
                spills: has_letters || element.paint.spills,
                ..painted(&moved.paint(&element.paint), chance(now))
            },
        }))
    }

    /// The picture of a mask, and where all of it lies when nothing is turned. None when it is not there
    /// yet, or never will be.
    fn mask<'a>(
        &mut self,
        mask: &'a wall_core::Mask,
        one: &Shown,
        now: f64,
        tell: &mut impl FnMut(String),
    ) -> Option<(Picture, Place, &'a wall_core::Mask)> {
        let which = Which {
            file: &mask.file,
            play: Play::default(),
            since: Some(one.since),
        };
        let points = points(&self.layout, one.laid);
        let Now { frame, trouble } = self.reels.at(which, points, now);
        trouble.into_iter().for_each(tell);
        let Frame { picture, size } = frame?;
        let (place, cut) = fit(mask.fit, &one.moved.place(&one.laid.place), size);
        let [width, height] = [
            place.width / (cut.right - cut.left),
            place.height / (cut.bottom - cut.top),
        ];
        let all = Place {
            left: place.left - cut.left * width,
            top: place.top - cut.top * height,
            width,
            height,
            turn: 0.0,
        };
        Some((picture, all, mask))
    }
}

/// Where the sides of a place are on another one, in parts of that one.
fn on(place: &Place, other: &Place) -> Cut {
    let across = |x: f32| (x - other.left) / other.width;
    let down = |y: f32| (y - other.top) / other.height;
    Cut {
        left: across(place.left),
        top: down(place.top),
        right: across(place.left + place.width),
        bottom: down(place.top + place.height),
    }
}

/// The same part of a picture as in a mirror.
fn mirrored(flip: Flip, cut: Cut) -> Cut {
    let (left, right) = match flip.across() {
        true => (cut.right, cut.left),
        false => (cut.left, cut.right),
    };
    let (top, bottom) = match flip.down() {
        true => (cut.bottom, cut.top),
        false => (cut.top, cut.bottom),
    };
    Cut {
        left,
        top,
        right,
        bottom,
    }
}

/// Where letters lie when all of their place is seen as in a mirror.
fn across(flip: Flip, letters: &Place, place: &Place) -> Place {
    let [x, y] = middle(place).map(|middle| 2.0 * middle);
    Place {
        left: match flip.across() {
            true => x - letters.left - letters.width,
            false => letters.left,
        },
        top: match flip.down() {
            true => y - letters.top - letters.height,
            false => letters.top,
        },
        ..*letters
    }
}

fn blend(blend: wall_core::Blend) -> Blend {
    match blend {
        wall_core::Blend::Over => Blend::Over,
        wall_core::Blend::Add => Blend::Add,
        wall_core::Blend::Screen => Blend::Screen,
        wall_core::Blend::Lighten => Blend::Lighten,
        wall_core::Blend::Multiply => Blend::Multiply,
        wall_core::Blend::Overlay => Blend::Overlay,
        wall_core::Blend::SoftLight => Blend::SoftLight,
        wall_core::Blend::Dodge => Blend::Dodge,
        wall_core::Blend::Burn => Blend::Burn,
        wall_core::Blend::Difference => Blend::Difference,
    }
}

/// So many points all of the picture of an element would have on the panels.
fn points(layout: &Layout, laid: &Laid) -> [f32; 2] {
    let grain = layout.grain(laid);
    let [across, down] = rest(laid.element.crop);
    [laid.place.width / across, laid.place.height / down].map(|side| side * grain)
}

/// The picture of all outputs.
fn all(layout: &Layout) -> Place {
    let [width, height] = layout.points().map(|side| side as f32);
    Place::from([0.0, 0.0, width, height])
}

/// Whether something of a layer does more with what is under it than lie over it. Only then it matters what
/// that is, and the layer needs a picture of its own.
fn mixes(groups: &Groups) -> bool {
    groups.iter().any(|(blend, _)| *blend != Blend::Over)
}

/// What is seen in each window, from back to front. Several windows after each other go to the same
/// place when some of it is laid on the stage and some in the map of films.
fn views(layout: &Layout, pieces: &[Piece]) -> Vec<(Window, Vec<Layer>)> {
    let mut views: Vec<(Window, Vec<Layer>)> = Vec::new();
    let all = all(layout);
    for window in layout.windows() {
        let first = views.len();
        for piece in pieces {
            let layer = &piece.layer;
            let (from, layer) = match piece.laid {
                Some(laid) if !laid.on.is_empty() && !laid.on.contains(&window.panel.name) => {
                    continue;
                }
                Some(laid) => {
                    let (from, panel) = match laid.is_mapped {
                        true => (window.map, window.panel.mapped()),
                        false => (window.from, window.panel.place),
                    };
                    (from, upright::layer(layer.clone(), &panel, window.turn))
                }
                // It is there already as it is in this window.
                None => {
                    let cut = on(&window.to, &all);
                    let from = window.from;
                    let layer = Layer {
                        place: placed(from),
                        cut,
                        ..layer.clone()
                    };
                    (from, layer)
                }
            };
            match views[first..].last_mut() {
                Some((view, layers)) if view.from == four(from) => layers.push(layer),
                _ => {
                    let view = Window {
                        from: four(from),
                        to: four(window.to),
                    };
                    views.push((view, vec![layer]));
                }
            }
        }
    }
    views
}

/// Makes of the pictures what the panels get: with their own colours, and black where they have no lights.
fn finish(layout: &Layout, dark: &[Option<Picture>], views: &mut Vec<(Window, Vec<Layer>)>) {
    for (window, dark) in layout.windows().into_iter().zip(dark) {
        let place = &window.panel.place;
        let dark = dark
            .iter()
            .map(|dark| over(dark.clone(), *place, Cut::default()));
        let [panel, output] = window.tones;
        let steps = wall_core::steps(panel, output);
        let toned = steps.iter().flat_map(toned::layers).map(|layer| Layer {
            place: placed(*place),
            ..layer
        });
        // A panel that is made lighter has still no light where there is none.
        let layers = toned.chain(dark);
        let layers = layers.map(|one| upright::layer(one, place, window.turn));
        let layers: Vec<Layer> = layers.collect();
        if !layers.is_empty() {
            let view = Window {
                from: four(window.from),
                to: four(window.to),
            };
            views.push((view, layers));
        }
    }
}

/// So many points all of a panel would have, as fine as it is in this window. Never more than a picture of
/// the card can have.
fn fine(window: &wall_core::Window) -> [u32; 2] {
    let (to, from) = (window.to, window.from);
    let scale = [to.width / from.width, to.height / from.height];
    let scale = window.turn.sides(scale);
    let all = window.panel.place;
    let size = [all.width * scale[0], all.height * scale[1]];
    size.map(|side| side.round().clamp(1.0, LARGEST as f32) as u32)
}

/// The black pictures for the windows of a layout.
fn dark(card: &Card, layout: &Layout) -> Result<Vec<Option<Picture>>, String> {
    let windows = layout.windows().into_iter();
    let dark = windows.map(|window| {
        if window.panel.shape.is_empty() {
            return Ok(None);
        }
        let size = fine(&window);
        let rgba = shape::dark(&window.panel.shape, size);
        let usage = wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST);
        let texture = card.target("the shape of a panel", FORMAT, size, usage);
        write(card, &texture, size, &rgba);
        let picture = Picture::new(&texture, size, Form::Multiplied);
        picture.map(Some).map_err(|why| why.to_string())
    });
    dark.collect()
}

/// All points of a picture come to the card before what is drawn next.
fn write(card: &Card, texture: &wgpu::Texture, [width, _]: [u32; 2], rgba: &[u8]) {
    let rows = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(width * 4),
        rows_per_image: None,
    };
    let all = texture.size();
    card.queue
        .write_texture(texture.as_image_copy(), rgba, rows, all);
}

fn four(place: Place) -> [f32; 4] {
    [place.left, place.top, place.width, place.height]
}

fn placed(place: Place) -> layers::Place {
    layers::Place {
        left: place.left,
        top: place.top,
        width: place.width,
        height: place.height,
        turn: place.turn,
    }
}

/// A part of a picture as it is, over what is there.
fn over(picture: Picture, place: Place, cut: Cut) -> Layer {
    Layer {
        picture,
        place: placed(place),
        cut,
        ..Default::default()
    }
}

fn style<'a>(element: &Element, look: &'a Look) -> Result<&'a Style, String> {
    let name = element.style.as_deref().unwrap_or_default();
    let style = look.styles.get(name);
    style.ok_or_else(|| format!("štýl písma „{name}“ vo vzhľade nie je"))
}

/// Another number for each picture.
fn chance(now: f64) -> u32 {
    (now * 1000.0) as u64 as u32
}

fn shade(shadow: &Shadow) -> layers::Shadow {
    layers::Shadow {
        right: shadow.right,
        down: shadow.down,
        blur: shadow.blur,
        colour: number(shadow.colour),
        share: share(shadow.share),
    }
}

/// Without its first shadow, which can be that of its letters.
fn painted(paint: &Paint, seed: u32) -> layers::Look {
    let palette: Vec<_> = paint.palette.iter().copied().map(number).collect();
    layers::Look {
        hue: paint.hue,
        vivid: paint.vivid,
        vibrance: paint.vibrance,
        invert: paint.invert,
        brightness: paint.brightness,
        contrast: paint.contrast,
        saturation: paint.saturation,
        tint: paint.tint.map(number),
        // One of another length is never in a scene.
        palette: layers::Palette::new(&palette).ok(),
        coarse: paint.coarse.map(|coarse| layers::Coarse {
            across: coarse.across,
            down: coarse.down,
            step: coarse.step,
            width: coarse.width,
        }),
        blur: paint.blur,
        soft: paint.soft,
        clear: paint.clear.map(|clear| layers::Clear {
            from: clear.from,
            to: clear.to,
        }),
        bloom: paint.bloom.map(|bloom| layers::Bloom {
            from: bloom.from,
            knee: 0.0,
            blur: bloom.blur,
            share: bloom.share,
        }),
        scatter: paint.grain.map(|grain| layers::Scatter {
            across: grain.across,
            down: grain.down,
            grey: [grain.grey, 2.0 * grain.grey],
            light: [1.0 + grain.light, 1.0 + 2.0 * grain.light],
            seed,
        }),
        // As Radar of Arena has it, measured there.
        sweep: paint.sweep.map(|sweep| layers::Sweep {
            angle: sweep.at,
            power: 30.0 * (1.0 - sweep.trail).max(0.01),
            least: sweep.least,
            middle: sweep.around,
        }),
        vignette: paint.vignette.map(|dark| layers::Vignette {
            rim: match dark.corners > 0.0 {
                true => Rim::Corners {
                    power: dark.corners,
                    less: 1.0 - dark.to,
                    steep: 1.0 / (dark.to - dark.from).max(1e-3),
                },
                false => Rim::Oval {
                    from: dark.from,
                    to: dark.to,
                },
            },
            at: {
                let [left, top, right, bottom] = dark.at;
                Cut {
                    left,
                    top,
                    right,
                    bottom,
                }
            },
            share: dark.share,
            clears: dark.clears,
        }),
        second_shadow: paint.second_shadow.as_ref().map(shade),
        ..Default::default()
    }
}

fn number(Colour(colour): Colour) -> [f32; 3] {
    colour.map(|number| f32::from(number) / 255.0)
}

fn share(part: f32) -> Share {
    const ALL: f32 = 65536.0;
    Share::of((part.max(0.0) * ALL).round() as u64, ALL as u64)
}

/// What is left of each side when it is cropped.
fn rest([left, top, right, bottom]: [f32; 4]) -> [f32; 2] {
    [1.0 - left - right, 1.0 - top - bottom]
}

/// As [`fit`], of what is left of the picture of an element.
fn cropped(element: &Element, place: &Place, [width, height]: [f32; 2]) -> (Place, Cut) {
    let [left, top, ..] = element.crop;
    let [across, down] = rest(element.crop);
    let (place, cut) = fit(element.fit, place, [width * across, height * down]);
    let cut = Cut {
        left: left + cut.left * across,
        top: top + cut.top * down,
        right: left + cut.right * across,
        bottom: top + cut.bottom * down,
    };
    (place, cut)
}

/// Where a picture of this size lies, and the part of it that is seen.
fn fit(fit: Fit, place: &Place, [width, height]: [f32; 2]) -> (Place, Cut) {
    let scales = [place.width / width, place.height / height];
    match fit {
        Fit::Cover => {
            let scale = scales[0].max(scales[1]);
            // The part that is too much on each side, of the whole side.
            let [across, down] = scales.map(|side| (1.0 - side / scale) / 2.0);
            let cut = Cut {
                left: across,
                top: down,
                right: 1.0 - across,
                bottom: 1.0 - down,
            };
            (*place, cut)
        }
        Fit::Whole => {
            let scale = scales[0].min(scales[1]);
            let (width, height) = (width * scale, height * scale);
            let place = Place {
                left: place.left + (place.width - width) / 2.0,
                top: place.top + (place.height - height) / 2.0,
                width,
                height,
                turn: place.turn,
            };
            (place, Cut::default())
        }
        Fit::Stretch => (*place, Cut::default()),
    }
}

fn middle(place: &Place) -> [f32; 2] {
    [
        place.left + place.width / 2.0,
        place.top + place.height / 2.0,
    ]
}

/// So many times as large, away from the middle of the whole place.
fn grown(part: &Place, whole: &Place, size: f32) -> Place {
    let [x, y] = middle(whole);
    Place {
        left: x + (part.left - x) * size,
        top: y + (part.top - y) * size,
        width: part.width * size,
        height: part.height * size,
        turn: part.turn,
    }
}

/// Letters turn around the middle of their box, not around their own.
fn turned(letters: &Place, place: &Place) -> Place {
    let (own, [x, y]) = (middle(letters), middle(place));
    let (right, down) = (own[0] - x, own[1] - y);
    let (sin, cos) = place.turn.to_radians().sin_cos();
    Place {
        left: letters.left - right + right * cos - down * sin,
        top: letters.top - down + right * sin + down * cos,
        turn: place.turn,
        ..*letters
    }
}

/// So many points the photo of the stage has where it is seen largest. None when nobody sees it.
fn photo_size(layout: &Layout) -> Option<[f32; 2]> {
    let all = layout.backdrops().into_iter();
    let scale = all
        .map(|(from, to)| to.width / from.width)
        .reduce(f32::max)?;
    let [width, height] = match layout.backdrop.as_ref()?.place {
        Some(place) => [place.width, place.height],
        None => layout.size,
    };
    Some([width * scale, height * scale])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place([left, top, width, height]: [f32; 4], turn: f32) -> Place {
        Place {
            left,
            top,
            width,
            height,
            turn,
        }
    }

    fn near<const N: usize>(found: [f32; N], wanted: [f32; N]) {
        let same = found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.001);
        assert!(same, "{found:?} and not {wanted:?}");
    }

    /// A white element that every panel shows.
    fn white(four: [f32; 4], is_mapped: bool) -> Laid {
        let (place, white) = (Place::from(four), Source::Colour(Colour([255; 3])));
        Laid {
            element: Element::new("biela", white, place),
            of: "biela".into(),
            place,
            is_mapped,
            on: Vec::new(),
            lies: Lies::Open,
        }
    }

    fn piece(laid: &Laid) -> Piece<'_> {
        let layer = over(Picture::colour([1.0; 3]), laid.place, Cut::default());
        Piece {
            layer,
            laid: Some(laid),
        }
    }

    #[test]
    fn what_fills_its_place_loses_more_of_what_is_left_of_it() {
        let mut element = white([0.0; 4], false).element;
        element.crop = [0.1, 0.2, 0.3, 0.3];
        // 60x50 points are left, and for a place of this shape 60x30 or 20x50 of them.
        for (place, sides) in [
            ([0.0, 0.0, 200.0, 100.0], [0.1, 0.3, 0.7, 0.6]),
            ([0.0, 0.0, 40.0, 100.0], [0.3, 0.2, 0.5, 0.7]),
        ] {
            let place = Place::from(place);
            let (lies, cut) = cropped(&element, &place, [100.0, 100.0]);
            assert_eq!(lies, place);
            near([cut.left, cut.top, cut.right, cut.bottom], sides);
        }
    }

    #[test]
    fn a_photo_has_the_points_of_the_largest_output_that_people_look_at() {
        let mut layout = Layout::plain([2000.0, 500.0]);
        let output = |name: &str, size| wall_core::Output {
            name: name.into(),
            size,
            overview: true,
            tone: Default::default(),
        };
        layout.outputs = vec![output("malý", [400, 100]), output("veľký", [1000, 250])];
        assert_eq!(photo_size(&layout), None);
        layout.backdrop = Some(wall_core::Backdrop {
            file: "podium.jpg".into(),
            place: None,
            brightness: 1.0,
        });
        assert_eq!(photo_size(&layout), Some([1000.0, 250.0]));
        layout.backdrop.as_mut().unwrap().place = Some(Place::from([0.0, 0.0, 3000.0, 1200.0]));
        assert_eq!(photo_size(&layout), Some([1500.0, 600.0]));
    }

    #[test]
    fn a_film_has_the_points_of_the_finest_panel_that_shows_it() {
        let mut layout = Layout::default();
        layout.panels[1].to[0].at = Place::from([0.0, 0.0, 2580.0, 1080.0]);
        let mut laid = white([900.0, 0.0, 400.0, 100.0], false);
        assert_eq!(points(&layout, &laid), [1200.0, 300.0]);
        // What is cut off of it is not seen, but it is in the film.
        laid.element.crop = [0.25, 0.5, 0.25, 0.0];
        assert_eq!(points(&layout, &laid), [2400.0, 600.0]);
    }

    /// Each window costs the card work of its own.
    #[test]
    fn layers_of_one_panel_share_a_window_as_long_as_they_lie_on_the_same() {
        let mut layout = Layout::default();
        layout.panels[0].map = Some(Place::from([10.0, 20.0, 430.0, 180.0]));
        let left = [0.0, 0.0, 200.0, 360.0];
        let all = [false, false, true, false].map(|is_mapped| white(left, is_mapped));
        let views = views(&layout, &all.each_ref().map(piece));
        let stage = [0.0, 860.0, 1720.0].map(|left| [left, 0.0, 860.0, 360.0]);
        let found: Vec<_> = views
            .iter()
            .map(|(window, layers)| (window.from, window.to, layers.len()))
            .collect();
        assert_eq!(
            found,
            [
                (stage[0], stage[0], 2),
                ([10.0, 20.0, 430.0, 180.0], stage[0], 1),
                (stage[0], stage[0], 1),
                // Without a map it is the same as the stage.
                (stage[1], stage[1], 4),
                (stage[2], stage[2], 4),
            ]
        );
        // And each layer stays where it was, to the bit.
        let lie = |layer: &Layer| layer.place == placed(Place::from(left));
        assert!(views.iter().all(|(_, layers)| layers.iter().all(lie)));
    }

    #[test]
    fn only_a_panel_that_is_to_be_darker_gets_something_black_over_it() {
        let mut layout = Layout::default();
        let mut views = Vec::new();
        finish(&layout, &[const { None }; 3], &mut views);
        assert!(views.is_empty());
        layout.panels[1].tone.brightness = 0.75;
        finish(&layout, &[const { None }; 3], &mut views);
        let [(window, layers)] = &views[..] else {
            panic!("{} windows", views.len())
        };
        assert_eq!(window.from, [860.0, 0.0, 860.0, 360.0]);
        assert_eq!(layers.len(), 1);
        assert!(layers[0].share == share(0.25));
    }

    #[test]
    fn a_shape_is_as_fine_as_its_panel_is_in_the_output() {
        let mut layout = Layout::default();
        let size = |layout: &Layout| fine(&layout.windows()[0]);
        layout.panels[0].place = Place::from([50.0, 40.0, 200.0, 100.0]);
        // Three times as fine across and twice down, and a part of it is beside the output.
        layout.panels[0].to[0].at = Place::from([-30.0, -20.0, 600.0, 200.0]);
        assert_eq!(size(&layout), [600, 200]);
        // It hangs on its side, so across it is fine as the output is down.
        layout.panels[0].to[0].turn = wall_core::Turn::new(90.0).unwrap();
        assert_eq!(size(&layout), [200, 600]);
        layout.panels[0].to[0].at = Place::from([0.0, 0.0, 9000.0, 300.0]);
        assert_eq!(size(&layout), [300, LARGEST]);
    }

    #[test]
    fn a_picture_loses_as_much_on_both_sides() {
        let at = place([100.0, 50.0, 300.0, 200.0], 5.0);
        for (size, wanted) in [
            ([200.0, 100.0], [0.125, 0.0, 0.875, 1.0]),
            ([100.0, 100.0], [0.0, 1.0 / 6.0, 1.0, 5.0 / 6.0]),
        ] {
            let (to, cut) = fit(Fit::Cover, &at, size);
            near([cut.left, cut.top, cut.right, cut.bottom], wanted);
            near(
                [to.left, to.top, to.width, to.height],
                [100.0, 50.0, 300.0, 200.0],
            );
        }
    }

    #[test]
    fn a_whole_picture_is_in_the_middle_of_its_place() {
        let at = place([100.0, 50.0, 300.0, 200.0], 5.0);
        for (size, wanted) in [
            ([200.0, 100.0], [100.0, 75.0, 300.0, 150.0]),
            ([100.0, 100.0], [150.0, 50.0, 200.0, 200.0]),
        ] {
            let (to, cut) = fit(Fit::Whole, &at, size);
            near([to.left, to.top, to.width, to.height], wanted);
            near(
                [cut.left, cut.top, cut.right, cut.bottom],
                [0.0, 0.0, 1.0, 1.0],
            );
            assert_eq!(to.turn, 5.0);
        }
    }

    #[test]
    fn letters_go_around_the_middle_of_the_box() {
        let letters = place([10.0, 20.0, 40.0, 10.0], 0.0);
        // Their middle is 70 to the left of its middle and 105 above it.
        let to = turned(&letters, &place([0.0, 100.0, 200.0, 60.0], 30.0));
        near(
            [to.left, to.top, to.width, to.height],
            [71.878, -0.933, 40.0, 10.0],
        );
        assert_eq!(to.turn, 30.0);
    }

    #[test]
    fn a_layer_needs_a_picture_of_its_own_only_when_something_mixes() {
        let over = || (Blend::Over, Vec::new());
        assert!(!mixes(&vec![]));
        assert!(!mixes(&vec![over(), over()]));
        assert!(mixes(&vec![over(), (Blend::Add, Vec::new())]));
    }
}
