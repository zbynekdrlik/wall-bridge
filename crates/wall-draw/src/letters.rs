//! Letters, painted by the processor on a thread of their own. The first time that a letter of a font
//! is needed it is measured, which takes a while; whoever draws never waits for it.

use crate::lines::{Frame, Heights, Word, set};
use layers::{Form, Picture};
use lettering::{EM, Face, Field, Fonts, MARGIN, Shaped, field};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use wall_core::{CANVAS, Colour, Place, SCREEN, Style};

/// A text that is to be painted.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub text: String,
    pub style: Style,
    pub place: Place,
    /// So far letters stay away from the edge between two screens.
    pub seam: f32,
}

/// A text as a picture. It is only as large as what is seen of the letters.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Painted {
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
        std::thread::spawn(move || {
            // It ends with the one who asks.
            for (number, job) in todo {
                if tell.send((number, painter.paint(&job))).is_err() {
                    return;
                }
            }
        });
        Letters {
            card: card.clone(),
            texts: Vec::new(),
            numbers: 0,
            jobs,
            done,
        }
    }

    /// This text; it is painted when nobody asked for it before.
    pub fn text(&mut self, text: &str, style: &Style, place: &Place, seam: f32) -> Written<'_> {
        while let Ok((number, painted)) = self.done.try_recv() {
            let waits = self.texts.iter().position(|text| text.number == number);
            if let Some(index) = waits {
                self.texts[index].state = self.show(painted);
            }
        }
        let is_it = |one: &Text| {
            let job = &one.job;
            job.text == text && job.style == *style && job.place == *place && job.seam == seam
        };
        let index = self.texts.iter().position(is_it).unwrap_or_else(|| {
            self.numbers += 1;
            let job = Job {
                text: text.into(),
                style: style.clone(),
                place: *place,
                seam,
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
                is_done: true,
                trouble: trouble.as_deref(),
            },
        }
    }

    /// Gives up the texts that nobody asked for since the last time.
    pub fn forget(&mut self) {
        self.texts
            .retain_mut(|text| std::mem::take(&mut text.is_used));
    }

    fn show(&self, painted: Painted) -> State {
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
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let texture = (self.card).target("letters", crate::FORMAT, [width, height], usage);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        };
        let (to, size) = (texture.as_image_copy(), texture.size());
        self.card.queue.write_texture(to, &rgba, layout, size);
        let place = Place {
            left,
            top,
            width: width as f32,
            height: height as f32,
            turn: 0.0,
        };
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
        let mut painted = font.paint(&text, &frame, &job.style).unwrap_or_else(|| {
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

/// The part of the wall that a text has. What lies beside the wall is not for letters.
fn frame(job: &Job) -> Option<Frame> {
    let Job { style, place, .. } = job;
    let (left, top) = (place.left.max(0.0), place.top.max(0.0));
    let right = (place.left + place.width).min(CANVAS[0]);
    let bottom = (place.top + place.height).min(CANVAS[1]);
    let mut gaps = Vec::new();
    // A text that is turned goes through them in any case.
    if place.turn == 0.0 {
        let edges = [SCREEN, 2.0 * SCREEN].map(|edge| [edge - job.seam, edge + job.seam]);
        gaps.extend(
            edges
                .into_iter()
                .filter(|[from, to]| *from < right && *to > left),
        );
    }
    (left < right && top < bottom).then(|| Frame {
        left,
        top,
        right,
        bottom,
        gaps,
        size: style.size,
        line: style.line,
        outline: style.outline.map_or(0.0, |outline| outline.width),
        across: style.across,
        down: style.down,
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

    fn shape(&mut self, word: &str) -> Shape {
        let (glyphs, width) = self.face.shape(word);
        let mut ink = [f32::INFINITY, f32::NEG_INFINITY];
        for glyph in &glyphs {
            let face = &self.face;
            let measured = self.fields.entry(glyph.glyph);
            let Some(field) = measured.or_insert_with(|| field(&face.outline(glyph.glyph))) else {
                continue;
            };
            let middle = glyph.x + field.centre[0] / EM;
            let half = (field.width as f32 / 2.0 - MARGIN) / EM;
            ink = [ink[0].min(middle - half), ink[1].max(middle + half)];
        }
        if ink[0] > ink[1] {
            ink = [0.0, width];
        }
        Shape {
            glyphs,
            word: Word { width, ink },
        }
    }

    /// `None` when it does not fit, however small the letters are.
    fn paint(&mut self, text: &str, frame: &Frame, style: &Style) -> Option<Painted> {
        let lines = text.trim_end().lines();
        let lines: Vec<Vec<Shape>> = lines
            .map(|line| {
                line.split_whitespace()
                    .map(|word| self.shape(word))
                    .collect()
            })
            .collect();
        let widths = |line: &Vec<Shape>| line.iter().map(|shape| shape.word).collect();
        let set = set(
            &lines.iter().map(widths).collect::<Vec<_>>(),
            &self.heights,
            frame,
        )?;
        // One point of a field on the wall.
        let unit = set.size / EM;
        let outline = frame.outline;
        // So far something is seen around the edge of a letter, and it has its soft edge.
        let around = outline + 1.0;
        let mut glyphs = Vec::new();
        let mut ends = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for (shape, [x, line]) in lines.iter().flatten().zip(&set.words) {
            for glyph in &shape.glyphs {
                let Some(Some(field)) = self.fields.get(&glyph.glyph) else {
                    continue;
                };
                let middle = [
                    x + glyph.x * set.size + field.centre[0] * unit,
                    line - glyph.y * set.size - field.centre[1] * unit,
                ];
                let size = [field.width as f32, field.height as f32];
                let half = size.map(|size| (size / 2.0 - MARGIN) * unit + around);
                let own = [
                    middle[0] - half[0],
                    middle[1] - half[1],
                    middle[0] + half[0],
                    middle[1] + half[1],
                ];
                for side in 0..2 {
                    ends[side] = ends[side].min(own[side]);
                    ends[side + 2] = ends[side + 2].max(own[side + 2]);
                }
                let corner = [0, 1].map(|side| middle[side] - size[side] / 2.0 * unit);
                glyphs.push((field, own, corner));
            }
        }
        if glyphs.is_empty() {
            return Some(Painted::default());
        }
        let [left, top] = [ends[0].floor(), ends[1].floor()];
        let size = [ends[2].ceil() - left, ends[3].ceil() - top].map(|size| size as usize);
        // How deep each point is inside of the nearest letter, in points of the wall.
        let mut depths = vec![f32::NEG_INFINITY; size[0] * size[1]];
        for (field, own, corner) in glyphs {
            let rows = (own[1] - top) as usize..(own[3] - top).ceil() as usize;
            let columns = (own[0] - left) as usize..(own[2] - left).ceil() as usize;
            for y in rows {
                let down = (top + y as f32 + 0.5 - corner[1]) / unit;
                for x in columns.clone() {
                    let along = (left + x as f32 + 0.5 - corner[0]) / unit;
                    let depth = &mut depths[y * size[0] + x];
                    *depth = depth.max(between(field, [along, down]) * unit);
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
            left,
            top,
            rgba: rgba.collect(),
            size: size.map(|size| size as u32),
            trouble: None,
        })
    }
}

fn number(Colour(colour): Colour) -> [f32; 3] {
    colour.map(f32::from)
}

/// The distance to the edge of a letter, between the four points of the field around it.
fn between(field: &Field, at: [f32; 2]) -> f32 {
    let size = [field.width, field.height];
    let [x, y] = [0, 1].map(|side| (at[side] - 0.5).clamp(0.0, size[side] as f32 - 1.0));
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

    fn job(text: &str, [left, top, width, height]: [f32; 4]) -> Job {
        Job {
            text: text.into(),
            style: Style {
                font: ANTON.into(),
                size: 90.0,
                colour: Colour([255, 200, 0]),
                outline: None,
                shadow: None,
                across: Across::Middle,
                down: Down::Middle,
                line: 1.2,
                capitals: false,
            },
            place: Place {
                left,
                top,
                width,
                height,
                turn: 0.0,
            },
            seam: 12.0,
        }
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
    fn a_text_lies_in_its_box_and_never_on_an_edge_of_a_screen() {
        let long = "Dal som sa hľadať tým, čo sa na mňa nepýtali. ".repeat(9);
        let endless = "Najneobhospodarovávateľnejšieho".repeat(2);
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
                    assert!(!near, "{text} {place:?}: {x}");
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
    fn a_text_without_words_and_one_beside_the_wall_are_nothing() {
        let mut painter = Painter::new(&fonts());
        for job in [
            job("", [0.0, 0.0, 800.0, 300.0]),
            job(" \n ", [0.0, 0.0, 800.0, 300.0]),
            job("A", [2600.0, 0.0, 800.0, 300.0]),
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
}
