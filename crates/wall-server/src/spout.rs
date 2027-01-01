//! The pictures that other programs share over Spout.

use crate::pictures::{Seen, Sender};
use gpu_card::Card;
use spout_in::Live;

pub fn follow(card: &Card, name: &str) -> anyhow::Result<Live> {
    Ok(Live::follow(&card.device, name)?)
}

impl Sender for Live {
    fn look(&mut self) -> Result<Seen, String> {
        let seen = Live::look(self).map_err(|why| why.to_string())?;
        Ok(Seen {
            is_there: seen != spout_in::Seen::Nothing,
            is_new: seen == spout_in::Seen::New,
        })
    }

    fn newest(&mut self) -> Option<wgpu::Texture> {
        Live::newest(self)
    }

    fn used(&mut self, work: wgpu::SubmissionIndex) {
        Live::used(self, work);
    }
}
