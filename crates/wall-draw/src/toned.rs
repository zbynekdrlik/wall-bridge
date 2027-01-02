//! The colours of a panel, changed by what is laid over it.

use crate::share;
use layers::{Blend, Layer, Picture};
use wall_core::Step;

fn all(colour: [f32; 3], blend: Blend) -> Layer {
    Layer {
        picture: Picture::colour(colour),
        blend,
        ..Default::default()
    }
}

/// What lies over something so that it becomes what the step makes of it, from back to front. Each layer
/// is rounded to the numbers of a picture, so these are as few as there can be.
pub fn layers(step: &Step) -> Vec<Layer> {
    let [less, ..] = step.times.map(|times| 1.0 - times);
    let colour = step.plus.map(|plus| plus / less);
    let is_one = step.times.iter().all(|times| *times == step.times[0]);
    if is_one && less > 0.0 && colour.iter().all(|one| (0.0..=1.0).contains(one)) {
        // All of it comes nearer to one colour. The card does that without looking at what is there.
        let one = all(colour, Blend::Over);
        return vec![Layer {
            share: share(less),
            ..one
        }];
    }
    // White becomes this, when it is not beyond black.
    let white = [0, 1, 2].map(|one| (step.times[one] + step.plus[one]).max(0.0));
    // What becomes black first, and then white as it is to be.
    let is_cut = |one: usize| step.plus[one] < 0.0;
    let burn = [0, 1, 2].map(|one| match is_cut(one) && white[one] > 0.0 {
        true => white[one] / step.times[one],
        false => 1.0,
    });
    let times = [0, 1, 2].map(|one| match is_cut(one) {
        true => white[one],
        false => step.times[one],
    });
    let darker = times.map(|times| times.min(1.0));
    let lighter = times.map(|times| 1.0 - 1.0 / times.max(1.0));
    let more = step.plus.map(|plus| plus.max(0.0));
    let all_of = [
        (burn, 1.0, Blend::Burn),
        (darker, 1.0, Blend::Multiply),
        (lighter, 0.0, Blend::Dodge),
        (more, 0.0, Blend::Add),
    ];
    let does = all_of
        .into_iter()
        .filter(|(colour, nothing, _)| colour.iter().any(|one| one != nothing));
    does.map(|(colour, _, blend)| all(colour, blend)).collect()
}
