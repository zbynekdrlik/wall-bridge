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
    let look = &mut layer.look;
    for shadow in look.shadow.iter_mut().chain(&mut look.second_shadow) {
        [shadow.right, shadow.down] = back([shadow.right, shadow.down]);
    }
    layer
}

#[cfg(test)]
mod tests {
    use super::*;
    use layers::{Shadow, Share};

    fn layer_at(left: f32, top: f32) -> Layer {
        let mut layer = Layer::default();
        let place = &mut layer.place;
        (place.left, place.top, place.width, place.height) = (left, top, 60.0, 30.0);
        layer.look.shadow = Some(Shadow {
            right: 8.0,
            down: 4.0,
            blur: 0.0,
            colour: [0.0; 3],
            share: Share::WHOLE,
        });
        layer.look.second_shadow = layer.look.shadow;
        layer
    }

    /// Where it lies, its turn, and the way of its shadow.
    fn turned(degrees: f32) -> ([f32; 2], f32, [f32; 2]) {
        // Its middle is 64 to the right of that of the panel, and as high.
        let panel = Place::from([-100.0, -50.0, 200.0, 100.0]);
        let one = layer_at(34.0, -15.0);
        let Layer { place, look, .. } = layer(one, &panel, Turn::new(degrees).unwrap());
        assert_eq!([place.width, place.height], [60.0, 30.0]);
        let shadow = look.shadow.unwrap();
        assert_eq!(look.second_shadow, look.shadow);
        (
            [place.left, place.top],
            place.turn,
            [shadow.right, shadow.down],
        )
    }

    /// With a little beside it a film would lie between the points of the panel, and be blurred.
    #[test]
    fn quarters_are_turned_back_to_the_bit() {
        for (degrees, wanted) in [
            (0.0, ([34.0, -15.0], 0.0, [8.0, 4.0])),
            (90.0, ([-30.0, -79.0], -90.0, [4.0, -8.0])),
            (180.0, ([-94.0, -15.0], -180.0, [-8.0, -4.0])),
            (270.0, ([-30.0, 49.0], -270.0, [-4.0, 8.0])),
        ] {
            assert_eq!(turned(degrees), wanted, "{degrees}");
        }
    }

    #[test]
    fn what_hangs_askew_is_turned_back_by_all_of_it() {
        let ([left, top], turn, [right, down]) = turned(30.0);
        // 64 to the right is 55.426 to the right and 32 up then.
        let wanted = [25.426, -47.0, 8.928, -0.536];
        let found = [left, top, right, down];
        let is_near = found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.001);
        assert!(is_near && turn == -30.0, "{found:?} {turn}");
    }
}
