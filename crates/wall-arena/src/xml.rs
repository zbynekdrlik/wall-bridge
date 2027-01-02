//! What all files of Arena have in common.

use roxmltree::Node;

pub fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|one| one.has_tag_name(name))
}

/// All of a kind that are in it at once, and not deeper.
pub fn children<'a, 'i>(
    node: Node<'a, 'i>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |one| one.has_tag_name(name))
}

/// A setting of something, with all that is said about it.
pub fn setting<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    let mut ones = children(node, "Params").flat_map(|all| all.children());
    ones.find(|one| one.attribute("name") == Some(name))
}

/// What somebody has set.
pub fn param<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    setting(node, name)?.attribute("value")
}

/// What counts: what somebody has set, or else what is usual there.
pub fn said<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    let one = setting(node, name)?;
    one.attribute("value").or(one.attribute("default"))
}

pub fn number(node: Node, name: &str) -> Option<f32> {
    param(node, name)?.parse().ok()
}
