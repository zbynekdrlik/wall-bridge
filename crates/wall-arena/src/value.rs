//! A number of a composition, and how it goes by itself.

use crate::xml::{child, children, said, setting};
use roxmltree::Node;
use wall_core::{How, Move, Moved, Of, Place};

/// A part of a movement that is not straight becomes so many straight ones.
const LEGS: usize = 8;
/// Arena keeps times that were meant to be the same with so much beside them.
const SAME: f32 = 1e-3;

#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    /// As it stands.
    pub now: f32,
    pub goes: Option<Goes>,
}

/// From one number to another, in so many seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Goes {
    pub from: f32,
    pub to: f32,
    time: f32,
    how: How,
    smooth: bool,
    path: Vec<[f32; 2]>,
}

/// A point of an envelope: after which part of the time it is where, and how it comes there from the
/// point before.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    time: f32,
    way: f32,
    curve: u32,
}

impl Value {
    pub fn of(now: f32) -> Value {
        Value { now, goes: None }
    }

    /// Of an effect or anything else that has settings. `usual` counts when nothing is said, and `range`
    /// is where the number goes when it is not said from where to where.
    pub fn read(node: Node, name: &str, usual: f32, range: [f32; 2]) -> Value {
        let Some(one) = setting(node, name) else {
            return Value::of(usual);
        };
        Value::written(one, usual, range)
    }

    /// Of the number itself.
    pub fn written(one: Node, usual: f32, range: [f32; 2]) -> Value {
        let now = one.attribute("value").or(one.attribute("default"));
        let now = now.and_then(|now| now.parse().ok()).unwrap_or(usual);
        Value {
            now,
            goes: goes(one, range),
        }
    }

    /// From where to where it goes, or the same twice.
    pub fn ends(&self) -> [f32; 2] {
        let goes = self.goes.as_ref();
        goes.map_or([self.now; 2], |goes| [goes.from, goes.to])
    }

    /// What is said of something that moves as if it stood still: the middle of its way when it goes there
    /// and back, or else its beginning.
    pub fn rest(&self) -> f32 {
        match &self.goes {
            Some(goes) if goes.how == How::Back => (goes.from + goes.to) / 2.0,
            Some(goes) => goes.from,
            None => self.now,
        }
    }

    /// The movement of this number, as one of what an element has. `by` makes that of it.
    pub fn moves(&self, of: Of, by: impl Fn(f32) -> f32) -> Option<Move> {
        let goes = self.goes.as_ref()?;
        Some(goes.moves(of, by(goes.from), by(goes.to)))
    }

    /// As often as another number, and so many times as much.
    pub fn times(mut self, by: f32) -> Value {
        self.now *= by;
        if let Some(goes) = &mut self.goes {
            goes.from *= by;
            goes.to *= by;
        }
        self
    }
}

impl Goes {
    /// From another number to another one at the same moments.
    pub fn moves(&self, of: Of, from: f32, to: f32) -> Move {
        Move {
            of,
            from,
            to,
            time: self.time,
            how: self.how,
            smooth: self.smooth,
            path: self.path.clone(),
        }
    }

    /// Another way in the same time.
    pub fn along(&self, path: Vec<[f32; 2]>) -> Goes {
        Goes {
            smooth: false,
            path,
            ..self.clone()
        }
    }

    /// How much of the way it has gone after a part of the time, both from 0 to 1.
    pub fn way(&self, part: f32) -> f32 {
        let one = Move {
            how: How::Once,
            time: 1.0,
            ..self.moves(Of::Right, 0.0, 1.0)
        };
        let place = Place::from([0.0, 0.0, 1.0, 1.0]);
        Moved::at(&[one], part.into()).place(&place).left
    }
}

fn goes(one: Node, range: [f32; 2]) -> Option<Goes> {
    let timeline = child(one, "PhaseSourceTimeline")?;
    let setting = |name| said(timeline, name).and_then(|said| said.parse::<f32>().ok());
    // 2 is on, 1 stands still and 0 is back.
    let is_back = match setting("PlayDirection").unwrap_or(2.0) as u32 {
        0 => true,
        1 => return None,
        _ => false,
    };
    let how = match setting("PlayMode").unwrap_or(0.0) as u32 {
        1 => How::Back,
        3 => How::Once,
        _ => How::Again,
    };
    let time = long(one, timeline)? / setting("Speed").unwrap_or(1.0);
    // Nobody can see how it goes when it is as quick as that, and without any speed it stands still.
    if !(0.05..=86_400.0).contains(&time) {
        return None;
    }
    let [from, to] = between(one, "startStop").unwrap_or(range);
    let mut points: Vec<Point> = one
        .descendants()
        .filter(|one| one.has_tag_name("point"))
        .filter_map(point)
        .collect();
    if points.len() < 2 {
        let straight = |at| Point {
            time: at,
            way: at,
            curve: 1,
        };
        points = [0.0, 1.0].map(straight).into();
    }
    let at = |way: f32| from + (to - from) * way;
    let (first, last) = (points[0], points[points.len() - 1]);
    let is_whole = same(first.time, 0.0) && same(last.time, 1.0);
    // Most go there and back, or only there, and then it can be said without a path.
    let plain = match points[..] {
        [_, there] if is_whole => Some(([first.way, there.way], time, how, there.curve)),
        [_, there, back]
            if is_whole
                && how == How::Again
                && same(there.time, 0.5)
                && same(back.way, first.way)
                && back.curve == there.curve =>
        {
            let ways = [first.way, there.way];
            Some((ways, time / 2.0, How::Back, there.curve))
        }
        _ => None,
    };
    if let Some((mut ways, time, how, curve)) = plain
        && let Some(smooth) = is_smooth(curve)
    {
        // There and back is the same from behind.
        if is_back && points.len() == 2 {
            ways.reverse();
        }
        return Some(Goes {
            from: at(ways[0]),
            to: at(ways[1]),
            time,
            how,
            smooth,
            path: Vec::new(),
        });
    }
    let mut path = straight(&points);
    if is_back {
        path.reverse();
        path.iter_mut().for_each(|[time, _]| *time = 1.0 - *time);
    }
    Some(Goes {
        from,
        to,
        time,
        how,
        smooth: false,
        path,
    })
}

fn same(one: f32, other: f32) -> bool {
    (-SAME..=SAME).contains(&(one - other))
}

/// How long the whole way takes, in seconds. Arena writes it twice, and that one counts which is not as it
/// was from the beginning. Where both were changed and the first one is in parts of a range, it is the one
/// beside it.
fn long(one: Node, timeline: Node) -> Option<f32> {
    let time = setting(timeline, "Max Distance")?;
    let number = |one: Node, name| one.attribute(name)?.parse::<f32>().ok();
    let source = child(one, "DurationSource");
    let beside = |name| number(source?, name);
    let usual = number(time, "default");
    let said = number(time, "value").or(usual)?;
    let Some(own) = beside("userDuration") else {
        return Some(said);
    };
    let scale = beside("scale").unwrap_or(1.0);
    let is_said_in_parts = (0.99..=1.01).contains(&(own * scale / said));
    let is_set = said > 0.0 && usual.is_some_and(|usual| usual != own);
    let is_part = scale != 1.0 && (is_said_in_parts || is_set);
    Some(match is_part || usual == Some(said) {
        true => own,
        false => said,
    })
}

/// From where to where.
pub fn between(one: Node, name: &str) -> Option<[f32; 2]> {
    let range = children(one, "ValueRange").find(|one| one.attribute("name") == Some(name))?;
    let side = |side| range.attribute(side)?.parse().ok();
    Some([side("min")?, side("max")?])
}

fn point(one: Node) -> Option<Point> {
    let side = |side| one.attribute(side)?.parse::<f32>().ok();
    Some(Point {
        time: side("x")?.clamp(0.0, 1.0),
        way: side("y")?.clamp(0.0, 1.0),
        curve: side("curve").unwrap_or(1.0) as u32,
    })
}

/// Whether it begins and ends slowly, None when it does only one of the two. All that do both look nearly
/// the same.
fn is_smooth(curve: u32) -> Option<bool> {
    match curve {
        0 | 1 => Some(false),
        2..=31 if curve % 3 == 1 => Some(true),
        _ => None,
    }
}

/// The same as a path of straight parts.
fn straight(points: &[Point]) -> Vec<[f32; 2]> {
    let mut path = vec![[points[0].time, points[0].way]];
    for both in points.windows(2) {
        let (before, next) = (both[0], both[1]);
        let is_bent = next.curve > 1 && !same(next.way, before.way);
        if next.curve == 33 {
            path.push([next.time, before.way]);
        } else if is_bent && !same(next.time, before.time) {
            path.extend((1..LEGS).map(|leg| {
                let part = leg as f32 / LEGS as f32;
                [
                    before.time + (next.time - before.time) * part,
                    before.way + (next.way - before.way) * eased(next.curve, part),
                ]
            }));
        }
        path.push([next.time, next.way]);
    }
    path
}

/// How much of the way is gone after a part of the time.
fn eased(curve: u32, part: f32) -> f32 {
    // They come in threes: slow at the beginning, at the end, and at both.
    let slow = |part: f32| match (curve + 1) / 3 {
        1 => part.powi(2),
        2 => part.powi(3),
        3 => 1.0 - (part * std::f32::consts::FRAC_PI_2).cos(),
        4 => 1.0 - (1.0 - part * part).max(0.0).sqrt(),
        5 => (10.0 * (part - 1.0)).exp2(),
        9 => part.powi(4),
        10 => part.powi(5),
        // Those that swing over the end or bounce from it go beyond what a path can say.
        _ => part,
    };
    match (curve + 1) % 3 {
        0 => slow(part),
        1 => 1.0 - slow(1.0 - part),
        _ if (..0.5).contains(&part) => slow(2.0 * part) / 2.0,
        _ => 1.0 - slow(2.0 - 2.0 * part) / 2.0,
    }
}

#[cfg(test)]
impl Goes {
    /// Straight on.
    pub fn new(from: f32, to: f32, time: f32, how: How) -> Goes {
        Goes {
            from,
            to,
            time,
            how,
            smooth: false,
            path: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roxmltree::Document;

    /// A number that goes from 10 to 50 in four seconds, with these settings and points.
    fn number(settings: &[(&str, f32)], points: &[[f32; 3]]) -> Value {
        let settings = settings
            .iter()
            .map(|(name, value)| format!(r#"<Param name="{name}" value="{value}"/>"#));
        let points = points
            .iter()
            .map(|[x, y, curve]| format!(r#"<point x="{x}" y="{y}" curve="{curve}"/>"#));
        let text = format!(
            r#"<Params><ParamRange name="Scale" default="1" value="20">
                <DurationSource userDuration="10" scale="0.05"/>
                <PhaseSourceTimeline><Params name="Params">
                    <ParamRange name="Max Distance" value="4">
                        <ValueRange name="minMax" min="0" max="10"/></ParamRange>{}
                </Params></PhaseSourceTimeline>
                <BehaviourDouble><points>{}</points></BehaviourDouble>
                <ValueRange name="startStop" min="10" max="50"/>
            </ParamRange></Params>"#,
            settings.collect::<String>(),
            points.collect::<String>(),
        );
        let text = format!("<a>{text}</a>");
        let document = Document::parse(&text).unwrap();
        Value::read(document.root_element(), "Scale", 1.0, [0.0, 1.0])
    }

    /// Where it is at the beginning, after each quarter of the time, and just before its end.
    fn goes(value: &Value, time: f32) -> Vec<f32> {
        let one = value.moves(Of::Right, |number| number).unwrap();
        let moments = [0.0, 0.25, 0.5, 0.75, 0.999].map(|part| f64::from(time * part));
        let place = wall_core::Place::from([0.0, 0.0, 1.0, 1.0]);
        let at = |gone| wall_core::Moved::at(std::slice::from_ref(&one), gone).place(&place);
        moments.map(|gone| at(gone).left.round()).into()
    }

    #[test]
    fn a_number_without_a_movement_is_what_is_said_or_usual() {
        let text = r#"<a><Params><ParamRange name="Scale" default="100" value="90"/>
            <ParamRange name="Angle" default="45"/></Params></a>"#;
        let document = Document::parse(text).unwrap();
        let read = |name| Value::read(document.root_element(), name, 7.0, [0.0, 1.0]);
        assert_eq!(read("Scale"), Value::of(90.0));
        assert_eq!(read("Angle"), Value::of(45.0));
        assert_eq!(read("Spread"), Value::of(7.0));
        assert_eq!(read("Scale").moves(Of::Size, |number| number), None);
    }

    #[test]
    fn there_and_back_is_one_movement_in_half_of_the_time() {
        let points = [[0.0, 0.0, 33.0], [0.5, 1.0, 4.0], [1.0, 0.0, 4.0]];
        let value = number(&[], &points);
        assert_eq!(value.now, 20.0);
        let one = value.moves(Of::Size, |number| number / 10.0).unwrap();
        let wanted = Move {
            of: Of::Size,
            from: 1.0,
            to: 5.0,
            time: 2.0,
            how: How::Back,
            smooth: true,
            path: Vec::new(),
        };
        assert_eq!(one, wanted);
        // It is the same from behind.
        assert_eq!(number(&[("PlayDirection", 0.0)], &points), value);
        // What goes there and back with such a way goes it four times.
        let twice = number(&[("PlayMode", 1.0)], &points).goes.unwrap();
        assert_eq!((twice.how, twice.time), (How::Back, 4.0));
        assert!(!twice.path.is_empty());
        // Away from the middle it is another one.
        let points = [[0.0, 0.0, 33.0], [0.4, 1.0, 1.0], [1.0, 0.0, 1.0]];
        assert_eq!(
            goes(&number(&[], &points), 4.0),
            [10.0, 35.0, 43.0, 27.0, 10.0]
        );
    }

    #[test]
    fn a_way_that_is_not_all_of_the_time_stands_before_and_after_it() {
        let middle = number(&[], &[[0.25, 0.0, 1.0], [0.75, 1.0, 1.0]]);
        assert_eq!(goes(&middle, 4.0), [10.0, 10.0, 30.0, 50.0, 50.0]);
        let late = number(&[], &[[0.5, 0.0, 1.0], [1.0, 1.0, 1.0]]);
        assert_eq!(goes(&late, 4.0), [10.0, 10.0, 10.0, 30.0, 50.0]);
        let early = number(&[], &[[0.0, 0.0, 1.0], [0.5, 1.0, 1.0]]);
        assert_eq!(goes(&early, 4.0), [10.0, 30.0, 50.0, 50.0, 50.0]);
        // Where nothing happens, and where it jumps, there is nothing between two points.
        let path = |points: &[[f32; 3]]| number(&[], points).goes.unwrap().path;
        let stands = path(&[[0.0, 0.5, 1.0], [0.5, 0.5, 4.0], [1.0, 1.0, 1.0]]);
        assert_eq!(stands, [[0.0, 0.5], [0.5, 0.5], [1.0, 1.0]]);
        let jumps = path(&[
            [0.0, 0.0, 1.0],
            [0.5, 0.0, 1.0],
            [0.5, 1.0, 4.0],
            [1.0, 1.0, 1.0],
        ]);
        assert_eq!(jumps, [[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [1.0, 1.0]]);
    }

    #[test]
    fn a_number_goes_on_or_back_or_once_as_it_is_said() {
        let on = number(&[], &[]);
        assert_eq!(goes(&on, 4.0), [10.0, 20.0, 30.0, 40.0, 50.0]);
        let how = |mode| number(&[("PlayMode", mode)], &[]).goes.unwrap().how;
        assert_eq!([0.0, 1.0, 3.0].map(how), [How::Again, How::Back, How::Once]);
        let back = number(&[("PlayDirection", 0.0)], &[]);
        assert_eq!(goes(&back, 4.0), [50.0, 40.0, 30.0, 20.0, 10.0]);
        assert_eq!(number(&[("PlayDirection", 1.0)], &[]), Value::of(20.0));
        let quick = number(&[("Speed", 2.0)], &[]);
        assert_eq!(quick.goes.unwrap().time, 2.0);
        // So quick nobody sees it, and with no speed at all it stands where it is.
        assert_eq!(number(&[("Speed", 100.0)], &[]).goes, None);
        assert_eq!(number(&[("Speed", 0.0)], &[]), Value::of(20.0));
    }

    /// Recorded in Arena: a logo with these numbers went to one side in ten seconds.
    #[test]
    fn a_time_that_somebody_has_set_beside_counts_before_one_in_parts() {
        let time = |said: f32, usual: f32, own: f32, scale: f32| {
            let text = format!(
                r#"<a><Params><ParamRange name="Turn" value="1">
                    <DurationSource userDuration="{own}" scale="{scale}"/><PhaseSourceTimeline>
                    <Params><ParamRange name="Max Distance" default="{usual}" value="{said}"/></Params>
                </PhaseSourceTimeline></ParamRange></Params></a>"#
            );
            let document = Document::parse(&text).unwrap();
            let value = Value::read(document.root_element(), "Turn", 0.0, [0.0, 1.0]);
            value.goes.map(|goes| goes.time)
        };
        assert_eq!(time(0.02778, 2.0, 20.0, 0.00556), Some(20.0));
        assert_eq!(time(0.0809, 2.0, 30.0, 0.033), Some(30.0));
        // Here the one beside is as it was from the beginning, and the other one was measured.
        assert_eq!(time(4.0, 10.0, 10.0, 0.00556), Some(4.0));
        // Without parts both can be meant, and the nearer one is taken.
        assert_eq!(time(1.0, 2.0, 3.0, 1.0), Some(1.0));
    }

    #[test]
    fn a_time_in_parts_of_the_range_of_its_number_is_none() {
        let time = |said: f32, beside: &str| {
            let text = format!(
                r#"<a><Params><ParamRange name="Turn" value="1">{beside}<PhaseSourceTimeline>
                    <Params><ParamRange name="Max Distance" value="{said}"/></Params>
                </PhaseSourceTimeline></ParamRange></Params></a>"#
            );
            let document = Document::parse(&text).unwrap();
            let value = Value::read(document.root_element(), "Turn", 0.0, [0.0, 1.0]);
            value.goes.map(|goes| goes.time)
        };
        let beside = r#"<DurationSource userDuration="8" scale="0.00555"/>"#;
        assert_eq!(time(0.0444, beside), Some(8.0));
        assert_eq!(time(4.0, beside), Some(4.0));
        let whole = r#"<DurationSource userDuration="8" scale="1"/>"#;
        assert_eq!(time(8.0, whole), Some(8.0));
        assert_eq!(time(2.0, "<DurationSource/>"), Some(2.0));
        assert_eq!(time(2.0, ""), Some(2.0));
        // It stands still.
        assert_eq!(time(0.0, whole), None);
        // Nobody has changed the time here, but there.
        let usual = |beside: &str| {
            let text = format!(
                r#"<a><Params><ParamRange name="Turn" value="1">{beside}<PhaseSourceTimeline>
                    <Params><ParamRange name="Max Distance" default="2" value="2"/></Params>
                </PhaseSourceTimeline></ParamRange></Params></a>"#
            );
            let document = Document::parse(&text).unwrap();
            let value = Value::read(document.root_element(), "Turn", 0.0, [0.0, 1.0]);
            value.goes.map(|goes| goes.time)
        };
        assert_eq!(usual(r#"<DurationSource userDuration="45"/>"#), Some(45.0));
        assert_eq!(
            usual(r#"<DurationSource defaultDuration="4b"/>"#),
            Some(2.0)
        );
    }

    #[test]
    fn a_number_that_moves_has_its_place_on_its_way() {
        let goes = |how| Value {
            now: 1.0,
            goes: Some(Goes::new(10.0, 30.0, 4.0, how)),
        };
        assert_eq!(goes(How::Back).rest(), 20.0);
        assert_eq!(goes(How::Again).rest(), 10.0);
        assert_eq!(goes(How::Again).times(2.0).ends(), [20.0, 60.0]);
        assert_eq!(Value::of(3.0).times(2.0), Value::of(6.0));
        assert_eq!(Value::of(3.0).ends(), [3.0, 3.0]);
        let one = Goes {
            smooth: true,
            ..goes(How::Again).goes.unwrap()
        };
        assert_eq!([0.0, 0.5, 1.0].map(|part| one.way(part)), [0.0, 0.5, 1.0]);
        let late = one.along(vec![[0.5, 0.0], [1.0, 1.0]]);
        assert_eq!([0.5, 0.75, 1.0].map(|part| late.way(part)), [0.0, 0.5, 1.0]);
        // What is slow about it is in the new way.
        assert!(!late.smooth);
    }

    #[test]
    fn a_number_waits_and_jumps_where_its_points_say_so() {
        let points = [
            [0.0, 0.0, 33.0],
            [0.5, 0.0, 1.0],
            [0.5, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ];
        let value = number(&[], &points);
        assert_eq!(goes(&value, 4.0), [10.0, 10.0, 50.0, 50.0, 50.0]);
        let back = number(&[("PlayDirection", 0.0)], &points);
        assert_eq!(goes(&back, 4.0), [50.0, 50.0, 10.0, 10.0, 10.0]);
        // One that holds goes all the way at once.
        let held = number(&[], &[[0.0, 0.0, 1.0], [0.5, 1.0, 33.0], [1.0, 1.0, 1.0]]);
        assert_eq!(goes(&held, 4.0), [10.0, 10.0, 50.0, 50.0, 50.0]);
    }

    #[test]
    fn a_bent_way_is_made_of_straight_parts() {
        // Slow at the beginning, and then the same at the end.
        let slow = number(&[], &[[0.0, 0.0, 33.0], [1.0, 1.0, 2.0]]);
        assert_eq!(goes(&slow, 4.0), [10.0, 13.0, 20.0, 33.0, 50.0]);
        let late = number(&[], &[[0.0, 0.0, 33.0], [1.0, 1.0, 3.0]]);
        assert_eq!(goes(&late, 4.0), [10.0, 28.0, 40.0, 48.0, 50.0]);
        assert_eq!(slow.goes.unwrap().path.len(), LEGS + 1);
        // The same in the second half only.
        let second = number(&[], &[[0.0, 0.0, 1.0], [0.5, 0.5, 1.0], [1.0, 1.0, 2.0]]);
        assert_eq!(goes(&second, 4.0), [10.0, 20.0, 30.0, 35.0, 50.0]);
    }

    #[test]
    fn each_curve_has_its_own_way() {
        let round = |curve| [0.25, 0.5, 0.75].map(|part| (eased(curve, part) * 1000.0).round());
        for (curve, wanted) in [
            (1, [250.0, 500.0, 750.0]),
            (2, [63.0, 250.0, 563.0]),
            (3, [438.0, 750.0, 938.0]),
            (4, [125.0, 500.0, 875.0]),
            (5, [16.0, 125.0, 422.0]),
            (8, [76.0, 293.0, 617.0]),
            (12, [661.0, 866.0, 968.0]),
            (14, [6.0, 31.0, 177.0]),
            (26, [4.0, 63.0, 316.0]),
            (31, [16.0, 500.0, 984.0]),
            // What swings and bounces goes straight.
            (17, [250.0, 500.0, 750.0]),
            (24, [250.0, 500.0, 750.0]),
        ] {
            assert_eq!(round(curve), wanted, "{curve}");
        }
    }
}
