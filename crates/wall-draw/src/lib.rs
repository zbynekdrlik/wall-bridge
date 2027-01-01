//! Draws what is on the wall at a moment.
//!
//! Whoever draws waits for nobody: films are read and letters are painted on threads of their own.
//! Before a scene comes, [`Wall::get_ready`] says whether all of it is there.

mod letters;
mod lines;
mod live;
mod reels;
mod still;

use gpu_card::Card;
use layers::{Blend, Composer, Cut, Form, Ground, Layer, LayerError, Picture, Share};
use letters::Letters;
use live::Sources;
pub use live::{Live, Newest};
use reels::{Frame, Now, Reels, Which};
use std::path::Path;
pub use still::Stills;
use wall_core::{
    CANVAS, Colour, Element, Fit, Look, Paint, Place, Said, Shadow, Shown, Source, Style,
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
    composer: Composer,
    reels: Reels,
    letters: Letters,
    live: Sources,
    /// In which the elements of one change are put together, one for each change at the same time.
    changes: Vec<(wgpu::TextureView, Picture)>,
}

impl Wall {
    /// The films and stills lie in `media`, the fonts in `fonts`.
    pub fn new(card: &Card, media: &Path, fonts: &Path) -> Result<Wall, String> {
        let size = CANVAS.map(|side| side as u32);
        let composer = Composer::new(&card.device, size, FORMAT).map_err(|why| why.to_string())?;
        Ok(Wall {
            card: card.clone(),
            composer,
            reels: Reels::new(card, media),
            letters: Letters::new(card, fonts),
            live: Sources::default(),
            changes: Vec::new(),
        })
    }

    /// With the pictures of other programs. Without them their elements are left out.
    pub fn with(mut self, live: Box<dyn Live>) -> Wall {
        self.live.live = Some(live);
        self
    }

    /// Opens the films of these elements and paints their letters, with the words of `said`. True when
    /// all of them can be drawn, or never will be. To be asked again before each picture until then.
    pub fn get_ready<'a>(
        &mut self,
        elements: impl IntoIterator<Item = (&'a Element, &'a Look)>,
        said: &Said,
    ) -> bool {
        let mut is_written = |element: &Element, look: &Look, text: &str| {
            let style = element.style.as_ref();
            let style = style.and_then(|name| look.styles.get(name));
            style.is_none_or(|style| {
                let written = self.letters.text(text, style, &element.place, look.seam);
                written.is_done
            })
        };
        let mut is_ready = |(element, look): (&Element, &Look)| match &element.source {
            Source::File(file) => {
                let which = Which { file, since: None };
                let now = self.reels.at(which, &element.place, 0.0);
                now.frame.is_some() || now.trouble.is_some()
            }
            Source::Text(text) => is_written(element, look, text),
            Source::Words(which) => is_written(element, look, said.get(*which)),
            Source::Colour(_) | Source::Live(_) | Source::FilmOf(_) => true,
        };
        // All of them have to begin, so this does not stop at the first one.
        elements.into_iter().filter(|one| !is_ready(*one)).count() == 0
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
        let mut names: Vec<&str> = Vec::new();
        for one in shown {
            match &one.element.source {
                Source::File(file) => {
                    let which = Which {
                        file,
                        since: Some(one.since),
                    };
                    // What is wrong with it is told when it is drawn.
                    self.reels.at(which, &one.element.place, now);
                }
                Source::Live(name) => names.push(name),
                _ => {}
            }
        }
        if let Some(live) = &mut self.live.live {
            live.look(&names, now);
        }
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
        // Those that turn into each other are together.
        let mut groups: Vec<Vec<Layer>> = Vec::with_capacity(shown.len());
        for one in shown {
            let mut tell = |what| {
                troubles.push(Trouble {
                    element: one.element.name.clone(),
                    what,
                });
            };
            let layer = self.layer(one, now, &mut tell);
            let layer = layer.unwrap_or_else(|why| {
                tell(why);
                None
            });
            // What is not seen yet was only to be looked for.
            let layer = layer.filter(|layer| layer.share != Share::NOTHING);
            match groups.last_mut().filter(|_| one.adds) {
                Some(group) => group.extend(layer),
                None => groups.push(layer.into_iter().collect()),
            }
        }
        self.reels.forget();
        self.letters.forget();

        let mut layers = Vec::with_capacity(groups.len());
        let mut changes = 0;
        for mut group in groups {
            // One alone is drawn at once, without a picture of its own.
            if let [_, _, ..] = group[..] {
                group.iter_mut().for_each(|layer| layer.blend = Blend::Add);
                match self.change(encoder, changes, &group) {
                    Ok(layer) => {
                        group = vec![layer];
                        changes += 1;
                    }
                    Err(why) => troubles.push(Trouble {
                        element: String::new(),
                        what: why.to_string(),
                    }),
                }
            }
            layers.extend(group);
        }
        self.composer.draw(encoder, to, Ground::Black, &layers);
        troubles
    }

    /// Puts the elements of a change together into a picture as large as the wall.
    fn change(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        number: usize,
        group: &[Layer],
    ) -> Result<Layer, LayerError> {
        let size = CANVAS.map(|side| side as u32);
        if number == self.changes.len() {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING;
            let texture = self.card.target("a change", FORMAT, size, usage);
            let picture = Picture::new(&texture, size, Form::Multiplied)?;
            let view = texture.create_view(&Default::default());
            self.changes.push((view, picture));
        }
        let (view, picture) = &self.changes[number];
        self.composer.draw(encoder, view, Ground::Nothing, group);
        Ok(Layer {
            picture: picture.clone(),
            place: layers::Place {
                width: CANVAS[0],
                height: CANVAS[1],
                ..Default::default()
            },
            ..Default::default()
        })
    }

    /// Nothing when it is not there yet. `tell` gets what is not as it should be, although it is seen.
    fn layer(
        &mut self,
        one: &Shown,
        now: f64,
        tell: &mut impl FnMut(String),
    ) -> Result<Option<Layer>, String> {
        let (element, look) = (one.element, one.look);
        let mut shadow = element.paint.shadow;
        let mut part = one.share * element.paint.share;
        let (picture, place, cut) = match &element.source {
            Source::File(file) => {
                let which = Which {
                    file,
                    since: Some(one.since),
                };
                let Now { frame, trouble } = self.reels.at(which, &element.place, now);
                if let Some(what) = trouble {
                    tell(what);
                }
                let Some(Frame { picture, size }) = frame else {
                    return Ok(None);
                };
                let (place, cut) = fit(element.fit, &element.place, size);
                (picture, place, cut)
            }
            Source::Text(_) | Source::Words(_) => {
                let text = match &element.source {
                    Source::Text(text) => text,
                    _ => one.text,
                };
                let style = style(element, look)?;
                shadow = shadow.or(style.shadow);
                let written = (self.letters).text(text, style, &element.place, look.seam);
                if let Some(what) = written.trouble {
                    tell(what.into());
                }
                let Some((picture, place)) = written.picture else {
                    return Ok(None);
                };
                let place = turned(place, &element.place);
                (picture.clone(), place, Cut::default())
            }
            Source::Colour(colour) => {
                let picture = Picture::colour(number(*colour));
                (picture, element.place, Cut::default())
            }
            // Which film that is stands in the scene that was made for the day.
            Source::FilmOf(name) => return Err(format!("prvok „{name}“ film nemá")),
            Source::Live(name) => {
                let newest = self.live.newest(name);
                if let Some(what) = newest.trouble {
                    tell(what);
                }
                part *= 1.0 - newest.faded;
                let Some(texture) = newest.picture else {
                    return Ok(None);
                };
                let Frame { picture, size } = live::frame(&texture)?;
                let (place, cut) = fit(element.fit, &element.place, size);
                (picture, place, cut)
            }
        };
        let place = grown(&place, &element.place, one.size);
        Ok(Some(Layer {
            picture,
            place: layers::Place {
                left: place.left,
                top: place.top,
                width: place.width,
                height: place.height,
                turn: place.turn,
            },
            cut,
            blend: Blend::Over,
            share: share(part),
            look: painted(&element.paint, shadow),
        }))
    }
}

fn style<'a>(element: &Element, look: &'a Look) -> Result<&'a Style, String> {
    let name = element.style.as_deref().unwrap_or_default();
    let style = look.styles.get(name);
    style.ok_or_else(|| format!("štýl písma „{name}“ vo vzhľade nie je"))
}

fn painted(paint: &Paint, shadow: Option<Shadow>) -> layers::Look {
    layers::Look {
        brightness: paint.brightness,
        contrast: paint.contrast,
        saturation: paint.saturation,
        tint: paint.tint.map(number),
        blur: paint.blur,
        soft: paint.soft,
        vignette: paint.vignette.map(|dark| layers::Vignette {
            from: dark.from,
            to: dark.to,
            share: dark.share,
        }),
        shadow: shadow.map(|shadow| layers::Shadow {
            right: shadow.right,
            down: shadow.down,
            blur: shadow.blur,
            colour: number(shadow.colour),
            share: share(shadow.share),
        }),
    }
}

fn number(Colour(colour): Colour) -> [f32; 3] {
    colour.map(|number| f32::from(number) / 255.0)
}

fn share(part: f32) -> Share {
    const ALL: f32 = 65536.0;
    Share::of((part.max(0.0) * ALL).round() as u64, ALL as u64)
}

/// Where a picture of this size lies, and the part of it that is seen. It is never stretched.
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
}
