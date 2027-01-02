//! What is called otherwise here than the server knows it, until that is saved.

use std::collections::{BTreeMap, BTreeSet};
use wall_core::Layout;

/// The new names of things, and those that they had before. What is gone has one that nothing can have: so
/// nobody takes something new, which is called as that was, for it.
pub type Names = BTreeMap<String, String>;

/// Before the name of what is gone.
const GONE: char = '\0';

/// How something is called that had this name.
fn name_now<'a>(names: &'a Names, was: &'a str) -> &'a str {
    let mut names = names.iter();
    names
        .find(|(_, before)| *before == was)
        .map_or(was, |(now, _)| now)
}

/// The names of `now` for who knows only those of `was`.
pub fn names_since(now: &Names, was: &Names) -> Names {
    let first: BTreeSet<&String> = now.values().chain(was.values()).collect();
    let both = first
        .into_iter()
        .map(|first| [name_now(now, first), name_now(was, first)]);
    let others = both.filter(|[now, was]| now != was);
    others.map(|one| one.map(str::to_owned).into()).collect()
}

/// What was called `was` here has this name from now on.
pub fn call(names: &mut Names, was: String, to: &str) {
    let old = names.remove(&was);
    // Something new, which was called as another one had been before.
    let is_new = old.is_none() && names.values().any(|first| *first == was);
    let first = old.unwrap_or(was);
    if first != to && !is_new {
        names.insert(to.into(), first);
    }
}

/// What was called so here is not there any more.
pub fn lose(names: &mut Names, name: &str) {
    call(names, name.into(), &format!("{GONE}{name}"));
}

/// The names of what is there: nobody else knows of the other ones.
pub fn of_what_is_there(names: &Names) -> Names {
    let is_there =
        |(now, was): &(&String, &String)| ![now, was].iter().any(|one| one.starts_with(GONE));
    let names = names.iter().filter(is_there);
    names.map(|(now, was)| (now.clone(), was.clone())).collect()
}

/// How the server calls what lies on its stage, and scenes know by these names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Places([Vec<String>; 4]);

impl Places {
    pub fn of(stage: &Layout) -> Places {
        let panels = stage.panels.iter().map(|one| one.name.clone());
        let spots = stage.spots.iter().map(|one| one.name.clone());
        let arrangements = stage.arrangements.iter().map(|one| one.name.clone());
        let groups = stage.groups.keys().cloned();
        Places([
            panels.collect(),
            spots.collect(),
            arrangements.collect(),
            groups.collect(),
        ])
    }

    fn has(&self, name: &String) -> bool {
        self.0.iter().flatten().any(|one| one == name)
    }

    /// What is here and not there.
    pub fn without(&self, other: &Places) -> impl Iterator<Item = &String> {
        self.0.iter().flatten().filter(|name| !other.has(name))
    }

    /// What others have called otherwise since then. They do not say so, but what was there and has another
    /// name now is where it was.
    pub fn since(&self, was: &Places) -> Names {
        let kinds = self.0.iter().zip(&was.0);
        let kinds = kinds.filter(|(now, was)| now.len() == was.len());
        let all = kinds.flat_map(|(now, was)| now.iter().zip(was));
        let others = all.filter(|(now, before)| !was.has(now) && !self.has(before));
        others
            .map(|(now, was)| (now.clone(), was.clone()))
            .collect()
    }
}

/// How the server calls it. None when it has another one of this name.
pub fn name_before(names: &Names, name: &str) -> Option<String> {
    if let Some(was) = names.get(name) {
        return Some(was.clone());
    }
    let is_of_another = names.values().any(|was| was == name);
    (!is_of_another).then(|| name.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(panels: &[&str], spots: &[&str]) -> Places {
        let [panels, spots] =
            [panels, spots].map(|names| names.iter().map(ToString::to_string).collect());
        Places([panels, spots, Vec::new(), Vec::new()])
    }

    #[test]
    fn what_others_have_called_otherwise_is_where_it_was() {
        let was = places(&["a", "b", "c"], &["s"]);
        let since = |panels: &[&str], spots: &[&str]| places(panels, spots).since(&was);
        let of = |now: &str, was: &str| Names::from([(now.to_owned(), was.to_owned())]);
        assert_eq!(since(&["a", "x", "c"], &["s"]), of("x", "b"));
        assert_eq!(since(&["a", "b", "c"], &["t"]), of("t", "s"));
        // They have another order, one is gone, or there is one more.
        assert_eq!(since(&["c", "a", "b"], &["s"]), Names::new());
        assert_eq!(since(&["a", "c"], &["s"]), Names::new());
        assert_eq!(since(&["x", "a", "b", "c"], &["s"]), Names::new());
        // One is gone, and another one is new at the end.
        assert_eq!(since(&["b", "c", "x"], &["s"]), Names::new());
        let gone = was.without(&places(&["a", "s"], &[])).collect::<Vec<_>>();
        assert_eq!(gone, ["b", "c"]);
    }

    #[test]
    fn what_is_gone_gives_its_name_to_nobody() {
        let mut names = Names::new();
        call(&mut names, "film".into(), "pozadie");
        lose(&mut names, "pozadie");
        assert_eq!(of_what_is_there(&names), Names::new());
        // The server has another one of this name.
        assert_eq!(name_before(&names, "film"), None);
        assert_eq!(name_before(&names, "logo").as_deref(), Some("logo"));
        // A new one is called so, and then otherwise.
        call(&mut names, "film".into(), "nebo");
        assert_eq!(of_what_is_there(&names), Names::new());
        // It was saved without the first one. What is done after a step back is nothing that it knows.
        let back = names_since(&Names::new(), &names);
        assert_eq!(of_what_is_there(&back), Names::new());
        assert_eq!(names_since(&names, &names), Names::new());
    }
}
