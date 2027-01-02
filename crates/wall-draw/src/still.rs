//! The wall as it will be in a scene, as a still for the page.

use crate::{Trouble, Wall};
use gpu_card::{Card, GpuError, Ring, Still};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wall_core::{Laid, Layout, Lies, Look, Moved, Said, Scene, Shown};

/// So long a still waits for its films and letters. What is not there by then is missing in it.
const PATIENCE: Duration = Duration::from_secs(5);

/// A scene to be seen without the others that could be on the wall with it.
#[derive(Debug, Clone, Default)]
pub struct Alone {
    pub scene: Scene,
    /// How its layer lies.
    pub lies: Lies,
    /// What is in the layers behind, each in that of which it says it is. They are seen only where the scene
    /// shows their layer.
    pub behind: Vec<Scene>,
}

/// Draws stills. It needs a card of its own, opened beside that of the wall: then nothing that goes
/// wrong with a still can hold up the wall.
pub struct Stills {
    card: Card,
    layout: Arc<Layout>,
    ring: Ring,
    wall: Wall,
}

impl Stills {
    /// Of a stage with one output, see [`Layout::view`].
    pub fn new(
        card: &Card,
        layout: &Arc<Layout>,
        media: &Path,
        fonts: &Path,
    ) -> Result<Stills, String> {
        let [width, height] = layout.points();
        Ok(Stills {
            card: card.clone(),
            layout: layout.clone(),
            ring: Ring::new(card, width, height).solid(),
            wall: Wall::new(card, layout, media, fonts)?,
        })
    }

    /// The next one is of this stage.
    pub fn stand(&mut self, layout: &Arc<Layout>) -> Result<(), String> {
        if *layout == self.layout {
            return Ok(());
        }
        let [width, height] = layout.points();
        if [width, height] != self.layout.points() {
            self.ring = Ring::new(&self.card, width, height).solid();
        }
        self.layout = layout.clone();
        self.wall.stand(layout)
    }

    /// The scene when all of it is there. This waits for the disk.
    pub fn take(&mut self, scene: &Scene, look: &Look) -> Result<(Still, Vec<Trouble>), GpuError> {
        let alone = Alone {
            scene: scene.clone(),
            ..Alone::default()
        };
        self.take_with(&alone, look, None)
    }

    /// With `at` all is where its moves have brought it so many seconds after it came, and without it
    /// nothing moves.
    pub fn take_with(
        &mut self,
        alone: &Alone,
        look: &Look,
        at: Option<f32>,
    ) -> Result<(Still, Vec<Trouble>), GpuError> {
        let Alone {
            scene,
            lies,
            behind,
        } = alone;
        let layout = self.layout.clone();
        let laid = |scene: &'_ Scene, lies| {
            let laid = layout.lay(scene).into_iter();
            let laid = laid.map(move |laid| Laid { lies, ..laid });
            laid.map(|laid| (scene.layer.clone(), laid)).collect()
        };
        let behind = behind.iter().map(|scene| laid(scene, Lies::Aside));
        let laid: Vec<Vec<(String, Laid)>> = behind.chain([laid(scene, *lies)]).collect();
        let laid: Vec<_> = laid.into_iter().flatten().collect();
        let elements = laid.iter().map(|(_, laid)| (laid, look));
        self.wall.try_again();
        // What others will say nobody knows before.
        let said = Said::default();
        let end = Instant::now() + PATIENCE;
        let is_over = || end.saturating_duration_since(Instant::now()).is_zero();
        while !self.wall.get_ready(elements.clone(), &said) && !is_over() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = laid.iter().map(|(layer, laid)| {
            let moved = at.map(|at| Moved::at(&laid.element.moves, at.into()));
            let moved = moved.unwrap_or_default();
            Shown {
                laid,
                layer: Some(layer),
                look,
                text: "",
                share: moved.share(),
                adds: false,
                size: moved.size(),
                moved,
                since: 0.0,
            }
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
