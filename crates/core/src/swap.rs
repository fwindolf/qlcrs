//! Exchanges what two sets of lamps have on the console.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Aspect, Command, Console, FixtureId, Meanings, Show, Widget, WidgetId, WidgetKind};

/// Each place of one set of lamps and the place of the other set that it changes with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Swap {
    /// Also frames and labels, if most of what is around them belongs to the same lamps.
    pub pairs: Vec<(WidgetId, WidgetId)>,
    /// They are for one of the two sets, and there is no place like theirs for the other one.
    pub alone: BTreeSet<WidgetId>,
}

/// Widgets for the same lamps that are together: a frame with what is in it, or some of the widgets in a frame.
struct Block {
    frame: Option<WidgetId>,
    /// None of them is for other lamps.
    widgets: BTreeSet<WidgetId>,
    aspects: BTreeSet<Aspect>,
}

/// From the top left, like a text.
fn by_place(console: &Console, ids: impl IntoIterator<Item = WidgetId>) -> Vec<WidgetId> {
    let mut ids: Vec<_> = ids.into_iter().collect();
    ids.sort_by_key(|id| {
        let widget = &console[id];
        (widget.page, widget.area.y, widget.area.x, *id)
    });
    ids
}

/// Whether it does something to lamps.
fn is_light(meanings: &Meanings, id: WidgetId) -> bool {
    meanings.widget(id).is_some_and(|it| !it.lamps.is_empty())
}

fn is_same_kind(a: &Widget, b: &Widget) -> bool {
    std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind)
}

impl Swap {
    /// The places of `one` and `other` that belong together: in frames that look alike, and there at the same place.
    pub fn between(
        show: &Show,
        meanings: &Meanings,
        one: &BTreeSet<FixtureId>,
        other: &BTreeSet<FixtureId>,
    ) -> Self {
        let mut swap = Self::default();
        if one == other || one.is_empty() || other.is_empty() {
            return swap;
        }
        let (ours, mut theirs) = (blocks(show, meanings, one), blocks(show, meanings, other));
        // The best pairs first, and of equally good ones those that come first on the console.
        let mut tries = Vec::new();
        for (a, our) in ours.iter().enumerate() {
            for (b, their) in theirs.iter().enumerate() {
                let pairs = our.pairs(their, &show.console);
                if our.frame.is_some() == their.frame.is_some() && !pairs.is_empty() {
                    let is_same = our.aspects == their.aspects;
                    let left = our.widgets.len().abs_diff(their.widgets.len());
                    tries.push((!is_same, usize::MAX - pairs.len(), left, a, b, pairs));
                }
            }
        }
        tries.sort();
        let (mut ours_done, mut theirs_done) = (BTreeSet::new(), BTreeSet::new());
        let mut paired = BTreeSet::new();
        for (.., a, b, mut pairs) in tries {
            if ours_done.contains(&a) || theirs_done.contains(&b) {
                continue;
            }
            // A widget can be in two blocks: that of its frame, and that of the loose ones in it.
            pairs.retain(|(a, b)| !paired.contains(a) && !paired.contains(b));
            if pairs.iter().any(|(a, _)| is_light(meanings, *a)) {
                ours_done.insert(a);
                theirs_done.insert(b);
                paired.extend(pairs.iter().flat_map(|&(a, b)| [a, b]));
                swap.pairs.extend(pairs);
            }
        }
        theirs.extend(ours);
        let all = theirs.iter().flat_map(|block| &block.widgets).copied();
        swap.alone = all.filter(|id| !paired.contains(id) && is_light(meanings, *id)).collect();
        swap
    }

    /// The sets of lamps that could change places with this one, the best first: those that give a partner to at least
    /// half of its widgets, and to nearly as many as the best one does. The others would only tear its places apart.
    pub fn partners(
        show: &Show,
        meanings: &Meanings,
        lamps: &BTreeSet<FixtureId>,
    ) -> Vec<(BTreeSet<FixtureId>, Self)> {
        let widgets = show.console.keys().filter_map(|id| meanings.widget(*id));
        let all: BTreeSet<_> = widgets.clone().map(|it| &it.lamps).collect();
        let ours = widgets.filter(|it| it.lamps == *lamps).count();
        // Nothing changes places with a part of itself.
        let others = all.into_iter().filter(|other| other.is_disjoint(lamps));
        let mut partners: Vec<_> = others
            .map(|other| (other.clone(), Self::between(show, meanings, lamps, other)))
            .map(|(other, swap)| (swap.count(meanings), other, swap))
            .filter(|(count, ..)| *count > 0 && count * 2 >= ours)
            .collect();
        let best = partners.iter().map(|(count, ..)| *count).max().unwrap_or_default();
        partners.retain(|(count, ..)| count * 4 >= best * 3);
        partners.sort_by_key(|(count, _, swap)| (std::cmp::Reverse(*count), swap.alone.len()));
        partners.into_iter().map(|(_, other, swap)| (other, swap)).collect()
    }

    /// How many widgets of the first set have a partner.
    pub fn count(&self, meanings: &Meanings) -> usize {
        self.pairs.iter().filter(|(a, _)| is_light(meanings, *a)).count()
    }

    /// The places stay, with their controls and keys. What they do, their names and looks and the lights of the pads
    /// change.
    pub fn commands(&self, show: &Show) -> Vec<Command> {
        let mut commands = Vec::new();
        for (a, b) in &self.pairs {
            let (Some(one), Some(other)) = (show.console.get(a), show.console.get(b)) else {
                continue;
            };
            for (id, old, new) in [(a, one, other), (b, other, one)] {
                let new = in_place_of(old, new);
                if new != *old {
                    commands.push(Command::PutWidget(*id, new));
                }
            }
        }
        commands
    }
}

/// The new widget where the old one is, and operated like it.
fn in_place_of(old: &Widget, new: &Widget) -> Widget {
    let mut result = Widget {
        parent: old.parent,
        page: old.page,
        layer: old.layer,
        area: old.area,
        ..new.clone()
    };
    if let (WidgetKind::Frame(_), WidgetKind::Frame(frame)) = (&new.kind, &old.kind) {
        // What is in it changes by itself.
        result.kind = WidgetKind::Frame(frame.clone());
        return result;
    }
    let is_button = matches!(new.kind, WidgetKind::Button(_));
    for (trigger, old) in result.triggers_mut().into_iter().zip(old.triggers()) {
        let feedback = trigger.control.map(|control| control.feedback).filter(|_| is_button);
        *trigger = old.clone();
        if let (Some(control), Some(feedback)) = (&mut trigger.control, feedback) {
            control.feedback = feedback;
        }
    }
    result
}

/// All that these lamps have on the console. What is in a frame that is mostly theirs comes with it and, unless the
/// frame is theirs alone, by itself as well: nobody can tell which of the two looks like a place of the other lamps.
fn blocks(show: &Show, meanings: &Meanings, lamps: &BTreeSet<FixtureId>) -> Vec<Block> {
    let console = &show.console;
    let is_ours = |id: WidgetId| meanings.widget(id).is_some_and(|it| it.lamps == *lamps);
    // How many widgets in each frame are for these lamps, and how many for others.
    let mut inside = BTreeMap::<WidgetId, (usize, usize)>::new();
    for (&id, widget) in console.iter().filter(|(id, _)| is_light(meanings, **id)) {
        let mut above = widget.parent;
        while let Some(frame) = above {
            let (ours, others) = inside.entry(frame).or_default();
            *(if is_ours(id) { ours } else { others }) += 1;
            above = console.get(&frame).and_then(|frame| frame.parent);
        }
    }
    let amounts = |id: WidgetId| {
        inside.get(&id).copied().filter(|_| !console[&id].is_page()).unwrap_or_default()
    };
    let is_alone = |id: WidgetId| matches!(amounts(id), (1.., 0));
    let mut blocks = Vec::new();
    let mut loose = BTreeMap::<_, BTreeSet<_>>::new();
    for (&id, widget) in console {
        if widget.parent.is_some_and(is_alone) {
            continue;
        }
        let (ours, others) = amounts(id);
        if ours > others {
            let mut widgets = BTreeSet::from_iter(show.widgets_inside(id));
            widgets.retain(|id| is_ours(*id) || !is_light(meanings, *id));
            widgets.insert(id);
            blocks.push((Some(id), widgets));
        } else if is_ours(id) {
            loose.entry((widget.parent, widget.page)).or_default().insert(id);
        }
    }
    blocks.extend(loose.into_values().map(|widgets| (None, widgets)));
    let aspects = |widgets: &BTreeSet<WidgetId>| {
        let meanings = widgets.iter().filter_map(|id| meanings.widget(*id));
        meanings.flat_map(|it| it.aspects.clone()).collect()
    };
    let mut blocks: Vec<_> = blocks
        .into_iter()
        .map(|(frame, widgets)| Block { frame, aspects: aspects(&widgets), widgets })
        .collect();
    blocks.sort_by_key(|block| {
        let first = by_place(console, block.frame.into_iter().chain(block.widgets.iter().copied()));
        let area = console[&first[0]].area;
        (area.y, area.x, first[0])
    });
    blocks
}

impl Block {
    fn pairs(&self, other: &Self, console: &Console) -> Vec<(WidgetId, WidgetId)> {
        let Some(frames) = self.frame.zip(other.frame) else {
            return same_places(console, &self.widgets, &other.widgets);
        };
        let children = |block: &Self, frame| -> BTreeSet<_> {
            let widgets = block.widgets.iter().copied();
            widgets.filter(|id| console[id].parent == Some(frame)).collect()
        };
        let (mut pairs, mut open) = (Vec::new(), vec![frames]);
        while let Some((a, b)) = open.pop() {
            pairs.push((a, b));
            let [one, two] = [children(self, a), children(other, b)];
            for pair in same_places(console, &one, &two) {
                match console[&pair.0].frame() {
                    Some(_) => open.push(pair),
                    None => pairs.push(pair),
                }
            }
        }
        pairs
    }
}

/// Those that are at the same place, seen from the corner of what is there on each side.
fn same_places(
    console: &Console,
    one: &BTreeSet<WidgetId>,
    two: &BTreeSet<WidgetId>,
) -> Vec<(WidgetId, WidgetId)> {
    let corner = |ids: &BTreeSet<WidgetId>| {
        let areas = ids.iter().map(|id| console[id].area);
        let (x, y) = (areas.clone().map(|area| area.x).min(), areas.map(|area| area.y).min());
        let page = ids.iter().map(|id| console[id].page).min();
        (x.unwrap_or(0), y.unwrap_or(0), page.unwrap_or(0))
    };
    let (from, to) = (corner(one), corner(two));
    let mut free = two.clone();
    let mut pairs = Vec::new();
    for id in by_place(console, one.iter().copied()) {
        let widget = &console[&id];
        let distance = |other: &Widget| {
            let x = i64::from(widget.area.x) - i64::from(from.0) - i64::from(other.area.x)
                + i64::from(to.0);
            let y = i64::from(widget.area.y) - i64::from(from.1) - i64::from(other.area.y)
                + i64::from(to.1);
            // Nobody places widgets to the pixel.
            let is_near = x.abs() * 2 < i64::from(widget.area.width.min(other.area.width).max(1))
                && y.abs() * 2 < i64::from(widget.area.height.min(other.area.height).max(1));
            (is_near && widget.page - from.2 == other.page - to.2 && is_same_kind(widget, other))
                .then_some(x.abs() + y.abs())
        };
        let near = free.iter().filter_map(|other| Some((distance(&console[other])?, *other)));
        if let Some((_, other)) = near.min() {
            free.remove(&other);
            pairs.push((id, other));
        }
    }
    pairs
}
