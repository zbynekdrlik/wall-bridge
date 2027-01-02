//! The films and stills that are on the wall, or will be there next. Each is read on a thread of its
//! own, so whoever draws never waits for the disk.

use film_source::{Facts, Kind, Order, Part, Player, is_photo};
use gpu_card::Card;
use layers::{Form, Picture};
use std::path::{Path, PathBuf};
use wall_core::{Play, Way};

/// A still that is shown larger than this many points is not read finer.
const FINEST: f32 = 4096.0;

/// Which film, how it plays, and when it began. Before it is on the wall it has no beginning.
#[derive(Debug, Clone, PartialEq)]
pub struct Which<'a> {
    pub file: &'a str,
    pub play: Play,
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
    play: Play,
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
    /// so many points. One that is shown twice and began at the same time is read once. A photo that has to
    /// be read again for a larger place is seen as it is there until then.
    pub fn at(&mut self, which: Which, size: [f32; 2], now: f64) -> Now {
        let size = size.map(|side| side.clamp(1.0, FINEST) as u32);
        // A film is the same for every place.
        let is_film = !is_photo(Path::new(which.file));
        let is_it = |reel: &Reel, since: Option<f64>| {
            let is_fine = is_film || (reel.size[0] >= size[0] && reel.size[1] >= size[1]);
            (&*reel.file, reel.play, reel.since) == (which.file, which.play, since) && is_fine
        };
        let here = |since| self.reels.iter().position(|reel| is_it(reel, since));
        // The one that waits for this beginning is there as well.
        let index = here(which.since).or_else(|| here(None));
        let index = index.unwrap_or_else(|| {
            let path = inside(&self.folder, which.file);
            self.reels.push(Reel {
                file: which.file.into(),
                play: which.play,
                since: which.since,
                size,
                film: path.and_then(|path| Film::open(&path, size, which.play)),
                is_used: true,
            });
            self.reels.len() - 1
        });
        let reel = &mut self.reels[index];
        reel.since = which.since;
        reel.is_used = true;
        let mut it = match &mut reel.film {
            Ok(film) => film.at(&self.card, which.since.map_or(0.0, |since| now - since)),
            Err(why) => Now {
                frame: None,
                trouble: Some(why.clone()),
            },
        };
        if it.frame.is_none() && which.since.is_some() && !is_film {
            it.frame = self.coarse(&which);
        }
        it
    }

    /// The same photo, read for a smaller place.
    fn coarse(&mut self, which: &Which) -> Option<Frame> {
        self.reels.iter_mut().find_map(|reel| {
            let is_it = reel.file == which.file && reel.since == which.since;
            let (.., frame) = reel.film.as_ref().ok()?.shown.as_ref().filter(|_| is_it)?;
            let frame = frame.clone();
            reel.is_used = true;
            Some(frame)
        })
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
    play: Play,
    shown: Option<(wgpu::Texture, Facts, Frame)>,
}

impl Film {
    fn open(path: &Path, canvas: [u32; 2], play: Play) -> Result<Film, String> {
        let part = Part {
            from: play.from.into(),
            to: play.to.map(f64::from),
            order: match play.way {
                Way::Forward => Order::Forward,
                Way::Backward => Order::Backward,
                Way::ThereAndBack => Order::ThereAndBack,
            },
        };
        Ok(Film {
            player: Player::open_part(path, canvas, part)?,
            play,
            shown: None,
        })
    }

    /// So many seconds after it began.
    fn at(&mut self, card: &Card, passed: f64) -> Now {
        let facts = self.player.facts();
        let time = facts.map_or(Some(0.0), |facts| {
            self.play.time(passed, facts.last(), facts.seconds)
        });
        let Some(time) = time else {
            return Now::default();
        };
        let is_new = self.player.go(time);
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
        let mut ask = |since, size: [f32; 2]| {
            let (file, play) = ("a.mov", Play::default());
            reels.at(Which { file, play, since }, size, 2.0);
            reels.reels.len()
        };
        assert_eq!(ask(None, [100.0, 50.0]), 1);
        assert_eq!(ask(None, [90.0, 50.0]), 1);
        // It begins, and the other one with it.
        assert_eq!(ask(Some(1.0), [100.0, 50.0]), 1);
        assert_eq!(ask(Some(1.0), [90.0, 50.0]), 1);
        assert_eq!(ask(Some(2.0), [90.0, 50.0]), 2);
        // It is as fine for a large place as for a small one.
        assert_eq!(ask(Some(1.0), [101.0, 51.0]), 2);
    }

    #[test]
    fn a_photo_is_read_as_fine_as_it_is_seen() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let folder = tempfile::tempdir().unwrap();
        let photo = "photo.png";
        let still = gpu_card::Still {
            width: 8,
            height: 4,
            rgba: vec![255; 8 * 4 * 4],
        };
        let file = std::fs::File::create(folder.path().join(photo)).unwrap();
        still.write_png(file).unwrap();
        let mut reels = Reels::new(&card, folder.path());
        let which = Which {
            file: photo,
            play: Play::default(),
            since: Some(1.0),
        };
        let mut ask = |size: [f32; 2]| {
            let now = reels.at(which.clone(), size, 2.0);
            (reels.reels.len(), now.frame.is_some())
        };
        while !ask([100.0, 50.0]).1 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(ask([90.0, 50.0]), (1, true));
        // One that was read for a small place is not fine enough for a large one, and is seen until the
        // other one is there.
        assert_eq!(ask([101.0, 50.0]), (2, true));
        assert_eq!(ask([101.0, 51.0]), (3, true));
    }

    #[test]
    fn a_photo_is_seen_coarse_only_until_it_is_read() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let folder = tempfile::tempdir().unwrap();
        for (name, side) in [("a.png", 64), ("b.png", 32)] {
            let still = gpu_card::Still {
                width: side,
                height: side,
                rgba: vec![255; side as usize * side as usize * 4],
            };
            let file = std::fs::File::create(folder.path().join(name)).unwrap();
            still.write_png(file).unwrap();
        }
        let mut reels = Reels::new(&card, folder.path());
        let mut ask = |file: &str, side: f32| {
            let (play, since) = (Play::default(), Some(1.0));
            let now = reels.at(Which { file, play, since }, [side; 2], 2.0);
            now.frame.map(|frame| frame.size[0])
        };
        let mut until = |file: &str, side: f32| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let mut seen = Vec::new();
            while !seen.contains(&Some(side)) {
                assert!(std::time::Instant::now() < end, "{file}: {seen:?}");
                seen.push(ask(file, side));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            seen.dedup();
            seen
        };
        assert!(until("a.png", 16.0).ends_with(&[Some(16.0)]));
        // It is there coarse, or fine already, and never gone.
        let seen = until("a.png", 64.0);
        assert!(
            [&[Some(16.0), Some(64.0)][..], &[Some(64.0)]].contains(&&*seen),
            "{seen:?}"
        );
        // Another one is not seen as this one, which began then too.
        let seen = until("b.png", 32.0);
        assert!(
            [&[None, Some(32.0)][..], &[Some(32.0)]].contains(&&*seen),
            "{seen:?}"
        );
    }

    #[test]
    fn films_that_nobody_asks_for_are_given_up() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let mut reels = Reels::new(&card, Path::new("nowhere"));
        let ask = |reels: &mut Reels, file: &str| {
            let which = Which {
                file,
                play: Play::default(),
                since: Some(1.0),
            };
            // It is not there, which is told when it was looked for.
            reels.at(which, [100.0; 2], 2.0);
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
