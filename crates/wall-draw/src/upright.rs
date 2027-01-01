//! Panels that hang turned get a picture that is turned back.

use layers::Layer;
use wall_core::{Place, Turn};

/// A layer as it lies when a panel that hangs so is upright again: turned back around its middle.
pub fn layer(mut layer: Layer, panel: &Place, turn: Turn) -> Layer {
    let (sin, cos) = match (turn.degrees() % 90.0 == 0.0, turn.quarters()) {
        // To the bit, so that the points of a film stay on those of the panel.
        (true, 0) => return layer,
        (true, 1) => (1.0, 0.0),
        (true, 2) => (0.0, -1.0),
        (true, _) => (-1.0, 0.0),
        (false, _) => turn.degrees().to_radians().sin_cos(),
    };
    // Across is to the right and down is positive.
    let back = |[right, down]: [f32; 2]| [right * cos + down * sin, down * cos - right * sin];
    let middle = [
        panel.left + panel.width / 2.0,
        panel.top + panel.height / 2.0,
    ];
    let place = &mut layer.place;
    let half = [place.width / 2.0, place.height / 2.0];
    let away = back([
        place.left + half[0] - middle[0],
        place.top + half[1] - middle[1],
    ]);
    [place.left, place.top] = [0, 1].map(|side| middle[side] + away[side] - half[side]);
    place.turn -= turn.degrees();
    if let Some(shadow) = &mut layer.look.shadow {
        [shadow.right, shadow.down] = back([shadow.right, shadow.down]);
    }
    layer
}
