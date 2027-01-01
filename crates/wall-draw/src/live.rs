//! The pictures that other programs draw.

use crate::reels::Frame;
use layers::{Form, Picture};

/// Where the pictures of other programs come from, by the names that they have in the scenes.
pub trait Live {
    /// Takes the newest pictures of these. The others are only kept at hand. That may take a few
    /// milliseconds.
    fn look(&mut self, names: &[&str], now: f64);
    /// What there is of this one. Its colours are multiplied by how much each point covers.
    fn newest(&mut self, name: &str) -> Newest;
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

/// Gives all elements of one picture of the wall the same picture of a source.
#[derive(Default)]
pub struct Sources {
    pub live: Option<Box<dyn Live>>,
    taken: Vec<(String, Newest)>,
}

impl Sources {
    pub fn newest(&mut self, name: &str) -> Newest {
        let Some(live) = &mut self.live else {
            return Newest::default();
        };
        let taken = self.taken.iter().find(|(other, _)| other == name);
        let taken = taken.map(|(_, newest)| newest.clone());
        taken.unwrap_or_else(|| {
            let newest = live.newest(name);
            self.taken.push((name.into(), newest.clone()));
            newest
        })
    }

    /// The picture of the wall is with the card.
    pub fn sent(&mut self, queue: &wgpu::Queue) {
        if self.taken.drain(..).count() == 0 {
            return;
        }
        // It is done when everything before it is.
        if let (Some(live), Some(work)) = (&mut self.live, queue.submit([])) {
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
