//! Scenes over each other: one in each layer at a time, and every layer has a fader.

use crate::ramp::Ramp;
use crate::{Laid, Layer, Layout, Lies, Look, Said, Scene, Shown, Stage};
use std::collections::BTreeMap;
use std::sync::Arc;

/// All that is on the wall. All times are in seconds of one clock, which only the caller has.
#[derive(Debug, Clone)]
pub struct Mix {
    /// From back to front. The first one has the scenes that are in no layer, and its key is empty.
    lanes: Vec<Lane>,
    /// Over all of them, for people who stand before the stage.
    pattern: Stage,
    said: Said,
    layout: Arc<Layout>,
}

#[derive(Debug, Clone)]
struct Lane {
    key: String,
    stage: Stage,
    level: Ramp,
}

impl Default for Mix {
    fn default() -> Mix {
        let mut mix = Mix {
            lanes: Vec::new(),
            pattern: Stage::default(),
            said: Said::default(),
            layout: Arc::default(),
        };
        mix.arrange(&[]);
        mix
    }
}

impl Mix {
    /// There are these layers now, from back to front. What is in one that goes is gone at once.
    pub fn arrange(&mut self, layers: &[Layer]) {
        let mut old = std::mem::take(&mut self.lanes);
        let layers = layers
            .iter()
            .map(|layer| (layer.key.as_str(), layer.lies()));
        let lanes = [("", Lies::Open)].into_iter().chain(layers);
        let lanes = lanes.map(|(key, lies)| {
            let was = old.iter().position(|lane| lane.key == key);
            let mut lane = was.map(|at| old.swap_remove(at)).unwrap_or_else(|| {
                let mut stage = Stage::default();
                stage.stand(&self.layout, 0.0);
                stage.hear(&self.said, 0.0);
                Lane {
                    key: key.into(),
                    stage,
                    level: Ramp::stays(1.0),
                }
            });
            lane.stage.lie(lies);
            lane
        });
        self.lanes = lanes.collect();
    }

    /// A scene can come into this layer.
    pub fn has(&self, layer: &str) -> bool {
        self.lanes.iter().any(|lane| lane.key == layer)
    }

    fn lane_mut(&mut self, key: &str) -> Option<&mut Lane> {
        self.lanes.iter_mut().find(|lane| lane.key == key)
    }

    /// Where a scene lies on the stage that there is, for [`Mix::show_panels`].
    pub fn lay(&self, scene: &Scene) -> Vec<Laid> {
        self.layout.lay(scene)
    }

    fn stage(&self, layer: &str) -> &Stage {
        let lane = self.lanes.iter().find(|lane| lane.key == layer);
        &lane.unwrap_or(&self.lanes[0]).stage
    }

    fn stages(&mut self) -> impl Iterator<Item = &mut Stage> {
        let lanes = self.lanes.iter_mut().map(|lane| &mut lane.stage);
        lanes.chain([&mut self.pattern])
    }

    /// See [`Stage::stand`].
    pub fn stand(&mut self, layout: &Arc<Layout>, at: f64) {
        self.layout = layout.clone();
        self.stages().for_each(|stage| stage.stand(layout, at));
    }

    /// See [`Stage::rename_places`].
    pub fn rename_places(&mut self, names: &BTreeMap<String, String>) {
        self.stages().for_each(|stage| stage.rename_places(names));
    }

    /// The other programs say this now.
    pub fn hear(&mut self, said: &Said, at: f64) {
        self.said.clone_from(said);
        self.stages().for_each(|stage| stage.hear(said, at));
    }

    /// This scene comes into a layer. When that is not there it is under all of them.
    pub fn go(&mut self, layer: &str, scene: Scene, look: &Arc<Look>, at: f64) {
        let lane = self.lanes.iter().position(|lane| lane.key == layer);
        let lane = &mut self.lanes[lane.unwrap_or(0)];
        lane.stage.go(scene, look, at);
    }

    /// What is in a layer goes, in the time of its scene when nothing else is said.
    pub fn clear(&mut self, layer: &str, time: Option<f32>, at: f64) {
        if let Some(lane) = self.lane_mut(layer) {
            lane.stage.clear(time, at);
        }
    }

    /// A fader goes to `to`, from 0 to 1, in so many seconds: that of an element, until a scene comes into
    /// its layer, or that of the layer.
    pub fn fade(&mut self, layer: &str, element: Option<&str>, to: f32, time: f32, at: f64) {
        match (self.lane_mut(layer), element) {
            (Some(lane), Some(element)) => lane.stage.fade(element, to, time, at),
            (Some(lane), None) => lane.level.turn(to, at, time),
            (None, _) => {}
        }
    }

    /// Shows over everything which panel is which, see [`Layout::pattern`].
    pub fn show_panels(&mut self, pattern: Scene, look: &Arc<Look>, at: f64) {
        self.pattern.go(pattern, look, at);
    }

    /// That goes, in so many seconds.
    pub fn hide_panels(&mut self, time: f32, at: f64) {
        self.pattern.clear(Some(time), at);
    }

    /// See [`Stage::lacks`].
    pub fn lacks(&self, layer: &str, scene: &Scene, look: &Look, at: f64) -> Vec<Laid> {
        self.stage(layer).lacks(scene, look, at)
    }

    /// See [`Stage::listeners`].
    pub fn listeners(&self) -> impl Iterator<Item = (&Laid, &Look)> {
        self.lanes.iter().flat_map(|lane| lane.stage.listeners())
    }

    /// All that is there at this moment, from back to front.
    pub fn at(&self, at: f64) -> Vec<Shown<'_>> {
        let lanes = self.lanes.iter().flat_map(|lane| {
            let level = lane.level.at(at);
            let shown = lane.stage.at(at).into_iter();
            shown.map(move |one| Shown {
                layer: Some(&lane.key),
                share: one.share * level,
                ..one
            })
        });
        lanes.chain(self.pattern.at(at)).collect()
    }
}
