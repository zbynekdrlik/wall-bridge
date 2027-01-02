//! Letters, painted by the processor on a thread of their own. The first time that a letter of a font
//! is needed it is measured, which takes a while; whoever draws never waits for it.

use crate::lines::{Frame, Heights, Word, set};
use layers::{Form, Picture};
use lettering::{EM, Face, Field, Fonts, MARGIN, Shaped, field};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use wall_core::{Colour, LARGEST, Laid, Layout, Lies, Place, Style};

/// A text that is to be painted.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub text: String,
    pub style: Style,
    pub room: Room,
}

/// Where a text is, and what of that place the panels show.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub place: Place,
    /// The box around the panels: what lies beside it is not for letters.
    pub bounds: Place,
    /// Between the panels, from and to. So far and a little more letters stay away from there.
    pub gaps: Vec<[f32; 2]>,
    pub seam: f32,
    /// So many points are painted for each one of the stage.
    pub grain: f32,
}

impl Room {
    /// None when no panel shows it.
    pub fn of(layout: &Layout, laid: &Laid, style: &Style, seam: f32) -> Option<Room> {
        let (mut bounds, mut gaps) = match laid.lies == Lies::Aside {
            true => {
                let [width, height] = layout.size;
                (Place::from([0.0, 0.0, width, height]), Vec::new())
            }
            false => (layout.bounds(laid)?, layout.gaps(laid)),
        };
        if laid.lies == Lies::Aside || style.firm {
            bounds = bounds.around(&laid.place);
            gaps.clear();
        }
        // A picture of the card cannot be larger.
        let most = LARGEST as f32 / bounds.width.max(bounds.height);
        Some(Room {
            place: laid.place,
            bounds,
            gaps,
            seam,
            grain: layout.grain(laid).min(most),
        })
    }
}

/// A text as a picture. It is only as large as what is seen of the letters.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Painted {
    /// From the corner of the bounds, in points that are painted.
    pub left: f32,
    pub top: f32,
    pub size: [u32; 2],
    /// Multiplied.
    pub rgba: Vec<u8>,
    /// What is not as it should be, although there is a picture.
    pub trouble: Option<String>,
}

/// Where a text is now.
enum State {
    Comes,
    /// Without a picture there is nothing to be seen, as of an empty text.
    Is(Option<(Picture, Place)>, Option<String>),
}

struct Text {
    number: u64,
    job: Job,
    state: State,
    /// Somebody asked for it since the last [`Letters::forget`].
    is_used: bool,
    /// It is painted once more.
    is_again: bool,
}

/// The texts that are on the wall or will be there next.
pub struct Letters {
    card: gpu_card::Card,
    texts: Vec<Text>,
    numbers: u64,
    jobs: Sender<(u64, Job)>,
    done: Receiver<(u64, Painted)>,
}

/// What can be drawn of a text.
pub struct Written<'a> {
    /// `None` while it is painted, and when there is nothing to see.
    pub picture: Option<&'a (Picture, Place)>,
    pub is_done: bool,
    pub trouble: Option<&'a str>,
}

impl Letters {
    pub fn new(card: &gpu_card::Card, fonts: &Path) -> Letters {
        let (jobs, todo) = channel::<(u64, Job)>();
        let (tell, done) = channel();
        let mut painter = Painter::new(fonts);
        let work = move || {
            // It ends with the one who asks.
            for (number, job) in todo {
                if tell.send((number, painter.paint(&job))).is_err() {
                    return;
                }
            }
        };
        // Nobody waits for it, so it has to be told from the thread that asks: it has nothing of the card.
        let thread = std::thread::Builder::new().name("letters".into());
        thread.spawn(work).expect("a thread for the letters");
        Letters {
            card: card.clone(),
            texts: Vec::new(),
            numbers: 0,
            jobs,
            done,
        }
    }

    /// This text; it is painted when nobody asked for it before.
    pub fn text(&mut self, text: &str, style: &Style, room: &Room) -> Written<'_> {
        while let Ok((number, painted)) = self.done.try_recv() {
            let waits = self.texts.iter().position(|text| text.number == number);
            if let Some(index) = waits {
                self.texts[index].state = self.show(painted, &self.texts[index].job.room);
                self.texts[index].is_again = false;
            }
        }
        let is_it = |one: &Text| {
            let job = &one.job;
            job.text == text && job.style == *style && job.room == *room
        };
        let index = self.texts.iter().position(is_it).unwrap_or_else(|| {
            self.numbers += 1;
            let job = Job {
                text: text.into(),
                style: style.clone(),
                room: room.clone(),
            };
            let sent = self.jobs.send((self.numbers, job.clone()));
            self.texts.push(Text {
                number: self.numbers,
                job,
                state: match sent {
                    Ok(()) => State::Comes,
                    Err(_) => State::Is(None, Some("písmo sa prestalo kresliť".into())),
                },
                is_used: true,
                is_again: false,
            });
            self.texts.len() - 1
        });
        let text = &mut self.texts[index];
        text.is_used = true;
        match &text.state {
            State::Comes => Written {
                picture: None,
                is_done: false,
                trouble: None,
            },
            State::Is(picture, trouble) => Written {
                picture: picture.as_ref(),
                is_done: !text.is_again,
                trouble: trouble.as_deref(),
            },
        }
    }

    /// Paints the texts anew that were not as they should be: their font may be there now. Until then
    /// they stay as they are.
    pub fn try_again(&mut self) {
        for text in &mut self.texts {
            if matches!(text.state, State::Is(_, Some(_))) {
                let sent = self.jobs.send((text.number, text.job.clone()));
                // Without a painter they stay so.
                text.is_again = sent.is_ok();
            }
        }
    }

    /// Gives up the texts that nobody asked for since the last time.
    pub fn forget(&mut self) {
        self.texts
            .retain_mut(|text| std::mem::take(&mut text.is_used));
    }

    fn show(&self, painted: Painted, room: &Room) -> State {
        let Painted {
            left,
            top,
            size: [width, height],
            rgba,
            mut trouble,
        } = painted;
        if rgba.is_empty() {
            return State::Is(None, trouble);
        }
        let usage = wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST);
        let texture = (self.card).target("letters", crate::FORMAT, [width, height], usage);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        };
        let (to, size) = (texture.as_image_copy(), texture.size());
        self.card.queue.write_texture(to, &rgba, layout, size);
        let place = Place::from([
            room.bounds.left + left / room.grain,
            room.bounds.top + top / room.grain,
            width as f32 / room.grain,
            height as f32 / room.grain,
        ]);
        let picture = Picture::new(&texture, [width, height], Form::Multiplied);
        let picture = picture.map_err(|why| trouble = Some(why.to_string()));
        State::Is(picture.ok().map(|picture| (picture, place)), trouble)
    }
}

/// A font with the letters that were measured already.
struct Font {
    face: Face,
    heights: Heights,
    fields: HashMap<u32, Option<Field>>,
}

/// Paints texts. It keeps the fonts and their letters.
pub struct Painter {
    folder: PathBuf,
    fonts: HashMap<String, Result<Font, String>>,
}

impl Painter {
    pub fn new(folder: &Path) -> Painter {
        Painter {
            folder: folder.into(),
            fonts: HashMap::new(),
        }
    }

    pub fn paint(&mut self, job: &Job) -> Painted {
        let text = if job.style.capitals {
            job.text.to_uppercase()
        } else {
            job.text.clone()
        };
        let Some(frame) = frame(job).filter(|_| !text.trim().is_empty()) else {
            return Painted::default();
        };
        let mut troubles = Vec::new();
        let Some(font) = self.font(&job.style.font, &mut troubles) else {
            return Painted {
                trouble: Some(troubles.join("; ")),
                ..Default::default()
            };
        };
        let missing = font.face.missing(&text);
        if !missing.is_empty() {
            let missing: String = missing.into_iter().collect();
            troubles.push(format!("písmo {} nemá znaky {missing}", job.style.font));
        }
        let Room { bounds, grain, .. } = job.room;
        let edge = [bounds.width * grain, bounds.height * grain];
        let painted = font.paint(&text, &frame, &job.style, edge);
        let mut painted = painted.unwrap_or_else(|| {
            troubles.push("text sa na svoje miesto nezmestí".into());
            Painted::default()
        });
        if !troubles.is_empty() {
            painted.trouble = Some(troubles.join("; "));
        }
        painted
    }

    /// The font of this name. When it cannot be read any other one: wrong letters are better than none.
    fn font(&mut self, name: &str, troubles: &mut Vec<String>) -> Option<&mut Font> {
        let mut name = name.to_string();
        if let Err(why) = self.open(&name) {
            troubles.push(format!("písmo {name}: {why}"));
            let mut others: Vec<String> = std::fs::read_dir(&self.folder)
                .into_iter()
                .flatten()
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .collect();
            others.sort();
            name = others.into_iter().find(|name| self.open(name).is_ok())?;
        }
        self.fonts.get_mut(&name)?.as_mut().ok()
    }

    /// Reads a font that was not asked for yet, and one that could not be read: it may be there now.
    fn open(&mut self, name: &str) -> Result<(), String> {
        if !matches!(self.fonts.get(name), Some(Ok(_))) {
            let path = crate::reels::inside(&self.folder, name);
            let font = path.and_then(|path| Font::read(&path));
            self.fonts.insert(name.into(), font);
        }
        match &self.fonts[name] {
            Ok(_) => Ok(()),
            Err(why) => Err(why.clone()),
        }
    }
}

/// The part of its bounds that a text has, from their corner and in points that are painted.
fn frame(job: &Job) -> Option<Frame> {
    let Job { style, room, .. } = job;
    let Room {
        place,
        bounds,
        gaps,
        seam,
        grain,
    } = room;
    let side = |from: f32, long: f32, edge: f32, its: f32| {
        let first = (from - edge).max(0.0) * grain;
        [first, (from + long - edge).min(its) * grain]
    };
    let [left, right] = side(place.left, place.width, bounds.left, bounds.width);
    let [top, bottom] = side(place.top, place.height, bounds.top, bounds.height);
    // A text that is turned goes through them in any case.
    let gaps = gaps.iter().filter(|_| place.turn == 0.0);
    let gaps =
        gaps.map(|[from, to]| [from - seam, to + seam].map(|edge| (edge - bounds.left) * grain));
    (left < right && top < bottom).then(|| Frame {
        left,
        top,
        right,
        bottom,
        gaps: gaps.collect(),
        size: style.size * grain,
        line: style.line,
        outline: style.outline.map_or(0.0, |outline| outline.width * grain),
        across: style.across,
        down: style.down,
        firm: style.firm,
    })
}

/// A word with its letters.
struct Shape {
    glyphs: Vec<Shaped>,
    word: Word,
}

impl Font {
    fn read(path: &Path) -> Result<Font, String> {
        let file = std::fs::read(path).map_err(|why| why.to_string())?;
        let fonts = Fonts::new(file).ok_or("toto nie je písmo")?;
        let face = fonts.fallback();
        let [below, above] = face.room();
        Ok(Font {
            heights: Heights {
                capital: face.capital(),
                above,
                below,
                space: face.space(),
            },
            face,
            fields: HashMap::new(),
        })
    }

    /// With so much more room between its letters, in sizes of them.
    fn shape(&mut self, word: &str, spacing: f32) -> Shape {
        let (mut glyphs, mut width) = self.face.shape(word);
        // An accent of its own stays with its letter.
        let (mut last, mut before) = (None, -1.0);
        for glyph in &mut glyphs {
            if last.replace(glyph.at) != Some(glyph.at) {
                before += 1.0;
            }
            glyph.x += before * spacing;
        }
        width += before * spacing;
        let mut ink = None;
        for glyph in &glyphs {
            let face = &self.face;
            let measured = self.fields.entry(glyph.glyph);
            let Some(field) = measured.or_insert_with(|| field(&face.outline(glyph.glyph))) else {
                continue;
            };
            let middle = glyph.x + field.centre[0] / EM;
            let half = (field.width as f32 / 2.0 - MARGIN) / EM;
            let [from, to] = ink.unwrap_or([f32::INFINITY, f32::NEG_INFINITY]);
            ink = Some([from.min(middle - half), to.max(middle + half)]);
        }
        // Nothing is seen of some characters.
        let ink = ink.unwrap_or([0.0, width]);
        Shape {
            glyphs,
            word: Word { width, ink },
        }
    }

    /// `None` when it does not fit, however small the letters are. Nothing is painted beyond the `edge` on
    /// the right and below.
    fn paint(
        &mut self,
        text: &str,
        frame: &Frame,
        style: &Style,
        edge: [f32; 2],
    ) -> Option<Painted> {
        let text = if frame.firm { text } else { text.trim_end() };
        let lines: Vec<Vec<Shape>> = { text.lines() }
            .map(|line| {
                // Between two spaces there is a word without letters.
                let firm = frame.firm.then(|| line.trim_end().split(' '));
                let words = firm.into_iter().flatten();
                let loose = (!frame.firm).then(|| line.split_whitespace());
                let words = words.chain(loose.into_iter().flatten());
                words.map(|word| self.shape(word, style.spacing)).collect()
            })
            .collect();
        let widths = |line: &Vec<Shape>| line.iter().map(|shape| shape.word).collect();
        let heights = Heights {
            // The space is a letter too, with room on both sides of it.
            space: self.heights.space + 2.0 * style.spacing,
            ..self.heights
        };
        let set = set(
            &lines.iter().map(widths).collect::<Vec<_>>(),
            &heights,
            frame,
        )?;
        // One point of a field on the wall.
        let unit = set.size / EM;
        let outline = frame.outline;
        let mut glyphs = Vec::new();
        for (shape, [x, line]) in lines.iter().flatten().zip(&set.words) {
            for glyph in &shape.glyphs {
                let Some(Some(field)) = self.fields.get(&glyph.glyph) else {
                    continue;
                };
                let middle = middle(glyph, field.centre, [*x, *line], set.size);
                let size = [field.width as f32, field.height as f32];
                // The points of the wall on which something of it is seen.
                let half = size.map(|size| (size / 2.0 - MARGIN) * unit + outline);
                let from = [0, 1].map(|side| (middle[side] - half[side]).floor() as usize);
                let to = [0, 1].map(|side| {
                    let to = (middle[side] + half[side]).ceil();
                    to.min(edge[side]) as usize
                });
                let corner = [0, 1].map(|side| middle[side] - size[side] / 2.0 * unit);
                // Nothing of it is seen when it is all beyond an edge.
                if [0, 1]
                    .iter()
                    .all(|side| !(from[*side]..to[*side]).is_empty())
                {
                    glyphs.push((field, from, to, corner));
                }
            }
        }
        let first = |side: usize| glyphs.iter().map(|(_, from, ..)| from[side]).min();
        let last = |side: usize| glyphs.iter().map(|(_, _, to, _)| to[side]).max();
        let (Some(left), Some(top), Some(right), Some(bottom)) =
            (first(0), first(1), last(0), last(1))
        else {
            return Some(Painted::default());
        };
        let [width, height] = [right - left, bottom - top];
        // How deep each point is inside of the nearest letter, in points of the wall.
        let mut depths = vec![f32::NEG_INFINITY; width * height];
        for (field, from, to, corner) in glyphs {
            for y in from[1]..to[1] {
                for x in from[0]..to[0] {
                    let middle = [x as f32 + 0.5, y as f32 + 0.5];
                    let at = [0, 1].map(|side| (middle[side] - corner[side]) / unit);
                    let depth = &mut depths[(y - top) * width + (x - left)];
                    *depth = depth.max(between(field, at) * unit);
                }
            }
        }
        let fill = number(style.colour);
        let edge = style
            .outline
            .map_or([0.0; 3], |outline| number(outline.colour));
        let rgba = depths.iter().flat_map(|depth| {
            let inside = (depth + 0.5).clamp(0.0, 1.0);
            let around = match style.outline {
                Some(_) => (depth + outline + 0.5).clamp(0.0, 1.0) * (1.0 - inside),
                None => 0.0,
            };
            let [red, green, blue] = [0, 1, 2].map(|i| fill[i] * inside + edge[i] * around);
            [red, green, blue, 255.0 * (inside + around)].map(|number| number.round() as u8)
        });
        Some(Painted {
            left: left as f32,
            top: top as f32,
            rgba: rgba.collect(),
            size: [width as u32, height as u32],
            trouble: None,
        })
    }
}

fn number(Colour(colour): Colour) -> [f32; 3] {
    colour.map(f32::from)
}

/// Where the middle of a letter's field lies on the wall, when its word begins at `word`.
fn middle(glyph: &Shaped, centre: [f32; 2], word: [f32; 2], size: f32) -> [f32; 2] {
    let unit = size / EM;
    [
        word[0] + glyph.x * size + centre[0] * unit,
        word[1] - glyph.y * size - centre[1] * unit,
    ]
}

/// The distance to the edge of a letter, between the four points of the field around it.
fn between(field: &Field, at: [f32; 2]) -> f32 {
    let [x, y] = at.map(|at| (at - 0.5).max(0.0));
    let (column, row) = (x as usize, y as usize);
    let point = |right: usize, down: usize| {
        let column = (column + right).min(field.width - 1);
        field.distance[(row + down).min(field.height - 1) * field.width + column]
    };
    let mix = |a: f32, b: f32, part: f32| a + (b - a) * part;
    let [above, below] = [0, 1].map(|down| mix(point(0, down), point(1, down), x.fract()));
    mix(above, below, y.fract())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::{Across, Down, Outline};

    const ANTON: &str = "Anton-Regular.ttf";

    fn fonts() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
    }

    fn style() -> Style {
        Style {
            font: ANTON.into(),
            size: 90.0,
            colour: Colour([255, 200, 0]),
            outline: None,
            shadow: None,
            across: Across::Middle,
            down: Down::Middle,
            line: 1.2,
            spacing: 0.0,
            capitals: false,
            firm: false,
        }
    }

    fn job(text: &str, place: [f32; 4]) -> Job {
        Job {
            text: text.into(),
            style: style(),
            room: room(&Layout::default(), place),
        }
    }

    /// A text that every panel shows.
    fn room(layout: &Layout, place: [f32; 4]) -> Room {
        let (place, colour) = (
            Place::from(place),
            wall_core::Source::Colour(Colour([0; 3])),
        );
        let laid = Laid {
            element: wall_core::Element::new("text", colour, place),
            of: "text".into(),
            place,
            is_mapped: false,
            on: Vec::new(),
            lies: Lies::Open,
        };
        Room::of(layout, &laid, &style(), 12.0).unwrap()
    }

    #[test]
    fn a_text_is_as_fine_as_its_finest_panel_if_the_card_can_have_so_large_a_picture() {
        let mut layout = Layout::default();
        for (times, grain) in [(1.0, 1.0), (3.0, 3.0), (4.0, 8192.0 / 2580.0)] {
            layout.panels[1].to[0].at = Place::from([0.0, 0.0, 860.0 * times, 360.0]);
            assert_eq!(room(&layout, [0.0; 4]).grain, grain, "{times}");
        }
    }

    #[test]
    fn the_frame_of_a_text_is_in_painted_points_from_the_corner_of_its_panels() {
        let mut job = job("A", [140.0, 80.0, 400.0, 300.0]);
        job.style.outline = Some(Outline {
            width: 3.0,
            colour: Colour([0; 3]),
        });
        job.room = Room {
            bounds: Place::from([100.0, 50.0, 1000.0, 200.0]),
            gaps: vec![[300.0, 340.0]],
            seam: 10.0,
            grain: 2.0,
            ..job.room
        };
        let wanted = Frame {
            left: 80.0,
            top: 60.0,
            right: 880.0,
            // The panels end before the place does.
            bottom: 400.0,
            gaps: vec![[380.0, 500.0]],
            size: 180.0,
            line: 1.2,
            outline: 6.0,
            across: Across::Middle,
            down: Down::Middle,
            firm: false,
        };
        assert_eq!(frame(&job), Some(wanted));
    }

    /// The columns and rows of the wall on which something is seen.
    fn seen(painted: &Painted) -> Vec<[f32; 2]> {
        let width = painted.size[0] as usize;
        let points = painted.rgba.as_chunks::<4>().0.iter().enumerate();
        let seen = points.filter(|(_, point)| point[3] > 0);
        seen.map(|(at, _)| {
            [
                painted.left + (at % width) as f32 + 0.5,
                painted.top + (at / width) as f32 + 0.5,
            ]
        })
        .collect()
    }

    /// From the first to the last of them: left, top, right, bottom.
    fn ends(painted: &Painted) -> [f32; 4] {
        let seen = seen(painted);
        let of = |side: usize, pick: fn(f32, f32) -> f32| {
            let along = seen.iter().map(|point| point[side]);
            along.reduce(pick).expect("nothing is seen")
        };
        [
            of(0, f32::min),
            of(1, f32::min),
            of(0, f32::max),
            of(1, f32::max),
        ]
    }

    #[test]
    fn a_text_lies_in_its_box_and_its_words_keep_off_the_edges_of_the_screens() {
        let long = "Dal som sa hľadať tým, čo sa na mňa nepýtali. ".repeat(5);
        let endless = "Najneobhospodarovávateľnejšieho".repeat(5);
        let mut painter = Painter::new(&fonts());
        for text in ["Á", "POKOJ VÁM VŠETKÝM!", &long, &endless] {
            for place in [
                [0.0, 0.0, 2580.0, 360.0],
                [700.5, 20.0, 400.0, 200.0],
                [-300.0, -50.0, 1500.0, 300.0],
                [900.0, 100.0, 300.0, 60.0],
            ] {
                let painted = painter.paint(&job(text, place));
                assert_eq!(painted.trouble, None, "{text} {place:?}");
                let [left, top, right, bottom] = ends(&painted);
                let [from, above] = [place[0].max(0.0), place[1].max(0.0)];
                let inside = left >= from && top >= above - 1.0;
                let inside = inside && right <= place[0] + place[2];
                assert!(
                    inside && bottom <= place[1] + place[3] + 1.0,
                    "{text} {place:?}: {left} {top} {right} {bottom}"
                );
                for [x, _] in seen(&painted) {
                    let near = [860.0, 1720.0].iter().any(|edge| (x - edge).abs() < 11.0);
                    // No screen is wide enough for the long word.
                    assert!(!near || text == endless, "{text} {place:?}: {x}");
                }
            }
        }
    }

    #[test]
    fn letters_have_the_size_and_the_colours_of_the_style() {
        let mut painter = Painter::new(&fonts());
        let mut of = |change: &dyn Fn(&mut Style)| {
            let mut job = job("H", [0.0, 0.0, 800.0, 300.0]);
            change(&mut job.style);
            painter.paint(&job)
        };
        let plain = of(&|_| {});
        let [left, top, right, bottom] = ends(&plain);
        assert!(((left + right) / 2.0 - 400.0).abs() <= 1.0);
        assert!(((top + bottom) / 2.0 - 150.0).abs() <= 1.0);
        // Anton's capitals are 0.86 of the size.
        assert!((bottom - top - 77.0).abs() < 2.5, "{}", bottom - top);
        let large = ends(&of(&|style| style.size = 180.0));
        assert!((large[3] - large[1] - 2.0 * (bottom - top)).abs() < 2.5);
        let full = |painted: &Painted, colour: [u8; 4]| {
            let points = painted.rgba.as_chunks().0.iter();
            points.filter(|point| **point == colour).count()
        };
        let yellow = full(&plain, [255, 200, 0, 255]);
        assert!(yellow > 1000, "{yellow}");

        let outline = Outline {
            width: 6.0,
            colour: Colour([0, 0, 90]),
        };
        let outlined = of(&|style| style.outline = Some(outline));
        // The letters are as large as before, and the outline lies around them.
        assert_eq!(full(&outlined, [255, 200, 0, 255]), yellow);
        assert!(full(&outlined, [0, 0, 90, 255]) > 1000);
        let wide = ends(&outlined);
        for (side, by) in [(0, -6.0), (1, -6.0), (2, 6.0), (3, 6.0)] {
            let all = [left, top, right, bottom];
            assert!((wide[side] - all[side] - by).abs() <= 1.0, "side {side}");
        }
        let capital = painter.paint(&job("h", [0.0, 0.0, 800.0, 300.0]));
        assert_ne!(capital, plain);
        let mut small = job("h", [0.0, 0.0, 800.0, 300.0]);
        small.style.capitals = true;
        assert_eq!(painter.paint(&small), plain);
    }

    #[test]
    fn letters_stand_further_from_each_other_or_nearer() {
        let mut painter = Painter::new(&fonts());
        let mut of = |text: &str, spacing: f32, firm: bool| {
            let mut job = job(text, [0.0, 0.0, 800.0, 300.0]);
            (job.style.spacing, job.style.firm) = (spacing, firm);
            ends(&painter.paint(&job))
        };
        // Each letter and each space but the last one has the room behind it: 9 points at a size of 90.
        for (text, rooms) in [("H", 0.0), ("HHH", 2.0), ("HH H", 3.0), ("E\u{301}E", 1.0)] {
            for spacing in [0.1, -0.05] {
                let [plain, wide] = [0.0, spacing].map(|spacing| of(text, spacing, false));
                let more = (wide[2] - wide[0]) - (plain[2] - plain[0]);
                let wanted = rooms * spacing * 90.0;
                // Both ends are whole points.
                assert!((more - wanted).abs() < 2.0, "{text} {spacing}: {more}");
                let middle = |ends: [f32; 4]| (ends[0] + ends[2]) / 2.0;
                assert!((middle(wide) - middle(plain)).abs() <= 1.0, "{text}");
            }
        }
        // Two spaces beside each other are two letters.
        let [plain, wide] = [0.0, 0.1].map(|spacing| of("H  H", spacing, true));
        let more = (wide[2] - wide[0]) - (plain[2] - plain[0]);
        assert!((more - 27.0).abs() < 2.0, "{more}");
    }

    #[test]
    fn empty_lines_count_only_where_letters_stand_as_they_are_written() {
        let mut painter = Painter::new(&fonts());
        let mut top = |text: &str, down: Down, firm: bool| {
            let mut job = job(text, [0.0, 0.0, 800.0, 300.0]);
            (job.style.size, job.style.down, job.style.firm) = (50.0, down, firm);
            ends(&painter.paint(&job))[1]
        };
        // A line has 60 points.
        for (text, by) in [
            ("H", [0.0, 0.0, 0.0]),
            ("H\n", [0.0, 0.0, 0.0]),
            ("\n\nH", [120.0, 60.0, 0.0]),
            ("H\n\n\n", [0.0, -60.0, -120.0]),
        ] {
            for (down, by) in [Down::Top, Down::Middle, Down::Bottom].into_iter().zip(by) {
                let found = top(text, down, true) - top("H", down, true);
                assert!((found - by).abs() <= 1.0, "{text:?} {down:?}: {found}");
            }
        }
        let same = ["H", "H\n\n\n"].map(|text| top(text, Down::Middle, false));
        assert_eq!(same[0], same[1]);
    }

    #[test]
    fn firm_letters_stand_as_they_are_written_whatever_is_around_them() {
        let mut painter = Painter::new(&fonts());
        let layout = Layout::default();
        let mut of = |text: &str, place: [f32; 4], firm| {
            let style = Style { firm, ..style() };
            let (place, colour) = (
                Place::from(place),
                wall_core::Source::Colour(Colour([0; 3])),
            );
            let laid = Laid {
                element: wall_core::Element::new("text", colour, place),
                of: "text".into(),
                place,
                is_mapped: false,
                on: Vec::new(),
                lies: Lies::Open,
            };
            let room = Room::of(&layout, &laid, &style, 12.0).unwrap();
            let painted = painter.paint(&Job {
                text: text.into(),
                style,
                room: room.clone(),
            });
            (ends(&painted), room)
        };
        let wide = |[left, _, right, _]: [f32; 4]| right - left;
        let box_ = [100.0, 50.0, 600.0, 200.0];
        // Every space counts.
        let [near, far] = ["H H", "H    H"].map(|text| wide(of(text, box_, true).0));
        let [loose, same] = ["H H", "H    H"].map(|text| wide(of(text, box_, false).0));
        assert_eq!(loose, same);
        assert!(
            (near - loose).abs() <= 1.0 && far > near + 30.0,
            "{near} {far}"
        );
        // Also those before the first word, but not those behind the last one.
        let middle = |[left, _, right, _]: [f32; 4]| (left + right) / 2.0;
        let plain = middle(of("H", box_, true).0);
        assert!(middle(of("   H", box_, true).0) > plain + 10.0);
        assert_eq!(middle(of("H   ", box_, true).0), plain);
        // They go over the edge between two screens, where the others go beside it.
        let over = [760.0, 50.0, 200.0, 200.0];
        let (its, room) = of("HH", over, true);
        assert!(its[0] < 850.0 && its[2] > 870.0, "{its:?}");
        assert!(room.gaps.is_empty());
        let (its, _) = of("HH", over, false);
        assert!(its[0] > 860.0 || its[2] < 860.0, "{its:?}");
        // And beyond the panels: what is there is painted for a place that goes on.
        let (its, room) = of("H", [-400.0, -300.0, 420.0, 400.0], true);
        assert_eq!(room.bounds, Place::from([-400.0, -300.0, 2980.0, 660.0]));
        let middle = [its[0] + its[2], its[1] + its[3]].map(|both| both / 2.0);
        assert!((middle[0] - 210.0).abs() <= 1.0 && (middle[1] - 200.0).abs() <= 1.0);
        // A letter above the upper edge is not painted, and the one below it is.
        let lines = of("H\nH\nH", [0.0, 0.0, 400.0, 30.0], true).0;
        assert!(lines[1] < 1.0 && lines[3] > 100.0, "{lines:?}");
    }

    #[test]
    fn a_distance_lies_between_those_of_the_four_points_around_it() {
        let field = Field {
            width: 3,
            height: 2,
            centre: [0.0; 2],
            distance: vec![0.0, 2.0, 4.0, 10.0, 12.0, 20.0],
        };
        for (at, distance) in [
            // The middle of a point is half a point from its edge.
            ([0.5, 0.5], 0.0),
            ([1.5, 1.5], 12.0),
            ([1.0, 0.5], 1.0),
            ([0.5, 0.75], 2.5),
            ([2.25, 1.0], 10.75),
            // Beside the field there is what is at its edge.
            ([-9.0, -9.0], 0.0),
            ([2.5, 1.5], 20.0),
            ([99.0, 99.0], 20.0),
        ] {
            assert_eq!(between(&field, at), distance, "{at:?}");
        }
    }

    #[test]
    fn a_text_without_words_and_one_beside_the_wall_are_nothing() {
        let mut painter = Painter::new(&fonts());
        for job in [
            job("", [0.0, 0.0, 800.0, 300.0]),
            job(" \n ", [0.0, 0.0, 800.0, 300.0]),
            job("A", [2600.0, 0.0, 800.0, 300.0]),
            // Only its edge is there.
            job("A", [2580.0, 0.0, 800.0, 300.0]),
            job("A", [0.0, 360.0, 800.0, 300.0]),
        ] {
            assert_eq!(painter.paint(&job), Painted::default());
        }
    }

    #[test]
    fn what_is_wrong_is_told_and_another_font_is_taken() {
        let mut painter = Painter::new(&fonts());
        let good = painter.paint(&job("A", [0.0, 0.0, 800.0, 300.0]));
        for (font, why) in [("Nie.ttf", "Nie.ttf"), ("Anton-OFL.txt", "nie je písmo")] {
            let mut other = job("A", [0.0, 0.0, 800.0, 300.0]);
            other.style.font = font.into();
            let painted = painter.paint(&other);
            let trouble = painted.trouble.clone().unwrap();
            assert!(trouble.contains(why) && trouble.contains(font), "{trouble}");
            assert_eq!(painted.rgba, good.rgba);
        }
        let none = Painter::new(Path::new("nowhere")).paint(&job("A", [0.0, 0.0, 800.0, 300.0]));
        assert!(none.rgba.is_empty() && none.trouble.is_some());

        let strange = painter.paint(&job("A漢", [0.0, 0.0, 800.0, 300.0]));
        assert!(strange.trouble.unwrap().contains("nemá znaky 漢"));
        let full = painter.paint(&job(&"slovo ".repeat(300), [0.0, 0.0, 100.0, 30.0]));
        assert!(full.trouble.unwrap().contains("nezmestí"));
    }

    /// How much of a point is covered by a rectangle with soft edges, which is so far away.
    fn covered(depth: f32) -> f32 {
        (depth + 0.5).clamp(0.0, 1.0)
    }

    #[test]
    fn every_point_of_a_letter_is_as_deep_as_it_should_be() {
        // Anton's "I" is a rectangle, here in parts of the size.
        let [from, to, height] = [0.030273438, 0.19628906, 0.859375];
        let size = 240.0;
        for (width, from_left, seen) in [(0.0, 56.0, [42, 207]), (6.0, 50.0, [54, 219])] {
            let mut job = job("I", [50.3, 10.0, 400.0, 340.0]);
            job.style.size = size;
            job.style.across = Across::Left;
            job.style.down = Down::Top;
            job.style.outline = (width > 0.0).then_some(Outline {
                width,
                colour: Colour([0, 0, 200]),
            });
            let painted = Painter::new(&fonts()).paint(&job);
            assert_eq!([painted.left, painted.top], [from_left, 98.0]);
            assert_eq!(painted.size, seen);

            // Above it there is room for the highest accent, the one of "Ů".
            let line = 10.0 + 1.2285156 * size + width;
            let (left, right) = (50.3 + from * size, 50.3 + to * size);
            let top = line - height * size;
            for (at, found) in painted.rgba.as_chunks::<4>().0.iter().enumerate() {
                let x = painted.left + (at % seen[0] as usize) as f32 + 0.5;
                let y = painted.top + (at / seen[0] as usize) as f32 + 0.5;
                let (across, down) = ((x - left).min(right - x), (y - top).min(line - y));
                let depth = if across.min(down) > 0.0 {
                    across.min(down)
                } else {
                    -across.min(0.0).hypot(down.min(0.0))
                };
                let inside = covered(depth);
                let around = match job.style.outline {
                    Some(_) => covered(depth + width) * (1.0 - inside),
                    None => 0.0,
                };
                let wanted = [
                    255.0 * inside,
                    200.0 * inside,
                    200.0 * around,
                    255.0 * (inside + around),
                ];
                // The field knows a corner to a third of its points, and each is 1.25 here.
                let most = 255.0 * 1.25 / 3.0;
                let is_near =
                    (found.iter().zip(wanted)).all(|(a, b)| (f32::from(*a) - b).abs() < most);
                assert!(is_near, "{x} {y}: {found:?} and not {wanted:?}");
            }
        }
    }

    #[test]
    fn a_letter_lies_where_its_word_and_its_font_say() {
        let glyph = Shaped {
            glyph: 1,
            x: 0.5,
            // Above the line, as an accent.
            y: 0.25,
            advance: 0.0,
            at: 0,
        };
        let middle = middle(&glyph, [19.2, 38.4], [1000.0, 300.0], 100.0);
        assert!((middle[0] - 1060.0).abs() < 1e-3 && (middle[1] - 255.0).abs() < 1e-3);
    }

    #[test]
    fn a_character_without_a_shape_changes_nothing() {
        let mut painter = Painter::new(&fonts());
        let place = [0.0, 0.0, 800.0, 300.0];
        // A place where a word may be broken.
        let plain = painter.paint(&job("A", place));
        let with = painter.paint(&job("A\u{200b}", place));
        assert_eq!(with.rgba, plain.rgba);
        assert_eq!(painter.paint(&job("\u{200b}", place)), Painted::default());
    }

    #[test]
    fn texts_that_nobody_asks_for_are_given_up() {
        let card = gpu_card::Card::with(wgpu::Features::empty()).expect("a card");
        let mut letters = Letters::new(&card, &fonts());
        let mut ask = |text: &str| {
            let job = job(text, [0.0, 0.0, 800.0, 300.0]);
            letters.text(text, &job.style, &job.room);
            letters.texts.len()
        };
        assert_eq!([ask("A"), ask("B"), ask("A")], [1, 2, 2]);
        letters.forget();
        let job = job("B", [0.0, 0.0, 800.0, 300.0]);
        letters.text("B", &job.style, &job.room);
        letters.forget();
        let texts: Vec<_> = letters.texts.iter().map(|one| &one.job.text).collect();
        assert_eq!(texts, ["B"]);
    }
}
