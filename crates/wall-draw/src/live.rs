//! The pictures that other programs draw.

use crate::reels::Frame;
use gpu_card::Card;
use layers::{Form, Picture};

/// Where the pictures of other programs come from, by the names that they have in the scenes.
pub trait Live {
    /// Takes the newest pictures of these. The others are only kept at hand. That may take a few
    /// milliseconds.
    fn look(&mut self, names: &[&str], now: f64);
    /// What there is of this one. Its colours are multiplied by how much each point covers.
    fn newest(&mut self, name: &str) -> Newest;
    /// A scene that comes will show this one. True when it need not wait for it, and until then it is
    /// asked before each picture.
    fn is_ready(&mut self, _name: &str) -> bool {
        true
    }
    /// This work draws what [`Live::newest`] gave since the last time.
    fn used(&mut self, work: &wgpu::SubmissionIndex);
}

#[derive(Debug, Clone, Default)]
pub struct Newest {
    pub picture: Option<wgpu::Texture>,
    /// So much of it is gone, from 0 to 1: its program has stopped.
    pub faded: f32,
    /// What is not as it should be, for people. There can be a picture all the same.
    pub trouble: Option<String>,
}

/// Where a picture comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Another program on this computer.
    Program,
    /// The network.
    Ndi,
}

/// Gives all elements of one picture of the wall the same picture of a source.
#[derive(Default)]
pub struct Sources {
    pub programs: Option<Box<dyn Live>>,
    pub network: Option<Box<dyn Live>>,
    taken: Vec<(Origin, String, Newest)>,
}

impl Sources {
    fn of(&mut self, from: Origin) -> Option<&mut Box<dyn Live>> {
        match from {
            Origin::Program => self.programs.as_mut(),
            Origin::Ndi => self.network.as_mut(),
        }
    }

    pub fn look(&mut self, from: Origin, names: &[&str], now: f64) {
        if let Some(live) = self.of(from) {
            live.look(names, now);
        }
    }

    pub fn is_ready(&mut self, from: Origin, name: &str) -> bool {
        self.of(from).is_none_or(|live| live.is_ready(name))
    }

    pub fn newest(&mut self, from: Origin, name: &str) -> Newest {
        let mut taken = self.taken.iter();
        let taken = taken.find(|(its, other, _)| (*its, &**other) == (from, name));
        if let Some((_, _, newest)) = taken {
            return newest.clone();
        }
        let Some(live) = self.of(from) else {
            return Newest::default();
        };
        let newest = live.newest(name);
        self.taken.push((from, name.into(), newest.clone()));
        newest
    }

    /// The picture of the wall is with the card.
    pub fn sent(&mut self, card: &Card) {
        if self.taken.drain(..).count() == 0 {
            return;
        }
        let Some(work) = crate::nothing(card) else {
            return;
        };
        let all = [&mut self.programs, &mut self.network];
        for live in all.into_iter().flatten() {
            live.used(&work);
        }
    }
}

pub fn frame(texture: &wgpu::Texture) -> Result<Frame, String> {
    let size = [texture.width(), texture.height()];
    let picture = Picture::new(texture, size, Form::Multiplied);
    Ok(Frame {
        picture: picture.map_err(|why| why.to_string())?,
        size: size.map(|side| side as f32),
    })
}
