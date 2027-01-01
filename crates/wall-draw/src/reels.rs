//! The films and stills that are on the wall, or will be there next. Each is read on a thread of its
//! own, so whoever draws never waits for the disk.

use film_source::{Facts, Kind, Player};
use gpu_card::Card;
use layers::{Form, Picture};
use std::path::{Path, PathBuf};
use wall_core::Place;

/// A still that is shown larger than this many points is not read finer.
const FINEST: f32 = 4096.0;

/// Which film, and when it began. Before it is on the wall it has no beginning.
#[derive(Debug, Clone, PartialEq)]
pub struct Which<'a> {
    pub file: &'a str,
    pub since: Option<f64>,
}

/// What there is of a film now. Something can be wrong with it although it is seen.
#[derive(Debug, Default)]
pub struct Now {
    /// `None` until the first picture is read.
    pub frame: Option<Frame>,
    pub trouble: Option<String>,
}

/// A picture of a film, and its size.
#[derive(Debug, Clone)]
pub struct Frame {
    pub picture: Picture,
    pub size: [f32; 2],
}

struct Reel {
    file: String,
    since: Option<f64>,
    /// As large as this a still was read.
    size: [u32; 2],
    film: Result<Film, String>,
    /// Somebody asked for it since the last [`Reels::forget`].
    is_used: bool,
}

pub struct Reels {
    card: Card,
    folder: PathBuf,
    reels: Vec<Reel>,
}

impl Reels {
    pub fn new(card: &Card, folder: &Path) -> Reels {
        Reels {
            card: card.clone(),
            folder: folder.into(),
            reels: Vec::new(),
        }
    }

    /// The picture that belongs to this moment. A film that nobody asked for is opened, for a place of
    /// this size. One that is shown twice and began at the same time is read once.
    pub fn at(&mut self, which: Which, place: &Place, now: f64) -> Now {
        let size = [place.width, place.height].map(|side| side.clamp(1.0, FINEST) as u32);
        let is_it = |reel: &Reel, since: Option<f64>| {
            let is_fine = reel.size[0] >= size[0] && reel.size[1] >= size[1];
            reel.file == which.file && reel.since == since && is_fine
        };
        let here = |since| self.reels.iter().position(|reel| is_it(reel, since));
        // The one that waits for this beginning is there as well.
        let index = here(which.since).or_else(|| here(None));
        let index = index.unwrap_or_else(|| {
            let path = inside(&self.folder, which.file);
            self.reels.push(Reel {
                file: which.file.into(),
                since: which.since,
                size,
                film: path.and_then(|path| Film::open(&path, size)),
                is_used: true,
            });
            self.reels.len() - 1
        });
        let reel = &mut self.reels[index];
        reel.since = which.since;
        reel.is_used = true;
        match &mut reel.film {
            Ok(film) => film.at(&self.card, which.since.map_or(0.0, |since| now - since)),
            Err(why) => Now {
                frame: None,
                trouble: Some(why.clone()),
            },
        }
    }

    /// Gives up the films of which nothing was ever seen: their files may be there now.
    pub fn try_again(&mut self) {
        self.reels.retain(|reel| {
            let film = reel.film.as_ref();
            film.is_ok_and(|film| film.shown.is_some() || film.player.trouble().is_none())
        });
    }

    /// Gives up the films that nobody asked for since the last time.
    pub fn forget(&mut self) {
        self.reels
            .retain_mut(|reel| std::mem::take(&mut reel.is_used));
    }
}

/// A file of this folder. A name that leads out of it is refused.
pub fn inside(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    match path.file_name() == Some(path.as_os_str()) {
        true => Ok(folder.join(name)),
        false => Err(format!("„{name}“ nie je názov súboru")),
    }
}

struct Film {
    player: Player,
    shown: Option<(wgpu::Texture, Facts, Frame)>,
}

impl Film {
    fn open(path: &Path, canvas: [u32; 2]) -> Result<Film, String> {
        Ok(Film {
            player: Player::open(path, canvas)?,
            shown: None,
        })
    }

    fn at(&mut self, card: &Card, seconds: f64) -> Now {
        let is_new = self.player.go(seconds);
        let trouble = self.player.trouble().map(String::from);
        match self.frame(card, is_new) {
            Ok(frame) => Now { frame, trouble },
            Err(why) => Now {
                frame: None,
                trouble: Some(why),
            },
        }
    }

    fn frame(&mut self, card: &Card, is_new: bool) -> Result<Option<Frame>, String> {
        let (facts, words) = match (self.player.facts(), self.player.picture()) {
            (Some(facts), Some(picture)) => (facts, &picture.words),
            _ => return Ok(None),
        };
        let is_first = self.shown.is_none();
        if is_first {
            self.shown = Some(room(card, facts)?);
        }
        let shown = self.shown.as_ref();
        if let Some((texture, facts, _)) = shown.filter(|_| is_first || is_new) {
            let [width, _] = facts.stored();
            let across = match facts.kind {
                Kind::Plain => width,
                Kind::Bc1 | Kind::Bc3 => width / 4,
            };
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(across * facts.kind.words() as u32 * 4),
                rows_per_image: None,
            };
            let (to, size) = (texture.as_image_copy(), texture.size());
            (card.queue).write_texture(to, bytemuck::cast_slice(words), layout, size);
        }
        Ok(shown.map(|(.., frame)| frame.clone()))
    }
}

/// A texture for the pictures of a film.
fn room(card: &Card, facts: Facts) -> Result<(wgpu::Texture, Facts, Frame), String> {
    let [width, height] = facts.stored();
    let (format, form) = match facts.kind {
        Kind::Bc1 => (wgpu::TextureFormat::Bc1RgbaUnorm, Form::Opaque),
        Kind::Bc3 => (wgpu::TextureFormat::Bc3RgbaUnorm, Form::Straight),
        Kind::Plain => (wgpu::TextureFormat::Rgba8Unorm, Form::Straight),
    };
    let texture = card.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("film"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST),
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let frame = Frame {
        picture: Picture::new(&texture, facts.size, form).map_err(|why| why.to_string())?,
        size: facts.size.map(|side| side as f32),
    };
    Ok((texture, facts, frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sermon has its film twice. Two that did not begin together are two.
    #[test]
    fn a_film_that_is_shown_twice_is_read_once() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let mut reels = Reels::new(&card, Path::new("nowhere"));
        let mut ask = |since, [width, height]: [f32; 2]| {
            let place = Place {
                left: 0.0,
                top: 0.0,
                width,
                height,
                turn: 0.0,
            };
            let file = "a.mov";
            reels.at(Which { file, since }, &place, 2.0);
            reels.reels.len()
        };
        assert_eq!(ask(None, [100.0, 50.0]), 1);
        assert_eq!(ask(None, [90.0, 50.0]), 1);
        // It begins, and the other one with it.
        assert_eq!(ask(Some(1.0), [100.0, 50.0]), 1);
        assert_eq!(ask(Some(1.0), [90.0, 50.0]), 1);
        assert_eq!(ask(Some(2.0), [90.0, 50.0]), 2);
        // A still that was read for a small place is not fine enough for a large one.
        assert_eq!(ask(Some(1.0), [101.0, 50.0]), 3);
        assert_eq!(ask(Some(1.0), [100.0, 51.0]), 4);
    }

    #[test]
    fn films_that_nobody_asks_for_are_given_up() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let mut reels = Reels::new(&card, Path::new("nowhere"));
        let place = Place {
            left: 0.0,
            top: 0.0,
            width: 100.0,
            height: 100.0,
            turn: 0.0,
        };
        let ask = |reels: &mut Reels, file: &str| {
            let which = Which {
                file,
                since: Some(1.0),
            };
            // It is not there, which is told when it was looked for.
            reels.at(which, &place, 2.0);
            reels.reels.len()
        };
        assert_eq!(ask(&mut reels, "a.mov"), 1);
        assert_eq!(ask(&mut reels, "b.mov"), 2);
        assert_eq!(ask(&mut reels, "a.mov"), 2);
        reels.forget();
        ask(&mut reels, "b.mov");
        reels.forget();
        let files: Vec<_> = reels.reels.iter().map(|reel| &reel.file).collect();
        assert_eq!(files, ["b.mov"]);
    }
}
