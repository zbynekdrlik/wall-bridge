//! The pictures of layers that elements of other layers show.

use crate::{Piece, all, four, on, over, points};
use layers::{Cut, Layer, Picture, Window};
use wall_core::{Layout, OfLayer, Place, Shown, Source};

/// Where things are put together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Onto {
    /// As the panels show them.
    Outputs,
    /// A part of the stage, in this part of the picture of all outputs.
    Part { from: Place, to: Place },
}

/// A part of the stage with what one layer has there.
pub struct View<'a> {
    pub key: &'a str,
    /// On the stage, and in the picture of all outputs.
    pub from: Place,
    pub to: Place,
    /// None until it is drawn.
    pub picture: Option<Picture>,
}

/// All that are needed for one picture of the wall, each of them once.
pub struct Seen<'a> {
    pub views: Vec<View<'a>>,
}

/// Where such a picture is in the one that it was drawn into: there it begins in the first corner.
pub struct Its {
    /// On the stage.
    pub size: [f32; 2],
    /// So much of that one it has of each side.
    share: [f32; 2],
}

impl Its {
    /// The same part of it, in that one.
    pub fn part(&self, cut: Cut) -> Cut {
        let [width, height] = self.share;
        Cut {
            left: cut.left * width,
            top: cut.top * height,
            right: cut.right * width,
            bottom: cut.bottom * height,
        }
    }
}

fn part(layout: &Layout, of: &OfLayer) -> Place {
    let [width, height] = layout.size;
    Place::from(of.part.unwrap_or([0.0, 0.0, width, height]))
}

impl<'a> Seen<'a> {
    /// What these elements show. Each is as fine as the one of them needs it that shows it largest, and
    /// fits into the picture of all outputs.
    pub fn of(layout: &Layout, shown: &[Shown<'a>]) -> Seen<'a> {
        let room = all(layout);
        let mut seen = Seen { views: Vec::new() };
        for one in shown.iter().filter(|one| one.share > 0.0) {
            let Source::Layer(of) = &one.laid.element.source else {
                continue;
            };
            let from = part(layout, of);
            let most = (room.width / from.width).min(room.height / from.height);
            let [width, height] = points(layout, one.laid);
            let scale = (width / from.width).max(height / from.height).min(most);
            let long = |side: f32, most: f32| (side * scale).round().clamp(1.0, most);
            let to = [long(from.width, room.width), long(from.height, room.height)];
            let is_it = |view: &&mut View| view.key == of.key && view.from == from;
            let to = Place::from([0.0, 0.0, to[0], to[1]]);
            match seen.views.iter_mut().find(is_it) {
                Some(view) if view.to.width >= to.width => {}
                Some(view) => view.to = to,
                None => seen.views.push(View {
                    key: &of.key,
                    from,
                    to,
                    picture: None,
                }),
            }
        }
        seen
    }

    /// None when nothing is in that layer, and when it is not drawn yet.
    pub fn picture(&self, layout: &Layout, of: &OfLayer) -> Option<(Picture, Its)> {
        let from = part(layout, of);
        let is_it = |view: &&View| view.key == of.key && view.from == from;
        let view = self.views.iter().find(is_it)?;
        let room = all(layout);
        let its = Its {
            size: [from.width, from.height],
            share: [view.to.width / room.width, view.to.height / room.height],
        };
        Some((view.picture.clone()?, its))
    }
}

/// The order in which these layers are drawn: what others show is there before them. Where some show each
/// other, the one at the back is the first, and finds nothing there.
pub fn order(lanes: &[&[Shown]]) -> Vec<usize> {
    let mut rest: Vec<usize> = (0..lanes.len()).collect();
    let mut order = Vec::with_capacity(lanes.len());
    while !rest.is_empty() {
        let is_coming = |key: &str| rest.iter().any(|at| lanes[*at][0].layer == Some(key));
        let waits = |at: &usize| {
            let mut all = lanes[*at].iter().map(|one| &one.laid.element.source);
            all.any(|source| matches!(source, Source::Layer(of) if is_coming(&of.key)))
        };
        let next = rest.iter().position(|at| !waits(at)).unwrap_or(0);
        order.push(rest.remove(next));
    }
    order
}

/// What is seen of these in a part of the stage, from back to front. What is on some panels only, or laid
/// in the map of films, is where those are.
pub fn views(
    layout: &Layout,
    from: Place,
    to: Place,
    pieces: &[Piece],
) -> Vec<(Window, Vec<Layer>)> {
    let mut views: Vec<(Window, Vec<Layer>)> = Vec::new();
    let panels = layout.within(&from, [to.width, to.height]);
    let mut add = |from: Place, to: Place, layer: Layer| {
        let (from, to) = (four(from), four(to));
        views.push((Window { from, to }, vec![layer]));
    };
    for piece in pieces {
        let layer = &piece.layer;
        match piece.laid {
            Some(laid) if laid.is_mapped || !laid.on.is_empty() => {
                let is_on = |name: &String| laid.on.is_empty() || laid.on.contains(name);
                for panel in panels.iter().filter(|one| is_on(&one.panel.name)) {
                    let from = if laid.is_mapped {
                        panel.map
                    } else {
                        panel.from
                    };
                    add(from, panel.to, layer.clone());
                }
            }
            Some(_) => add(from, to, layer.clone()),
            // It is there already as it is here.
            None => {
                let whole = over(layer.picture.clone(), from, on(&to, &all(layout)));
                let blend = layer.blend;
                add(from, to, Layer { blend, ..whole });
            }
        }
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;
    use wall_core::{Element, Laid, Lies, Look, Moved};

    fn laid(key: &str, part: Option<[f32; 4]>, place: [f32; 4]) -> Laid {
        let place = Place::from(place);
        let of = OfLayer {
            key: key.into(),
            part,
        };
        Laid {
            element: Element::new("kópia", Source::Layer(of), place),
            of: "kópia".into(),
            place,
            is_mapped: false,
            on: Vec::new(),
            lies: Lies::Open,
        }
    }

    fn sizes(laid: &[Laid], share: f32) -> Vec<(String, [f32; 2])> {
        let look = Look::default();
        let shown: Vec<_> = { laid.iter() }
            .map(|laid| Shown {
                laid,
                layer: Some("hore"),
                look: &look,
                text: "",
                share,
                adds: false,
                size: 1.0,
                moved: Moved::default(),
                since: 0.0,
            })
            .collect();
        let seen = Seen::of(&Layout::default(), &shown);
        let views = seen.views.iter();
        views
            .map(|view| (view.key.to_owned(), [view.to.width, view.to.height]))
            .collect()
    }

    #[test]
    fn a_picture_is_as_fine_as_the_largest_that_shows_it_and_there_is_one_for_all() {
        let part = Some([0.0, 0.0, 400.0, 100.0]);
        let small = laid("a", part, [0.0, 0.0, 200.0, 50.0]);
        let large = laid("a", part, [0.0, 0.0, 800.0, 100.0]);
        let one = |size| vec![("a".to_owned(), size)];
        assert_eq!(sizes(std::slice::from_ref(&small), 1.0), one([200.0, 50.0]));
        for both in [[small.clone(), large.clone()], [large, small.clone()]] {
            assert_eq!(sizes(&both, 1.0), one([800.0, 200.0]));
        }
        let others = [laid("b", part, [0.0; 4]), laid("a", None, [0.0; 4])];
        assert_eq!(sizes(&others, 1.0).len(), 2);
        // Nobody sees it.
        assert_eq!(sizes(&[small], 0.0), []);
    }

    #[test]
    fn a_picture_is_never_larger_than_there_is_room_for() {
        let huge = laid(
            "a",
            Some([0.0, 0.0, 100.0, 100.0]),
            [0.0, 0.0, 2580.0, 360.0],
        );
        assert_eq!(sizes(&[huge], 1.0)[0].1, [360.0, 360.0]);
        let whole = laid(
            "a",
            Some([0.0, 0.0, 9000.0, 9000.0]),
            [0.0, 0.0, 2580.0, 360.0],
        );
        assert_eq!(sizes(&[whole], 1.0)[0].1, [360.0, 360.0]);
        // One that is wide and low has no room to the side before it has none down.
        let wide = laid(
            "a",
            Some([0.0, 0.0, 1000.0, 10.0]),
            [0.0, 0.0, 2580.0, 360.0],
        );
        assert_eq!(sizes(&[wide], 1.0)[0].1, [2580.0, 26.0]);
    }

    #[test]
    fn a_part_of_a_picture_is_a_part_of_what_it_was_drawn_into() {
        let its = Its {
            size: [100.0, 100.0],
            share: [0.5, 0.25],
        };
        let part = its.part(Cut {
            left: 0.25,
            top: 0.5,
            right: 0.75,
            bottom: 1.0,
        });
        let sides = [part.left, part.top, part.right, part.bottom];
        assert_eq!(sides, [0.125, 0.125, 0.375, 0.25]);
    }
}
