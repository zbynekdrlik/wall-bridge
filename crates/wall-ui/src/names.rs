//! What is called otherwise here than the server knows it, until that is saved.

use std::collections::{BTreeMap, BTreeSet};

/// The new names of things, and those that they had before.
pub type Names = BTreeMap<String, String>;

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

/// How the server calls it. None when it has another one of this name.
pub fn name_before(names: &Names, name: &str) -> Option<String> {
    if let Some(was) = names.get(name) {
        return Some(was.clone());
    }
    let is_of_another = names.values().any(|was| was == name);
    (!is_of_another).then(|| name.into())
}
