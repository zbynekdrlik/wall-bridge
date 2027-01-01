//! The wall as it will be in a scene, as a still for the page.

use crate::{Trouble, Wall};
use gpu_card::{Card, GpuError, Ring, Still};
use std::path::Path;
use std::time::{Duration, Instant};
use wall_core::{CANVAS, Look, Said, Scene, Shown};

/// So long a still waits for its films and letters. What is not there by then is missing in it.
const PATIENCE: Duration = Duration::from_secs(5);

/// Draws stills. It needs a card of its own, opened beside that of the wall: then nothing that goes
/// wrong with a still can hold up the wall.
pub struct Stills {
    card: Card,
    ring: Ring,
    wall: Wall,
}

impl Stills {
    pub fn new(card: &Card, media: &Path, fonts: &Path) -> Result<Stills, String> {
        let [width, height] = CANVAS.map(|side| side as u32);
        Ok(Stills {
            card: card.clone(),
            ring: Ring::new(card, width, height).solid(),
            wall: Wall::new(card, media, fonts)?,
        })
    }

    /// The scene when all of it is there. This waits for the disk.
    pub fn take(&mut self, scene: &Scene, look: &Look) -> Result<(Still, Vec<Trouble>), GpuError> {
        let elements = scene.elements.iter().map(|element| (element, look));
        self.wall.try_again();
        // What others will say nobody knows before.
        let said = Said::default();
        let end = Instant::now() + PATIENCE;
        let is_over = || end.saturating_duration_since(Instant::now()).is_zero();
        while !self.wall.get_ready(elements.clone(), &said) && !is_over() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = elements.map(|(element, look)| Shown {
            element,
            look,
            text: "",
            share: 1.0,
            adds: false,
            size: 1.0,
            since: 0.0,
        });
        let shown: Vec<_> = shown.collect();
        let Some(room) = self.ring.room()? else {
            return Err(GpuError::NoPicture("no room for a still".into()));
        };
        let mut encoder = self.card.device.create_command_encoder(&Default::default());
        let troubles = (self.wall).draw(&mut encoder, &self.ring.view, &shown, 0.0);
        Ok((self.ring.send(encoder, room)?.try_into()?, troubles))
    }
}
