//! What somebody does to a stage, without the page around it.

use wall_core::{Layout, Output, Panel, Place, Spot, To, Turn};

/// Something on a picture of the stage or of an output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Id {
    Panel(usize),
    Spot(usize),
    /// The points of a panel in an output: which panel, and which of its places there.
    To(usize, usize),
}

impl Id {
    pub fn panel(self) -> Option<usize> {
        match self {
            Id::Panel(panel) | Id::To(panel, _) => Some(panel),
            Id::Spot(_) => None,
        }
    }
}

/// None when it is not there any more.
pub fn place(stage: &Layout, id: Id) -> Option<Place> {
    match id {
        Id::Panel(panel) => Some(stage.panels.get(panel)?.place),
        Id::Spot(spot) => {
            let spot = stage.spots.get(spot)?;
            spot.place.or(spot.map)
        }
        Id::To(panel, to) => Some(stage.panels.get(panel)?.to.get(to)?.at),
    }
}

pub fn put(stage: &mut Layout, id: Id, place: Place) {
    match id {
        Id::Panel(panel) => {
            if let Some(panel) = stage.panels.get_mut(panel) {
                panel.place = place;
            }
        }
        Id::Spot(spot) => {
            if let Some(spot) = stage.spots.get_mut(spot) {
                // It has one of the two.
                let its = spot.place.as_mut().or(spot.map.as_mut());
                its.into_iter().for_each(|its| *its = place);
            }
        }
        Id::To(panel, to) => {
            let panel = stage.panels.get_mut(panel);
            if let Some(to) = panel.and_then(|panel| panel.to.get_mut(to)) {
                to.at = place;
            }
        }
    }
}

/// How the panel hangs, of which these are the points.
pub fn turn(stage: &Layout, panel: usize, to: usize) -> Turn {
    let to = stage.panels.get(panel).and_then(|panel| panel.to.get(to));
    to.map_or(Turn::NONE, |to| to.turn)
}

/// It hangs turned by so much with the clock.
pub fn hang(stage: &mut Layout, panel: usize, to: usize, degrees: f32) {
    let panel = stage.panels.get_mut(panel);
    let to = panel.and_then(|panel| panel.to.get_mut(to));
    if let (Some(to), Some(turn)) = (to, Turn::new(degrees)) {
        to.turn = turn;
    }
}

pub fn name(stage: &Layout, id: Id) -> Option<&str> {
    match id {
        Id::Spot(spot) => stage.spots.get(spot).map(|spot| spot.name.as_str()),
        Id::Panel(panel) | Id::To(panel, _) => {
            (stage.panels.get(panel)).map(|panel| panel.name.as_str())
        }
    }
}

fn is_taken(stage: &Layout, name: &str) -> bool {
    stage.groups.contains_key(name)
        || stage.panels.iter().any(|panel| panel.name == name)
        || stage.spots.iter().any(|spot| spot.name == name)
}

/// This name, or with a number behind it when there is such a one.
fn free(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names
        .find(|name| !is_taken(name))
        .expect("numbers do not end")
}

/// The groups know it by its new name too. False when the name is none, or another one has it.
pub fn rename(stage: &mut Layout, id: Id, to: &str) -> bool {
    let Some(was) = name(stage, id).map(str::to_owned) else {
        return false;
    };
    if to.is_empty() || (to != was && is_taken(stage, to)) {
        return false;
    }
    for member in stage.groups.values_mut().flatten() {
        if *member == was {
            to.clone_into(member);
        }
    }
    match id {
        Id::Spot(spot) => to.clone_into(&mut stage.spots[spot].name),
        Id::Panel(panel) | Id::To(panel, _) => to.clone_into(&mut stage.panels[panel].name),
    }
    true
}

pub fn remove(stage: &mut Layout, id: Id) {
    let gone = name(stage, id).map(str::to_owned);
    match id {
        Id::Panel(panel) if gone.is_some() => drop(stage.panels.remove(panel)),
        Id::Spot(spot) if gone.is_some() => drop(stage.spots.remove(spot)),
        Id::To(panel, to) => {
            let panel = stage.panels.get_mut(panel);
            if let Some(panel) = panel.filter(|panel| to < panel.to.len()) {
                panel.to.remove(to);
            }
            return;
        }
        _ => return,
    }
    for members in stage.groups.values_mut() {
        members.retain(|member| Some(member) != gone.as_ref());
    }
    stage.groups.retain(|_, members| !members.is_empty());
}

/// A panel is in this group from now on, or not any more.
pub fn join(stage: &mut Layout, group: &str, member: &str) {
    if let Some(members) = stage.groups.get_mut(group) {
        let before = members.len();
        members.retain(|one| one != member);
        if members.len() == before {
            members.push(member.into());
        } else if members.is_empty() {
            stage.groups.remove(group);
        }
    } else if !group.is_empty() && !is_taken(stage, group) {
        stage.groups.insert(group.into(), vec![member.into()]);
    }
}

/// Where in this output nothing is yet: as far up as there is room, and then as far to the left.
fn room(stage: &Layout, output: &Output, [width, height]: [f32; 2]) -> Option<Place> {
    let all = stage.panels.iter().flat_map(|panel| &panel.to);
    let taken: Vec<Place> = (all.filter(|to| to.output == output.name))
        .map(|to| to.at)
        .collect();
    let after = |end: fn(&Place) -> f32| {
        let mut ends: Vec<f32> = taken.iter().map(end).chain([0.0]).collect();
        ends.sort_by(f32::total_cmp);
        ends
    };
    let lefts = after(|place| place.left + place.width);
    let is_free = |place: &Place| {
        place.left + place.width <= output.size[0] as f32
            && place.top + place.height <= output.size[1] as f32
            && taken.iter().all(|one| {
                one.left >= place.left + place.width
                    || one.left + one.width <= place.left
                    || one.top >= place.top + place.height
                    || one.top + one.height <= place.top
            })
    };
    let tops = after(|place| place.top + place.height);
    let places = tops.iter().flat_map(|top| {
        let at = |left: &f32| Place::from([*left, *top, width, height]);
        lefts.iter().map(at)
    });
    places.into_iter().find(is_free)
}

/// The points of a panel go into this output too, where there is room, and as many as `size` if they fit.
pub fn feed(stage: &mut Layout, panel: usize, output: &str, size: [f32; 2]) {
    let Some(output) = stage.outputs.iter().find(|one| one.name == output) else {
        return;
    };
    let limits = output.size.map(|side| side as f32);
    let size = [0, 1].map(|side| size[side].round().clamp(1.0, limits[side]));
    let free = room(stage, output, size);
    let to = To {
        output: output.name.clone(),
        at: free.unwrap_or_else(|| Place::from([0.0, 0.0, size[0], size[1]])),
        turn: Turn::NONE,
    };
    if let Some(panel) = stage.panels.get_mut(panel) {
        panel.to.push(to);
    }
}

/// A new one in the middle of the stage, with as many points as it is large there.
pub fn add_panel(stage: &mut Layout) -> Id {
    let [width, height] = stage.size;
    let side = (width.min(height) / 2.0).round().max(1.0);
    let middle = [(width - side) / 2.0, (height - side) / 2.0].map(f32::round);
    let place = Place::from([middle[0], middle[1], side, side]);
    stage.panels.push(Panel {
        name: free("Panel", |name| is_taken(stage, name)),
        place,
        map: None,
        to: Vec::new(),
        brightness: 1.0,
        shape: Vec::new(),
    });
    let panel = stage.panels.len() - 1;
    let output = stage.outputs.iter().find(|output| !output.overview);
    if let Some(output) = output.map(|output| output.name.clone()) {
        feed(stage, panel, &output, [side, side]);
    }
    Id::Panel(panel)
}

/// The same panel once more, to the right of this one, with points of its own.
pub fn beside(stage: &mut Layout, panel: usize) -> Option<Id> {
    let mut new = stage.panels.get(panel)?.clone();
    let places = std::mem::take(&mut new.to);
    new.name = free(&new.name, |name| is_taken(stage, name));
    let right = new.place.left + new.place.width;
    let last = (stage.size[0] - new.place.width).max(0.0);
    new.place.left = right.min(last);
    new.map = None;
    stage.panels.push(new);
    let new = stage.panels.len() - 1;
    for to in places {
        feed(stage, new, &to.output, [to.at.width, to.at.height]);
        // It is the same panel, and hangs beside it as this one does.
        if let Some(last) = stage.panels[new].to.last_mut() {
            last.turn = to.turn;
        }
    }
    Some(Id::Panel(new))
}

pub fn add_spot(stage: &mut Layout) -> Id {
    let [width, height] = stage.size.map(|side| (side / 2.0).round());
    let place = Place::from([(width / 2.0).round(), (height / 2.0).round(), width, height]);
    stage.spots.push(Spot {
        name: free("Miesto", |name| is_taken(stage, name)),
        place: Some(place),
        map: None,
    });
    Id::Spot(stage.spots.len() - 1)
}

pub fn add_output(stage: &mut Layout) {
    let is_taken = |name: &str| stage.outputs.iter().any(|output| output.name == name);
    let output = Output {
        name: free("Výstup", is_taken),
        size: [1920, 1080],
        overview: false,
    };
    stage.outputs.push(output);
}

/// The panels go with it. False when the name is none, or another output has it.
pub fn rename_output(stage: &mut Layout, output: usize, name: &str) -> bool {
    let mut others = stage.outputs.iter().enumerate();
    if name.is_empty() || others.any(|(number, one)| number != output && one.name == name) {
        return false;
    }
    let Some(output) = stage.outputs.get_mut(output) else {
        return false;
    };
    let was = std::mem::replace(&mut output.name, name.into());
    for to in stage.panels.iter_mut().flat_map(|panel| &mut panel.to) {
        if to.output == was {
            name.clone_into(&mut to.output);
        }
    }
    true
}

pub fn remove_output(stage: &mut Layout, output: usize) {
    if output < stage.outputs.len() {
        let gone = stage.outputs.remove(output).name;
        for panel in &mut stage.panels {
            panel.to.retain(|to| to.output != gone);
        }
    }
}

/// Which of these is meant by a press on this spot. The one that is chosen stays so; of several the
/// smallest, which could not be reached otherwise; and beside all of them the nearest within `reach`.
pub fn hit(parts: &[(Id, Place)], chosen: Option<Id>, [x, y]: [f32; 2], reach: f32) -> Option<Id> {
    let away = |place: &Place| {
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

/// It goes by so much, on whole points, keeps within the picture and holds on to the edges of others.
pub fn moved(
    was: Place,
    [by_x, by_y]: [f32; 2],
    others: &[Place],
    size: [f32; 2],
    reach: f32,
) -> Place {
    let [across, down] = lines(others, size);
    let go = |from: f32, long: f32, by: f32, lines: &[f32], end: f32| {
        let to = from + by;
        let held = nearest(&[to, to + long], lines, reach).map(|way| to + way);
        let to = held.unwrap_or_else(|| to.round());
        to.min(end - long).max(0.0)
    };
    Place {
        left: go(was.left, was.width, by_x, &across, size[0]),
        top: go(was.top, was.height, by_y, &down, size[1]),
        ..was
    }
}

/// Its right lower corner goes by so much.
pub fn sized(
    was: Place,
    [by_x, by_y]: [f32; 2],
    others: &[Place],
    size: [f32; 2],
    reach: f32,
) -> Place {
    let [across, down] = lines(others, size);
    let go = |from: f32, long: f32, by: f32, lines: &[f32], end: f32| {
        let to = from + long + by;
        let held = nearest(&[to], lines, reach).map(|way| to + way);
        let to = held.unwrap_or_else(|| to.round());
        (to.min(end.max(from + long)) - from).max(1.0)
    };
    Place {
        width: go(was.left, was.width, by_x, &across, size[0]),
        height: go(was.top, was.height, by_y, &down, size[1]),
        ..was
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four(place: Place) -> [f32; 4] {
        [place.left, place.top, place.width, place.height]
    }

    #[test]
    fn a_new_name_goes_into_the_groups_too() {
        let mut stage = Layout::default();
        join(&mut stage, "krídla", "vľavo");
        join(&mut stage, "krídla", "vpravo");
        assert!(rename(&mut stage, Id::Panel(0), "ľavé krídlo"));
        assert_eq!(stage.groups["krídla"], ["ľavé krídlo", "vpravo"]);
        for (name, is_good) in [
            ("stred", false),
            ("krídla", false),
            ("", false),
            ("ľavé krídlo", true),
        ] {
            assert_eq!(rename(&mut stage, Id::To(0, 0), name), is_good, "{name}");
        }
        assert!(!rename(&mut stage, Id::Panel(9), "nič"));
        assert_eq!(stage.check(), []);
        // What is gone is in no group, and a group of nothing is none.
        remove(&mut stage, Id::Panel(0));
        assert_eq!(stage.groups["krídla"], ["vpravo"]);
        join(&mut stage, "krídla", "vpravo");
        assert!(stage.groups.is_empty());
        join(&mut stage, "stred", "vpravo");
        assert!(stage.groups.is_empty(), "a panel has this name");
    }

    #[test]
    fn a_panel_beside_another_gets_points_of_its_own() {
        let mut stage = Layout {
            size: [5000.0, 360.0],
            ..Layout::default()
        };
        stage.outputs[0].size = [2580, 720];
        // It hangs with its left side above.
        hang(&mut stage, 2, 0, -270.0);
        hang(&mut stage, 2, 0, f32::NAN);
        hang(&mut stage, 2, 1, 5.0);
        // The row is full, so it goes below it.
        assert_eq!(beside(&mut stage, 2), Some(Id::Panel(3)));
        assert_eq!(
            [2, 3, 1].map(|one| turn(&stage, one, 0).degrees()),
            [90.0, 90.0, 0.0]
        );
        assert_eq!(turn(&stage, 2, 1), Turn::NONE);
        assert_eq!(stage.panels[3].name, "vpravo 2");
        assert_eq!(four(stage.panels[3].place), [2580.0, 0.0, 860.0, 360.0]);
        assert_eq!(four(stage.panels[3].to[0].at), [0.0, 360.0, 860.0, 360.0]);
        assert_eq!(beside(&mut stage, 2), Some(Id::Panel(4)));
        assert_eq!(stage.panels[4].name, "vpravo 3");
        assert_eq!(four(stage.panels[4].to[0].at), [860.0, 360.0, 860.0, 360.0]);
        assert_eq!(beside(&mut stage, 9), None);
        remove(&mut stage, Id::Panel(3));
        remove(&mut stage, Id::Panel(3));
        assert_eq!(stage.panels.len(), 3);
        remove(&mut stage, Id::To(1, 0));
        remove(&mut stage, Id::To(1, 0));
        // Where the middle one was there is room now.
        feed(&mut stage, 1, "stena", [400.0, 200.0]);
        assert_eq!(four(stage.panels[1].to[0].at), [860.0, 0.0, 400.0, 200.0]);
        feed(&mut stage, 1, "iný", [400.0, 200.0]);
        assert_eq!(stage.panels[1].to.len(), 1);
        assert_eq!(stage.check(), []);
    }

    #[test]
    fn new_things_can_be_saved_as_they_are() {
        let mut stage = Layout::default();
        add_output(&mut stage);
        add_output(&mut stage);
        assert_eq!(
            [&stage.outputs[1].name, &stage.outputs[2].name],
            ["Výstup", "Výstup 2"]
        );
        let panel = add_panel(&mut stage);
        let spot = add_spot(&mut stage);
        assert_eq!(
            (name(&stage, panel), name(&stage, spot)),
            (Some("Panel"), Some("Miesto"))
        );
        assert_eq!(stage.check(), []);
        // The output is full, so it lies over others, where somebody sees it.
        assert_eq!(
            place(&stage, Id::To(3, 0)).map(four),
            Some([0.0, 0.0, 180.0, 180.0])
        );
        feed(&mut stage, 3, "Výstup", [4000.0, 20.4]);
        assert_eq!(
            place(&stage, Id::To(3, 1)).map(four),
            Some([0.0, 0.0, 1920.0, 20.0])
        );

        assert!(rename_output(&mut stage, 1, "LED"));
        assert!(rename_output(&mut stage, 1, "LED"));
        assert!(!rename_output(&mut stage, 1, "stena") && !rename_output(&mut stage, 1, ""));
        assert_eq!(stage.panels[3].to[1].output, "LED");
        remove_output(&mut stage, 1);
        remove_output(&mut stage, 7);
        assert_eq!((stage.outputs.len(), stage.panels[3].to.len()), (2, 1));
        remove(&mut stage, spot);
        assert_eq!(place(&stage, spot), None);
        assert_eq!(stage.check(), []);
    }

    #[test]
    fn what_is_put_somewhere_is_there() {
        let mut stage = Layout::default();
        add_spot(&mut stage);
        stage.spots.push(Spot {
            name: "logo".into(),
            place: None,
            map: Some(Place::from([0.0, 0.0, 5.0, 5.0])),
        });
        let to = Place::from([1.0, 2.0, 3.0, 4.0]);
        for id in [
            Id::Panel(1),
            Id::Spot(0),
            Id::Spot(1),
            Id::To(2, 0),
            Id::To(2, 7),
        ] {
            put(&mut stage, id, to);
            let is_there = id != Id::To(2, 7);
            assert_eq!(place(&stage, id), is_there.then_some(to), "{id:?}");
        }
        assert_eq!((stage.spots[1].place, stage.spots[1].map), (None, Some(to)));
    }

    #[test]
    fn a_press_means_what_people_see_there() {
        let all = [
            (Id::Panel(0), Place::from([0.0, 0.0, 100.0, 100.0])),
            (Id::Panel(1), Place::from([40.0, 40.0, 20.0, 20.0])),
            (Id::Spot(0), Place::from([300.0, 0.0, 10.0, 10.0])),
        ];
        let hit = |chosen, at| hit(&all, chosen, at, 12.0);
        assert_eq!(hit(None, [10.0, 10.0]), Some(Id::Panel(0)));
        assert_eq!(hit(None, [50.0, 50.0]), Some(Id::Panel(1)));
        assert_eq!(hit(Some(Id::Panel(0)), [50.0, 50.0]), Some(Id::Panel(0)));
        assert_eq!(hit(None, [290.0, 15.0]), Some(Id::Spot(0)));
        assert_eq!(hit(None, [200.0, 50.0]), None);
    }

    #[test]
    fn a_panel_holds_on_to_the_edges_of_others_and_stays_on_the_stage() {
        let (one, other) = (
            Place::from([0.0, 0.0, 100.0, 50.0]),
            Place::from([300.0, 20.0, 50.0, 50.0]),
        );
        let size = [1000.0, 200.0];
        let go = |by| four(moved(one, by, &[other], size, 6.0));
        // Its right side to the left one of the other, its upper side to the upper one.
        assert_eq!(go([204.0, 16.0]), [200.0, 20.0, 100.0, 50.0]);
        assert_eq!(go([150.4, 81.6]), [150.0, 82.0, 100.0, 50.0]);
        assert_eq!(go([-50.0, 900.0]), [0.0, 150.0, 100.0, 50.0]);
        let grow = |by| four(sized(one, by, &[other], size, 6.0));
        assert_eq!(grow([197.0, 24.0]), [0.0, 0.0, 300.0, 70.0]);
        assert_eq!(grow([20.3, 40.0]), [0.0, 0.0, 120.0, 90.0]);
        assert_eq!(grow([-500.0, 5000.0]), [0.0, 0.0, 1.0, 200.0]);
    }
}
