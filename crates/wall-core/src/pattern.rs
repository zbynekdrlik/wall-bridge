//! A picture that shows which panel is which, for people who stand before the stage.

use crate::{Across, Colour, Down, Element, Layout, Look, Panel, Place, Scene, Source, Style};

const STYLE: &str = "test";
/// Of a panel's shorter side: so far from its edges its name stands.
const ROOM: f32 = 0.12;
/// Of the circle of colours: two panels after each other get very different ones.
const TURN: f32 = 0.382;

impl Layout {
    /// Every panel with a colour and a name of its own, its size in points, and a white edge of two of its
    /// points: where an edge is missing, its place in the output is not right.
    pub fn pattern(&self, font: &str) -> (Scene, Look) {
        let panels = self.panels.iter().enumerate();
        let elements = panels.flat_map(|(number, panel)| parts(number, panel));
        let scene = Scene {
            name: "Testovací obraz".into(),
            fade: 0.0,
            order: 0,
            layer: String::new(),
            elements: elements.collect(),
        };
        let style = Style {
            font: font.into(),
            size: self.size[1],
            colour: Colour([255; 3]),
            outline: None,
            shadow: None,
            across: Across::Middle,
            down: Down::Middle,
            line: 1.1,
            spacing: 0.0,
            capitals: false,
            firm: false,
        };
        let look = Look {
            seam: 0.0,
            styles: [(STYLE.into(), style)].into(),
        };
        (scene, look)
    }
}

fn parts(number: usize, panel: &Panel) -> [Element; 5] {
    let Place {
        left,
        top,
        width,
        height,
        ..
    } = panel.place;
    let points = panel.to.first().map(|to| [to.at.width, to.at.height]);
    let [across, down] = points.unwrap_or([width, height]);
    // Two points of the panel, in those of the stage.
    let [side, above] = [2.0 * width / across, 2.0 * height / down];
    let part = |what: &str, source: Source, place: [f32; 4]| Element {
        on: vec![panel.name.clone()],
        ..Element::new(format!("{} {what}", panel.name), source, Place::from(place))
    };
    let white = || Source::Colour(Colour([255; 3]));
    let inner = [
        left + side,
        top + above,
        width - 2.0 * side,
        height - 2.0 * above,
    ];
    let [middle, centre] = [left + width / 2.0, top + height / 2.0];
    // On a tall one it is read from below.
    let is_tall = height > 1.5 * width;
    let [long, short] = if is_tall {
        [height, width]
    } else {
        [width, height]
    };
    let room = ROOM * short;
    let [long, short] = [long - 2.0 * room, short - 2.0 * room];
    let words = format!("{}\n{across:.0}×{down:.0}", panel.name);
    let mut name = part(
        "meno",
        Source::Text(words),
        [middle - long / 2.0, centre - short / 2.0, long, short],
    );
    name.style = Some(STYLE.into());
    if let Some(place) = &mut name.place
        && is_tall
    {
        place.turn = -90.0;
    }
    [
        part("okraj", white(), [left, top, width, height]),
        part("plocha", Source::Colour(shade(number)), inner),
        part(
            "zvislá čiara",
            white(),
            [middle - side / 2.0, top, side, height],
        ),
        part(
            "vodorovná čiara",
            white(),
            [left, centre - above / 2.0, width, above],
        ),
        name,
    ]
}

/// The colour by which the panel with this number is known: a dark one, so that its name can be read on it.
pub fn shade(number: usize) -> Colour {
    let turn = number as f32 * TURN;
    Colour([0.0, 1.0 / 3.0, 2.0 / 3.0].map(|of| {
        let wave = ((turn + of) * std::f32::consts::TAU).cos();
        (72.0 + 62.0 * wave) as u8
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_has_its_own_colour_and_says_its_name_and_its_points() {
        let mut layout = Layout::default();
        // Three times as fine as the stage across, and twice down; it hangs as a tall stripe.
        layout.panels[1].place = Place::from([1000.0, 10.0, 100.0, 300.0]);
        layout.panels[1].to[0].at = Place::from([900.0, 0.0, 300.0, 150.0]);
        let (scene, look) = layout.pattern("a.ttf");
        assert_eq!(scene.check(&look, &layout), []);
        let of = |panel: usize| &scene.elements[panel * 5..][..5];
        let colours: Vec<_> = (0..3).map(|panel| &of(panel)[1].source).collect();
        assert!(colours[0] != colours[1] && colours[1] != colours[2] && colours[0] != colours[2]);
        for (panel, one) in layout.panels.iter().enumerate() {
            assert!(of(panel).iter().all(|part| part.on == [one.name.clone()]));
        }
        let text = |panel: usize| &of(panel)[4];
        assert_eq!(text(0).source, Source::Text("vľavo\n860×360".into()));
        assert_eq!(text(1).source, Source::Text("stred\n300×150".into()));
        // Its edge is two points wide, and the name is turned around the middle.
        let place = |one: &Element| one.place.unwrap();
        let (inner, name) = (place(&of(1)[1]), place(text(1)));
        assert!((inner.left - 1000.0 - 2.0 / 3.0).abs() < 1e-3 && inner.top == 14.0);
        assert!((inner.width - 100.0 + 4.0 / 3.0).abs() < 1e-3 && inner.height == 292.0);
        assert_eq!((name.turn, place(text(0)).turn), (-90.0, 0.0));
        assert_eq!(
            [name.left + name.width / 2.0, name.top + name.height / 2.0],
            [1050.0, 160.0]
        );
        assert!(name.width > 2.0 * name.height);
    }

    #[test]
    fn the_edge_and_the_cross_are_two_points_wide_and_the_name_has_room_around_it() {
        let parts_of = |place: [f32; 4], points: [f32; 2]| {
            let mut panel = Layout::default().panels.remove(0);
            panel.place = Place::from(place);
            panel.to[0].at = Place::from([0.0, 0.0, points[0], points[1]]);
            parts(1, &panel)
        };
        let places = |parts: &[Element]| {
            let places = parts.iter().map(|part| part.place.unwrap());
            places
                .map(|one| ([one.left, one.top, one.width, one.height], one.turn))
                .collect::<Vec<_>>()
        };
        // Two points of it are 3 across on the stage, and 5 down.
        let all = parts_of([10.0, 20.0, 600.0, 400.0], [400.0, 160.0]);
        assert_eq!(
            places(&all),
            [
                ([10.0, 20.0, 600.0, 400.0], 0.0),
                ([13.0, 25.0, 594.0, 390.0], 0.0),
                ([308.5, 20.0, 3.0, 400.0], 0.0),
                ([10.0, 217.5, 600.0, 5.0], 0.0),
                // 48 on each side of the name.
                ([58.0, 68.0, 504.0, 304.0], 0.0),
            ]
        );
        let white = Source::Colour(Colour([255; 3]));
        assert_eq!([0, 2, 3].map(|part| &all[part].source), [&white; 3]);
        assert_eq!(all[1].source, Source::Colour(shade(1)));
        let name = |place, points| places(&parts_of(place, points)[4..])[0];
        // Turned it lies along the panel, and it is turned from half as high again as wide on.
        assert_eq!(
            name([0.0, 0.0, 100.0, 200.0], [100.0, 200.0]),
            ([-38.0, 62.0, 176.0, 76.0], -90.0)
        );
        assert_eq!(
            name([0.0, 0.0, 200.0, 300.0], [200.0, 300.0]),
            ([36.0, 36.0, 128.0, 228.0], 0.0)
        );
    }

    #[test]
    fn colours_go_around_the_circle_and_are_never_light() {
        let shades = [1, 2, 3].map(|number| shade(number).0);
        assert_eq!(shades, [[26, 58, 131], [77, 122, 15], [109, 10, 95]]);
    }
}
