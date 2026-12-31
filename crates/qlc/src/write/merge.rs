//! Carries an edit over to the XML that a part of the show was read from.
//!
//! Only what the edit changed is touched, so whatever QLCrs does not know stays in the file.

use super::element::Element;

/// The attribute that tells apart children of the same name.
fn key_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "Axis" | "Property" => "Name",
        "Color" => "Index",
        "Modifier" => "Channel",
        "Shortcut" => "Page",
        "FixtureVal" => "ID",
        _ => return None,
    })
}

/// How older versions wrote the same thing.
fn older_names(name: &str) -> &'static [&'static str] {
    match name {
        "Color" => &["MonoColor", "EndColor"],
        "ChannelGroupsVal" => &["ChannelGroups"],
        "ControlMode" => &["DimmerControl"],
        "FixtureVal" => &["Value"],
        _ => &[],
    }
}

/// `before` and `after` are how QLCrs writes the part without and with the edit.
pub(super) fn merge(original: &mut Element, before: &Element, after: &Element) {
    let is_edited = (&before.attributes, &before.text) != (&after.attributes, &after.text);
    if is_edited {
        // All of them, because the file can have something else where `before` has a value that is
        // not in use, like the level of a button that ignores it.
        for (name, value) in &after.attributes {
            original.set(name, value);
        }
        if !after.text.is_empty() || !before.text.is_empty() {
            original.text.clone_from(&after.text);
        }
    }
    original
        .attributes
        .retain(|(name, _)| before.attribute(name).is_none() || after.attribute(name).is_some());

    let mut order: Vec<&str> = Vec::new();
    for child in after.children.iter().chain(&before.children) {
        if !order.contains(&child.name.as_str()) {
            order.push(&child.name);
        }
    }
    for name in &order {
        let named = |parent: &'_ Element| -> Vec<Element> {
            parent.children.iter().filter(|child| child.name == *name).cloned().collect()
        };
        let (before, after) = (named(before), named(after));
        if before != after {
            merge_children(original, name, &order, &before, after);
        }
    }
}

fn merge_children(
    parent: &mut Element,
    name: &str,
    order: &[&str],
    before: &[Element],
    after: Vec<Element>,
) {
    parent.children.retain(|child| !older_names(name).contains(&child.name.as_str()));
    // QLC+ 5 numbers the inputs of a widget, and the first is the one that all widgets have.
    let is_first = |child: &Element| child.attribute("ID").is_none_or(|id| id == "0");
    let is_same = |child: &Element| child.name == name && (name != "Input" || is_first(child));
    if let Some(key) = key_of(name) {
        let find = |list: &[Element], child: &Element| {
            list.iter().position(|other| other.attribute(key) == child.attribute(key))
        };
        parent.children.retain_mut(|child| {
            if !is_same(child) {
                return true;
            }
            match (find(before, child), find(&after, child)) {
                (Some(before_at), Some(at)) => merge(child, &before[before_at], &after[at]),
                (None, Some(at)) => *child = after[at].clone(),
                (Some(_), None) => return false,
                (None, None) => {}
            }
            true
        });
        for new in after {
            let mut known = parent.children.iter().filter(|child| is_same(child));
            if !known.any(|child| child.attribute(key) == new.attribute(key)) {
                let at = parent.place_for(name, order);
                parent.children.insert(at, new);
            }
        }
        return;
    }
    // Of several inputs, QLC+ 4 knows the last.
    if let ([before], [after]) = (before, after.as_slice())
        && let Some(original) = parent.children.iter_mut().rfind(|child| is_same(child))
    {
        return merge(original, before, after);
    }
    let at = parent.children.iter().position(is_same);
    parent.children.retain(|child| !is_same(child));
    let at = at.unwrap_or_else(|| parent.place_for(name, order));
    parent.children.splice(at..at, after);
}
