//! Where boxes on a picture go with a mouse, and which of them is meant.

use wall_core::Place;

/// So much of a box stays on an open ground.
const LEFT: f32 = 20.0;

/// Which of these is meant by a press on this spot. The one that is chosen stays so; of several the
/// smallest, which could not be reached otherwise; and beside all of them the nearest within `reach`.
pub fn hit<I: Copy + PartialEq>(
    parts: &[(I, Place)],
    chosen: Option<I>,
    [x, y]: [f32; 2],
    reach: f32,
) -> Option<I> {
    let away = |place: &Place| {
        let [x, y] = upright(place, [x, y]);
        let across = (place.left - x).max(x - place.left - place.width);
        let down = (place.top - y).max(y - place.top - place.height);
        across.max(down).max(0.0)
    };
    let within = || parts.iter().filter(|(_, place)| away(place) == 0.0);
    let same = within().find(|(id, _)| Some(*id) == chosen);
    let area = |place: &Place| place.width * place.height;
    let smallest = || within().min_by(|(_, one), (_, other)| area(one).total_cmp(&area(other)));
    let near = || {
        let near = parts.iter().filter(|(_, place)| away(place) <= reach);
        near.min_by(|(_, one), (_, other)| away(one).total_cmp(&away(other)))
    };
    same.or_else(smallest).or_else(near).map(|(id, _)| *id)
}

/// How far from here one of these `sides` meets one of the `lines`, when that is not farther than `reach`.
fn nearest(sides: &[f32], lines: &[f32], reach: f32) -> Option<f32> {
    let ways = sides
        .iter()
        .flat_map(|side| lines.iter().map(move |line| line - side));
    let near = ways.filter(|way| way.abs() <= reach);
    near.min_by(|one, other| one.abs().total_cmp(&other.abs()))
}

/// The lines that others make on the picture, across and down.
fn lines(others: &[Place], size: [f32; 2]) -> [Vec<f32>; 2] {
    let across = others
        .iter()
        .flat_map(|one| [one.left, one.left + one.width]);
    let down = others
        .iter()
        .flat_map(|one| [one.top, one.top + one.height]);
    [
        across.chain([0.0, size[0]]).collect(),
        down.chain([0.0, size[1]]).collect(),
    ]
}

/// What boxes lie on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub size: [f32; 2],
    /// What lies partly beside it is right too.
    pub is_open: bool,
}

/// It goes by so much, on whole points, and holds on to the edges of others. It keeps within the ground, or
/// a little of it does when that is open.
pub fn moved(
    was: Place,
    [by_x, by_y]: [f32; 2],
    others: &[Place],
    ground: Ground,
    reach: f32,
) -> Place {
    let size = ground.size;
    let [across, down] = lines(others, size);
    let go = |from: f32, long: f32, by: f32, lines: &[f32], end: f32| {
        let to = from + by;
        let held = nearest(&[to, to + long], lines, reach).map(|way| to + way);
        let to = held.unwrap_or_else(|| to.round());
        match ground.is_open {
            true => to.min(end - LEFT).max(LEFT - long),
            false => to.min(end - long).max(0.0),
        }
    };
    Place {
        left: go(was.left, was.width, by_x, &across, size[0]),
        top: go(was.top, was.height, by_y, &down, size[1]),
        ..was
    }
}

/// Its right lower corner goes by so much. One that lies turned grows on all sides: its middle stays where
/// it is, and its corner under the mouse.
pub fn sized(was: Place, by: [f32; 2], others: &[Place], ground: Ground, reach: f32) -> Place {
    if was.turn != 0.0 {
        let [by_x, by_y] = turned(by, -was.turn);
        let [width, height] = [was.width + 2.0 * by_x, was.height + 2.0 * by_y];
        return around(was, [width, height].map(|side| side.round().max(1.0)));
    }
    let ([by_x, by_y], size) = (by, ground.size);
    let [across, down] = lines(others, size);
    let go = |from: f32, long: f32, by: f32, lines: &[f32], end: f32| {
        let to = from + long + by;
        let held = nearest(&[to], lines, reach).map(|way| to + way);
        let to = held.unwrap_or_else(|| to.round());
        let end = if ground.is_open {
            f32::MAX
        } else {
            end.max(from + long)
        };
        (to.min(end) - from).max(1.0)
    };
    Place {
        width: go(was.left, was.width, by_x, &across, size[0]),
        height: go(was.top, was.height, by_y, &down, size[1]),
        ..was
    }
}

/// As large as this, around the same middle.
pub fn around(was: Place, [width, height]: [f32; 2]) -> Place {
    Place {
        left: was.left + (was.width - width) / 2.0,
        top: was.top + (was.height - height) / 2.0,
        width,
        height,
        ..was
    }
}

/// A way that is turned by so many degrees with the clock.
pub fn turned([x, y]: [f32; 2], degrees: f32) -> [f32; 2] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

/// Where a spot would be if the box did not lie turned.
pub fn upright(place: &Place, [x, y]: [f32; 2]) -> [f32; 2] {
    let middle = [
        place.left + place.width / 2.0,
        place.top + place.height / 2.0,
    ];
    let [x, y] = turned([x - middle[0], y - middle[1]], -place.turn);
    [middle[0] + x, middle[1] + y]
}

/// The same with the shape that it had: as large as the side that grew more.
pub fn in_shape(was: Place, now: Place) -> Place {
    let by = (now.width / was.width).max(now.height / was.height);
    let [width, height] = [was.width * by, was.height * by];
    match was.turn == 0.0 {
        true => Place {
            width,
            height,
            ..was
        },
        false => around(was, [width, height]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four(place: Place) -> [f32; 4] {
        [place.left, place.top, place.width, place.height]
    }

    #[test]
    fn a_press_means_what_people_see_there() {
        let all = [
            ('a', Place::from([0.0, 0.0, 100.0, 100.0])),
            ('b', Place::from([40.0, 40.0, 20.0, 20.0])),
            ('c', Place::from([300.0, 0.0, 10.0, 10.0])),
        ];
        let hit = |chosen, at| hit(&all, chosen, at, 12.0);
        assert_eq!(hit(None, [10.0, 10.0]), Some('a'));
        assert_eq!(hit(None, [50.0, 50.0]), Some('b'));
        assert_eq!(hit(Some('a'), [50.0, 50.0]), Some('a'));
        assert_eq!(hit(None, [290.0, 15.0]), Some('c'));
        assert_eq!(hit(None, [200.0, 50.0]), None);
    }

    #[test]
    fn a_panel_holds_on_to_the_edges_of_others_and_stays_on_the_stage() {
        let (one, other) = (
            Place::from([0.0, 0.0, 100.0, 50.0]),
            Place::from([300.0, 20.0, 50.0, 50.0]),
        );
        let ground = Ground {
            size: [1000.0, 200.0],
            is_open: false,
        };
        let go = |by| four(moved(one, by, &[other], ground, 6.0));
        // Its right side to the left one of the other, its upper side to the upper one.
        assert_eq!(go([204.0, 16.0]), [200.0, 20.0, 100.0, 50.0]);
        assert_eq!(go([150.4, 81.6]), [150.0, 82.0, 100.0, 50.0]);
        assert_eq!(go([-50.0, 900.0]), [0.0, 150.0, 100.0, 50.0]);
        let grow = |by| four(sized(one, by, &[other], ground, 6.0));
        assert_eq!(grow([197.0, 24.0]), [0.0, 0.0, 300.0, 70.0]);
        assert_eq!(grow([20.3, 40.0]), [0.0, 0.0, 120.0, 90.0]);
        assert_eq!(grow([-500.0, 5000.0]), [0.0, 0.0, 1.0, 200.0]);
    }

    #[test]
    fn a_film_may_be_larger_than_the_wall_but_never_beside_it() {
        let film = Place::from([0.0, 0.0, 1000.0, 200.0]);
        let ground = Ground {
            size: [1000.0, 200.0],
            is_open: true,
        };
        let go = |by| four(moved(film, by, &[], ground, 6.0));
        assert_eq!(go([-300.0, 50.0]), [-300.0, 50.0, 1000.0, 200.0]);
        assert_eq!(go([-5000.0, 5000.0]), [-980.0, 180.0, 1000.0, 200.0]);
        assert_eq!(go([4.0, -5.0]), [0.0, 0.0, 1000.0, 200.0]);
        let grow = |by| four(sized(film, by, &[], ground, 6.0));
        assert_eq!(grow([600.4, 100.0]), [0.0, 0.0, 1600.0, 300.0]);
        assert_eq!(grow([3.0, -900.0]), [0.0, 0.0, 1000.0, 1.0]);
    }

    #[test]
    fn what_lies_turned_is_taken_as_it_is_seen() {
        // A quarter with the clock: it is seen from 40 to 60 across and from 0 to 100 down.
        let lies = Place {
            turn: 90.0,
            ..Place::from([0.0, 40.0, 100.0, 20.0])
        };
        let near = |one: [f32; 2], other: [f32; 2]| {
            (0..2).all(|side| (one[side] - other[side]).abs() < 0.001)
        };
        assert!(near(turned([1.0, 0.0], 90.0), [0.0, 1.0]));
        assert!(near(upright(&lies, [50.0, 90.0]), [90.0, 50.0]));
        assert_eq!(hit(&[('a', lies)], None, [50.0, 5.0], 0.0), Some('a'));
        assert_eq!(hit(&[('a', lies)], None, [5.0, 50.0], 0.0), None);
        let ground = Ground {
            size: [1000.0, 1000.0],
            is_open: true,
        };
        // Its right lower corner is seen on the left below. It goes down, and the box gets longer.
        let longer = sized(lies, [0.0, 10.0], &[], ground, 0.0);
        assert_eq!(
            (four(longer), longer.turn),
            ([-10.0, 40.0, 120.0, 20.0], 90.0)
        );
        let kept = in_shape(lies, longer);
        assert!(near([kept.width, kept.height], [120.0, 24.0]), "{kept:?}");
        assert!(near([kept.left, kept.top], [-10.0, 38.0]), "{kept:?}");
        let straight = Place { turn: 0.0, ..lies };
        let larger = Place {
            height: 30.0,
            ..straight
        };
        assert_eq!(four(in_shape(straight, larger)), [0.0, 40.0, 150.0, 30.0]);
    }
}
