//! Exchanges what two sets of lamps, or two blocks of widgets, have on the console.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Aspect, Command, Console, FixtureId, Meanings, Show, Widget, WidgetId, WidgetKind};

/// Each place of one side and the place of the other side that it changes with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Swap {
    /// Also frames and labels, if most of what is around them belongs to the same lamps.
    pub pairs: Vec<(WidgetId, WidgetId)>,
    /// What stays on each of the two sides, because the other one has no place like it.
    pub alone: [BTreeSet<WidgetId>; 2],
}

/// How a selection falls into two blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Halves {
    LeftAndRight,
    TopAndBottom,
}

/// Where a widget is, and on which page of its frame.
type Place = (i32, i32, u16);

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
    /// The places of `one` and `other` that belong together: in frames that look alike, and there at the same place, or
    /// in the same order if the colours then fit better.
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
        let (ours, theirs) = (blocks(show, meanings, one), blocks(show, meanings, other));
        // The best pairs first, and of equally good ones those that come first on the console.
        let mut tries = Vec::new();
        for (a, our) in ours.iter().enumerate() {
            for (b, their) in theirs.iter().enumerate() {
                let pairs = our.pairs(their, &show.console, Some(meanings));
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
        swap.alone = [ours, theirs].map(|blocks| {
            let all = blocks.iter().flat_map(|block| &block.widgets).copied();
            all.filter(|id| !paired.contains(id) && is_light(meanings, *id)).collect()
        });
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
        partners.sort_by_key(|(count, _, swap)| (std::cmp::Reverse(*count), swap.count_alone()));
        partners.into_iter().map(|(_, other, swap)| (other, swap)).collect()
    }

    /// Two blocks of widgets, such as two rows or two frames, place for place. `None` if a widget is in both.
    pub fn blocks(
        show: &Show,
        one: &BTreeSet<WidgetId>,
        other: &BTreeSet<WidgetId>,
    ) -> Option<Self> {
        let console = &show.console;
        let inside = |ids: &BTreeSet<WidgetId>| -> BTreeSet<_> {
            ids.iter().flat_map(|id| show.widgets_inside(*id).into_iter().chain([*id])).collect()
        };
        let all = [inside(one), inside(other)];
        if !all[0].is_disjoint(&all[1]) {
            return None;
        }
        let mut swap = Self::default();
        let [one, other] = [one, other].map(|ids| outermost(console, ids));
        for (a, b) in same_places(console, &one, &other) {
            let block = |id| Block {
                frame: console[&id].frame().map(|_| id),
                widgets: inside(&[id].into()),
                aspects: BTreeSet::new(),
            };
            match console[&a].frame() {
                Some(_) => swap.pairs.extend(block(a).pairs(&block(b), console, None)),
                None => swap.pairs.push((a, b)),
            }
        }
        let paired: BTreeSet<_> = swap.pairs.iter().flat_map(|&(a, b)| [a, b]).collect();
        swap.alone = all.map(|ids| ids.difference(&paired).copied().collect());
        Some(swap)
    }

    /// The ways in which these widgets are two blocks that can change places: both have as many, arranged alike. The
    /// first is the one that people see first: two frames, or two long rows rather than four short ones.
    pub fn halves(show: &Show, ids: &BTreeSet<WidgetId>) -> Vec<(Halves, Self)> {
        let console = &show.console;
        let ids = outermost(console, ids);
        let mut found: Vec<(_, _, Self)> = Vec::new();
        if ids.is_empty() || !ids.len().is_multiple_of(2) {
            return Vec::new();
        }
        let place = places(console, &ids);
        for halves in [Halves::LeftAndRight, Halves::TopAndBottom] {
            // Where it starts and where it ends.
            let range = |id: &WidgetId| {
                let (area, (x, y, _)) = (console[id].area, place(*id));
                match halves {
                    Halves::LeftAndRight => (x, x.saturating_add_unsigned(area.width)),
                    Halves::TopAndBottom => (y, y.saturating_add_unsigned(area.height)),
                }
            };
            let mut sorted: Vec<_> = ids.iter().copied().collect();
            sorted.sort_by_key(|id| (range(id), *id));
            let (one, other) = sorted.split_at(sorted.len() / 2);
            let end = one.iter().map(|id| range(id).1).max();
            let start = other.iter().map(|id| range(id).0).min();
            let [one, other] = [one, other].map(|half| half.iter().copied().collect());
            if end > start || same_places(console, &one, &other).len() != one.len() {
                continue;
            }
            let frames = |ids: &BTreeSet<WidgetId>| -> BTreeSet<_> {
                ids.iter().map(|id| console[id].parent).collect()
            };
            let is_by_frame = frames(&one).is_disjoint(&frames(&other));
            let length = sorted
                .iter()
                .map(|id| range(id).1)
                .max()
                .unwrap_or(0)
                .saturating_sub(range(&sorted[0]).0);
            let swap = Self::blocks(show, &one, &other);
            if let Some(swap) = swap.filter(|it| found.iter().all(|(_, _, known)| known != it)) {
                found.push(((!is_by_frame, length), halves, swap));
            }
        }
        found.sort_by_key(|(order, halves, _)| (*order, *halves));
        found.into_iter().map(|(_, halves, swap)| (halves, swap)).collect()
    }

    /// How many widgets of the first set have a partner.
    pub fn count(&self, meanings: &Meanings) -> usize {
        self.pairs.iter().filter(|(a, _)| is_light(meanings, *a)).count()
    }

    /// How many widgets of both sides stay.
    pub fn count_alone(&self) -> usize {
        self.alone.iter().map(BTreeSet::len).sum()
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
    /// With `meanings` the order in a row counts more than the place if it gives more widgets a partner of the same
    /// colour.
    fn pairs(
        &self,
        other: &Self,
        console: &Console,
        meanings: Option<&Meanings>,
    ) -> Vec<(WidgetId, WidgetId)> {
        let match_up = |one: &BTreeSet<WidgetId>, two: &BTreeSet<WidgetId>| {
            let mut pairs = same_places(console, one, two);
            let Some(meanings) = meanings else { return pairs };
            let sure = |pairs: &[(WidgetId, WidgetId)]| {
                let is_sure = |&&(a, b): &&(WidgetId, WidgetId)| {
                    let both = meanings.widget(a).zip(meanings.widget(b));
                    both.is_some_and(|(a, b)| !a.colours.is_empty() && a.does_the_same(b))
                };
                pairs.iter().filter(is_sure).count()
            };
            for by_order in same_order(console, one, two) {
                let is_here = |pair: &(WidgetId, WidgetId)| {
                    by_order.iter().any(|(a, b)| *a == pair.0 || *b == pair.1)
                };
                let here: Vec<_> = pairs.iter().copied().filter(is_here).collect();
                if sure(&by_order) > sure(&here) {
                    pairs.retain(|pair| !is_here(pair));
                    pairs.extend(by_order);
                }
            }
            pairs
        };
        let Some(frames) = self.frame.zip(other.frame) else {
            return match_up(&self.widgets, &other.widgets);
        };
        let children = |block: &Self, frame| -> BTreeSet<_> {
            let widgets = block.widgets.iter().copied();
            widgets.filter(|id| console[id].parent == Some(frame)).collect()
        };
        let (mut pairs, mut open) = (Vec::new(), vec![frames]);
        while let Some((a, b)) = open.pop() {
            pairs.push((a, b));
            let [one, two] = [children(self, a), children(other, b)];
            for pair in match_up(&one, &two) {
                match console[&pair.0].frame() {
                    Some(_) => open.push(pair),
                    None => pairs.push(pair),
                }
            }
        }
        pairs
    }
}

/// Without those that are in a frame that is there as well, and without those that do not exist.
fn outermost(console: &Console, ids: &BTreeSet<WidgetId>) -> BTreeSet<WidgetId> {
    let is_inside = |id: &WidgetId| {
        let above = |id: &WidgetId| console.get(id).and_then(|widget| widget.parent);
        std::iter::successors(above(id), above).any(|frame| ids.contains(&frame))
    };
    ids.iter().copied().filter(|id| console.contains_key(id) && !is_inside(id)).collect()
}

/// Where these widgets are, all seen from the same corner: that of their frame, or that of the console if they are in
/// several frames.
fn places<'a>(
    console: &'a Console,
    ids: &BTreeSet<WidgetId>,
) -> impl Fn(WidgetId) -> Place + use<'a> {
    let parents: BTreeSet<_> = ids.iter().map(|id| console[id].parent).collect();
    let is_together = parents.len() == 1;
    move |id| {
        let widget = &console[&id];
        let (mut x, mut y) = (widget.area.x, widget.area.y);
        if is_together {
            return (x, y, widget.page);
        }
        let mut above = widget.parent;
        while let Some(frame) = above.and_then(|id| console.get(&id)) {
            (x, y) = (x.saturating_add(frame.area.x), y.saturating_add(frame.area.y));
            above = frame.parent;
        }
        (x, y, 0)
    }
}

/// Widgets beside each other.
type Row = Vec<(Place, WidgetId)>;

/// The pairs of each row from left to right, for the rows that have the same kinds of widgets on both sides.
fn same_order(
    console: &Console,
    one: &BTreeSet<WidgetId>,
    two: &BTreeSet<WidgetId>,
) -> Vec<Vec<(WidgetId, WidgetId)>> {
    let rows = |ids: &BTreeSet<WidgetId>| {
        let place = places(console, ids);
        let mut sorted: Vec<_> = ids.iter().map(|id| (place(*id), *id)).collect();
        sorted.sort_by_key(|((x, y, page), id)| (*page, *y, *x, *id));
        let mut rows = Vec::<Row>::new();
        for (at, id) in sorted {
            let half = i64::from(console[&id].area.height) / 2;
            match rows.last_mut() {
                Some(row)
                    if row[0].0.2 == at.2 && i64::from(at.1) - i64::from(row[0].0.1) < half =>
                {
                    row.push((at, id));
                }
                _ => rows.push(vec![(at, id)]),
            }
        }
        for row in &mut rows {
            row.sort_by_key(|((x, ..), id)| (*x, *id));
        }
        rows
    };
    let (ours, theirs) = (rows(one), rows(two));
    let pairs: Vec<_> = if ours.len() == theirs.len() {
        ours.into_iter().zip(theirs).collect()
    } else {
        // Those that are at the same height, seen from the first one.
        let from_top = |rows: &[Row], row: &Row| {
            let ((_, top, first), (_, y, page)) = (rows[0][0].0, row[0].0);
            (page - first, i64::from(y) - i64::from(top))
        };
        let tall = |row: &Row| i64::from(console[&row[0].1].area.height.max(1));
        let beside = |row: &Row| {
            let (page, y) = from_top(&ours, row);
            let is_beside = |other: &&Row| {
                let (on, at) = from_top(&theirs, other);
                on == page && (at - y).abs() * 2 < tall(row).min(tall(other))
            };
            Some((row.clone(), theirs.iter().find(is_beside)?.clone()))
        };
        ours.iter().filter_map(beside).collect()
    };
    let in_row = |(ours, theirs): (Row, Row)| {
        let is_alike = ours.len() == theirs.len();
        let pairs: Vec<_> = ours.into_iter().zip(theirs).map(|((_, a), (_, b))| (a, b)).collect();
        let mut kinds = pairs.iter().map(|(a, b)| is_same_kind(&console[a], &console[b]));
        (is_alike && kinds.all(|it| it)).then_some(pairs)
    };
    pairs.into_iter().filter_map(in_row).collect()
}

/// Those that are at the same place, seen from the corner of what is there on each side.
fn same_places(
    console: &Console,
    one: &BTreeSet<WidgetId>,
    two: &BTreeSet<WidgetId>,
) -> Vec<(WidgetId, WidgetId)> {
    /// From the corner.
    fn seen(console: &Console, ids: &BTreeSet<WidgetId>) -> BTreeMap<WidgetId, (i64, i64, u16)> {
        let place = places(console, ids);
        let all = || ids.iter().map(|id| place(*id));
        let left = all().map(|at| at.0).min().unwrap_or(0);
        let top = all().map(|at| at.1).min().unwrap_or(0);
        let page = all().map(|at| at.2).min().unwrap_or(0);
        let from = |(x, y, on): Place| {
            (i64::from(x) - i64::from(left), i64::from(y) - i64::from(top), on - page)
        };
        ids.iter().map(|id| (*id, from(place(*id)))).collect()
    }
    let (ours, theirs) = (seen(console, one), seen(console, two));
    let mut free = two.clone();
    let mut pairs = Vec::new();
    for widget_id in by_place(console, one.iter().copied()) {
        let widget = &console[&widget_id];
        let distance = |id: &WidgetId| {
            let (other, here, there) = (&console[id], ours[&widget_id], theirs[id]);
            let (x, y) = (here.0 - there.0, here.1 - there.1);
            // Nobody places widgets to the pixel.
            let is_near = x.abs() * 2 < i64::from(widget.area.width.min(other.area.width).max(1))
                && y.abs() * 2 < i64::from(widget.area.height.min(other.area.height).max(1));
            (is_near && here.2 == there.2 && is_same_kind(widget, other))
                .then_some(x.abs() + y.abs())
        };
        let near = free.iter().filter_map(|other| Some((distance(other)?, *other)));
        if let Some((_, other)) = near.min() {
            free.remove(&other);
            pairs.push((widget_id, other));
        }
    }
    pairs
}
