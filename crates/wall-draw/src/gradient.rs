//! Pictures of one colour that becomes another one.

use crate::{FORMAT, write};
use gpu_card::Card;
use layers::{Form, LayerError, Picture};
use wall_core::{Colour, Gradient};

/// So many points its longer side has. Between them the card goes evenly from one to the next.
const FINE: f32 = 256.0;

struct One {
    texture: wgpu::Texture,
    picture: Picture,
    size: [u32; 2],
    of: (Gradient, [f32; 2]),
}

/// One for each element that has one, in the order in which they are drawn: they can be others with every
/// picture, and then the same textures are written anew.
pub struct Gradients {
    card: Card,
    all: Vec<One>,
    used: usize,
}

impl Gradients {
    pub fn new(card: &Card) -> Gradients {
        Gradients {
            card: card.clone(),
            all: Vec::new(),
            used: 0,
        }
    }

    /// The next picture of the wall is drawn.
    pub fn begin(&mut self) {
        self.all.truncate(self.used);
        self.used = 0;
    }

    /// As it is for a place of this shape.
    pub fn next(&mut self, of: Gradient, shape: [f32; 2]) -> Result<Picture, LayerError> {
        let size = fine(shape);
        let now = (of, shape);
        let at = self.used;
        if self.all.get(at).is_none_or(|one| one.size != size) {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING.union(wgpu::TextureUsages::COPY_DST);
            let texture = self.card.target("a gradient", FORMAT, size, usage);
            write(&self.card, &texture, size, &painted(&now, size));
            let one = One {
                picture: Picture::new(&texture, size, Form::Opaque)?,
                texture,
                size,
                of: now,
            };
            self.all.truncate(at);
            self.all.push(one);
        }
        let one = &mut self.all[at];
        if one.of != now {
            write(&self.card, &one.texture, size, &painted(&now, size));
            one.of = now;
        }
        self.used += 1;
        Ok(one.picture.clone())
    }
}

/// So many points one of this shape has.
fn fine(shape: [f32; 2]) -> [u32; 2] {
    let scale = FINE / shape[0].max(shape[1]);
    shape.map(|side| (side * scale).ceil().clamp(1.0, FINE) as u32)
}

/// All points of it, in rows.
fn painted((of, shape): &(Gradient, [f32; 2]), size: [u32; 2]) -> Vec<u8> {
    let [width, height] = *shape;
    let (sin, cos) = of.turn.to_radians().sin_cos();
    // From the middle to where the colour is whole.
    let way = match of.round {
        true => width.max(height) / 2.0,
        false => (width * cos.abs() + height * sin.abs()) / 2.0,
    };
    let part = |right: f32, down: f32| match of.round {
        true => right.hypot(down) / way,
        false => (1.0 + (right * cos + down * sin) / way) / 2.0,
    };
    let (Colour(from), Colour(to)) = (of.from, of.to);
    let middle = |at: u32, side: usize| ((at as f32 + 0.5) / size[side] as f32 - 0.5) * shape[side];
    let rows = (0..size[1]).map(|row| middle(row, 1));
    let points = rows.flat_map(|down| (0..size[0]).map(move |at| (middle(at, 0), down)));
    let colours = points.flat_map(|(right, down)| {
        let part = part(right, down).clamp(0.0, 1.0);
        let mixed = |at: usize| {
            let [from, to] = [from[at], to[at]].map(f32::from);
            (from + (to - from) * part).round() as u8
        };
        [mixed(0), mixed(1), mixed(2), 255]
    });
    colours.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The red of each point of one from black to red.
    fn reds(turn: f32, round: bool, shape: [f32; 2], size: [u32; 2]) -> Vec<u8> {
        let of = Gradient {
            from: Colour([0; 3]),
            to: Colour([255, 0, 0]),
            turn,
            round,
        };
        let all = painted(&(of, shape), size);
        let points: Vec<&[u8]> = all.chunks(4).collect();
        assert!(points.iter().all(|one| one[1..] == [0, 0, 255]));
        points.iter().map(|one| one[0]).collect()
    }

    #[test]
    fn its_longer_side_is_as_fine_as_it_can_be() {
        assert_eq!(fine([2580.0, 360.0]), [256, 36]);
        assert_eq!(fine([100.0, 400.0]), [64, 256]);
        assert_eq!(fine([0.5, 9000.0]), [1, 256]);
    }

    #[test]
    fn the_same_texture_is_written_anew_as_long_as_it_has_the_size() {
        let card = Card::with(wgpu::Features::empty()).expect("a card");
        let mut all = Gradients::new(&card);
        let of = |turn| Gradient {
            from: Colour([0; 3]),
            to: Colour([255; 3]),
            turn,
            round: false,
        };
        let mut next = |turn, shape| {
            all.begin();
            all.next(of(turn), shape).unwrap();
            (all.all[0].texture.clone(), all.all[0].size)
        };
        let (first, _) = next(0.0, [200.0, 100.0]);
        assert_eq!(next(90.0, [200.0, 100.0]), (first.clone(), [256, 128]));
        let (other, size) = next(90.0, [100.0, 200.0]);
        assert_eq!(size, [128, 256]);
        assert_ne!(other, first);
    }

    #[test]
    fn it_goes_over_all_of_the_place_whichever_way_it_goes() {
        let shape = [400.0, 200.0];
        let half = |red: u8| (127..=128).contains(&red);
        assert_eq!(reds(0.0, false, shape, [4, 1]), [32, 96, 159, 223]);
        assert_eq!(reds(180.0, false, shape, [4, 1]), [223, 159, 96, 32]);
        assert_eq!(reds(90.0, false, shape, [1, 4]), [32, 96, 159, 223]);
        // From corner to corner: the other two are in the middle.
        let corners = reds(45.0, false, [200.0; 2], [2, 2]);
        assert!(half(corners[1]) && half(corners[2]), "{corners:?}");
        assert_eq!([corners[0], corners[3]], [64, 191]);
    }

    #[test]
    fn a_round_one_is_a_circle_that_reaches_the_ends_of_the_longer_side() {
        let found = reds(0.0, true, [400.0, 200.0], [4, 2]);
        // 50 to the right and 50 down of the middle is 71 of 200.
        assert_eq!(found[1..3], [90, 90]);
        // 150 and 50 is 158 of 200.
        assert_eq!([found[0], found[3]], [202, 202]);
        assert_eq!(found[..4], found[4..]);
        // Beyond the circle it stays as it is there.
        assert_eq!(reds(0.0, true, [200.0; 2], [20, 20])[0], 255);
    }
}
