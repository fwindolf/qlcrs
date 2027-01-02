//! A new lamp does what its neighbours do.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    Cell, CentralColourId, ChannelsGroup, ChannelsGroupId, Command, Drives, EfxFixture,
    FixtureGroup, FixtureId, Function, FunctionKind, GroupHead, PadAxis, PadHead, Part,
    PresetAction, Show, Widget, WidgetId, WidgetKind,
};

/// What one lamp has to do in a function, a group or a widget. Two lamps with the same duty cannot be told apart there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Duty {
    /// For the scene, or for each step.
    values: Vec<Option<BTreeMap<u16, u8>>>,
    has_palettes: bool,
    /// The central colour that it follows in each of them.
    follows: Vec<Option<CentralColourId>>,
    efx: Vec<(u16, Drives, bool, u16)>,
    /// The heads in a group.
    heads: BTreeSet<u16>,
    /// For each list of channels.
    channels: Vec<Vec<u16>>,
    pad: Vec<(u16, PadAxis, PadAxis)>,
    /// The heads in each preset of an XY pad.
    presets: Vec<Vec<u16>>,
}

impl Duty {
    fn is_empty(&self) -> bool {
        self.values.iter().all(Option::is_none)
            && !self.has_palettes
            && self.efx.is_empty()
            && self.heads.is_empty()
            && self.channels.iter().all(Vec::is_empty)
            && self.pad.is_empty()
            && self.presets.iter().all(Vec::is_empty)
    }

    fn in_function(function: &Function, lamp: FixtureId) -> Self {
        let values = function.values().iter().map(|values| values.get(&lamp).cloned()).collect();
        let follows = function.followers().iter().map(|(_, all)| all.get(&lamp).copied()).collect();
        let mut duty = Self { values, follows, ..Self::default() };
        match &function.kind {
            FunctionKind::Scene(scene) => {
                duty.has_palettes = scene.palette_fixtures.contains(&lamp);
            }
            FunctionKind::Efx(efx) => {
                let own = efx.fixtures.iter().filter(|entry| entry.fixture == lamp);
                duty.efx =
                    own.map(|it| (it.head, it.drives, it.backward, it.start_offset)).collect();
            }
            _ => {}
        }
        duty
    }

    fn give_in_function(&self, function: &mut Function, lamp: FixtureId) {
        function.remove_fixture(lamp);
        for (values, own) in function.values_mut().into_iter().zip(&self.values) {
            values.extend(own.clone().map(|own| (lamp, own)));
        }
        for ((_, followers), own) in function.followers_mut().into_iter().zip(&self.follows) {
            followers.extend(own.map(|own| (lamp, own)));
        }
        match &mut function.kind {
            FunctionKind::Scene(scene) if self.has_palettes => scene.palette_fixtures.push(lamp),
            FunctionKind::Efx(efx) => {
                efx.fixtures.extend(self.efx.iter().map(
                    |&(head, drives, backward, start_offset)| EfxFixture {
                        fixture: lamp,
                        head,
                        drives,
                        backward,
                        start_offset,
                    },
                ));
            }
            _ => {}
        }
    }

    fn in_widget(widget: &Widget, lamp: FixtureId) -> Self {
        let own = |channels: &[(FixtureId, u16)]| -> Vec<_> {
            channels.iter().filter(|(id, _)| *id == lamp).map(|(_, at)| *at).collect()
        };
        let lists = RefCell::new(Vec::new());
        widget.clone().change_channels(|channels| lists.borrow_mut().push(own(channels)));
        let mut duty = Self { channels: lists.into_inner(), ..Self::default() };
        if let WidgetKind::XyPad(pad) = &widget.kind {
            let heads = pad.heads.iter().filter(|head| head.fixture == lamp);
            duty.pad = heads.map(|head| (head.head, head.x, head.y)).collect();
            let presets = pad.presets.iter().map(|preset| match &preset.action {
                PresetAction::Heads(heads) => own(heads),
                _ => Vec::new(),
            });
            duty.presets = presets.collect();
        }
        duty
    }

    fn give_in_widget(&self, widget: &mut Widget, lamp: FixtureId) {
        widget.remove_fixture(lamp);
        let lists = RefCell::new(self.channels.iter());
        widget.change_channels(|channels| {
            let own = lists.borrow_mut().next();
            channels.extend(own.into_iter().flatten().map(|at| (lamp, *at)));
        });
        if let WidgetKind::XyPad(pad) = &mut widget.kind {
            let heads = self.pad.iter();
            pad.heads.extend(heads.map(|&(head, x, y)| PadHead { fixture: lamp, head, x, y }));
            for (preset, own) in pad.presets.iter_mut().zip(&self.presets) {
                if let PresetAction::Heads(heads) = &mut preset.action {
                    heads.extend(own.iter().map(|head| (lamp, *head)));
                }
            }
        }
    }

    fn in_group(group: &FixtureGroup, lamp: FixtureId) -> Self {
        let own = group.heads.iter().filter(|head| head.fixture == lamp);
        Self { heads: own.map(|head| head.head).collect(), ..Self::default() }
    }

    fn of(show: &Show, part: &Part, lamp: FixtureId) -> Self {
        match part {
            Part::Function(id) => Self::in_function(&show.functions[id], lamp),
            Part::Widget(id) => Self::in_widget(&show.console[id], lamp),
            Part::InSpare(part) => spare_widget(show, part)
                .map_or_else(Self::default, |(_, widget)| Self::in_widget(widget, lamp)),
            Part::Group(id) => Self::in_group(&show.groups[id], lamp),
            Part::ChannelsGroup(id) => {
                let own = channels_group(show, *id).channels.iter().filter(|(it, _)| *it == lamp);
                let own = own.map(|(_, at)| *at).collect();
                Self { channels: vec![own], ..Self::default() }
            }
            _ => Self::default(),
        }
    }

    /// Instead of what the lamp does there now.
    fn give(
        &self,
        show: &Show,
        part: &Part,
        lamp: FixtureId,
        follow: FixtureId,
        like: &[FixtureId],
    ) -> Option<Command> {
        Some(match part {
            Part::Function(id) => {
                let mut function = show.functions[id].clone();
                self.give_in_function(&mut function, lamp);
                Command::PutFunction(*id, function)
            }
            Part::Widget(id) => {
                let mut widget = show.console[id].clone();
                self.give_in_widget(&mut widget, lamp);
                Command::PutWidget(*id, widget)
            }
            Part::InSpare(part) => {
                let (id, mut widget) = spare_widget(show, part).map(|(id, it)| (id, it.clone()))?;
                self.give_in_widget(&mut widget, lamp);
                Command::put_widget(true, id, widget)
            }
            Part::Group(id) => {
                let mut group = show.groups[id].clone();
                let cells = cells_of(&group, follow);
                group.heads.retain(|head| head.fixture != lamp);
                if !self.heads.is_empty() {
                    continue_line(&mut group, lamp, &cells, like);
                }
                Command::PutGroup(*id, group)
            }
            Part::ChannelsGroup(id) => {
                let mut group = channels_group(show, *id).clone();
                group.channels.retain(|(it, _)| *it != lamp);
                group.channels.extend(self.channels.iter().flatten().map(|at| (lamp, *at)));
                Command::PutChannelsGroup(*id, group)
            }
            _ => return None,
        })
    }
}

fn spare_widget<'a>(show: &'a Show, part: &Part) -> Option<(WidgetId, &'a Widget)> {
    let Part::Widget(id) = part else { return None };
    Some((*id, show.spare.as_ref()?.widgets.get(id)?))
}

/// The number comes from the show itself.
fn channels_group(show: &Show, id: ChannelsGroupId) -> &ChannelsGroup {
    let mut groups = show.channels_groups.iter();
    groups.find_map(|(known, group)| (*known == id).then_some(group)).expect("the group is there")
}

fn cells_of(group: &FixtureGroup, lamp: FixtureId) -> Vec<GroupHead> {
    group.heads.iter().filter(|head| head.fixture == lamp).copied().collect()
}

/// Puts the lamp behind the last one that it is like, as far away as that is from the one before. It gets the heads of
/// `follow`, arranged in the same way.
fn continue_line(
    group: &mut FixtureGroup,
    lamp: FixtureId,
    follow: &[GroupHead],
    like: &[FixtureId],
) {
    let mut lines: Vec<_> = like.iter().map(|lamp| cells_of(group, *lamp)).collect();
    lines.retain(|cells| !cells.is_empty());
    lines.sort_by_key(|cells| (cells[0].y, cells[0].x));
    let (Some(last), Some(start)) = (lines.last(), follow.first()) else { return };
    let signed = |cell: Cell| (i64::from(cell.x), i64::from(cell.y));
    let step = match lines.len().checked_sub(2).map(|at| &lines[at]) {
        Some(before) => {
            let (from, to) = (signed(before[0].cell()), signed(last[0].cell()));
            (to.0 - from.0, to.1 - from.1)
        }
        None => {
            (last.iter().map(|head| head.x).max().unwrap_or(0) as i64 - i64::from(last[0].x) + 1, 0)
        }
    };
    let (from, to) = (signed(start.cell()), signed(last[0].cell()));
    let way = (to.0 + step.0 - from.0, to.1 + step.1 - from.1);
    let moved = follow.iter().map(|head| {
        let (x, y) = signed(head.cell());
        let (x, y) = (u32::try_from(x + way.0).ok()?, u32::try_from(y + way.1).ok()?);
        let is_in_reach = x < u32::MAX && y < u32::MAX;
        let is_free = is_in_reach && group.at(Cell { x, y }).is_none();
        is_free.then_some(GroupHead { x, y, fixture: lamp, ..*head })
    });
    match moved.collect::<Option<Vec<_>>>() {
        Some(moved) => {
            for head in moved {
                group.width = group.width.max(head.x + 1);
                group.height = group.height.max(head.y + 1);
                group.heads.push(head);
            }
            group.heads.sort_by_key(|head| (head.y, head.x));
        }
        None => group.add(follow.iter().map(|head| (lamp, head.head))),
    }
}

/// The neighbours do different things, so somebody has to say whom the new lamp follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Those in one set do the same.
    pub sides: Vec<BTreeSet<FixtureId>>,
    /// Where they are divided like this.
    pub parts: Vec<Part>,
}

/// What a lamp can take over from others of its type.
#[derive(Clone, Debug, Default)]
pub struct Join {
    lamp: Option<FixtureId>,
    like: Vec<FixtureId>,
    /// What all of them do alike.
    pub agreed: Vec<Part>,
    /// Those about the most come first.
    pub questions: Vec<Question>,
    /// Scripts that name one of the neighbours. They stay as they are.
    pub scripts: Vec<Part>,
}

impl Join {
    /// The others of the same type and mode.
    pub fn neighbours(show: &Show, lamp: FixtureId) -> BTreeSet<FixtureId> {
        let Some(own) = show.fixtures.get(&lamp) else { return BTreeSet::new() };
        let same = |id: &FixtureId| {
            let other = &show.fixtures[id];
            *id != lamp && (&other.def, &other.mode) == (&own.def, &own.mode)
        };
        show.fixtures.keys().copied().filter(same).collect()
    }

    /// Only [`neighbours`](Self::neighbours) count, because others have other channels.
    pub fn of(show: &Show, lamp: FixtureId, like: &BTreeSet<FixtureId>) -> Self {
        let like: Vec<_> = Self::neighbours(show, lamp).intersection(like).copied().collect();
        let mut join = Self { lamp: Some(lamp), like, ..Self::default() };
        let parts = show.groups.keys().map(|id| Part::Group(*id));
        let parts =
            parts.chain(show.channels_groups.iter().map(|(id, _)| Part::ChannelsGroup(*id)));
        let parts = parts.chain(show.functions.keys().map(|id| Part::Function(*id)));
        let widgets = show.widgets_of_both().map(|(in_spare, id, _)| match in_spare {
            true => Part::InSpare(Box::new(Part::Widget(id))),
            false => Part::Widget(id),
        });
        for part in parts.chain(widgets) {
            if let Part::Function(id) = &part
                && let FunctionKind::Script(script) = &show.functions[id].kind
            {
                if script.fixtures().any(|lamp| join.like.contains(&lamp)) {
                    join.scripts.push(part);
                }
                continue;
            }
            let mut sides: Vec<(Duty, BTreeSet<FixtureId>)> = Vec::new();
            for &other in &join.like {
                let duty = Duty::of(show, &part, other);
                match sides.iter_mut().find(|(known, _)| *known == duty) {
                    Some((_, lamps)) => _ = lamps.insert(other),
                    None => sides.push((duty, [other].into())),
                }
            }
            match &sides[..] {
                [] => {}
                [(duty, _)] if duty.is_empty() => {}
                [_] => join.agreed.push(part),
                _ => {
                    let sides: Vec<_> = sides.into_iter().map(|(_, lamps)| lamps).collect();
                    match join.questions.iter_mut().find(|known| known.sides == sides) {
                        Some(known) => known.parts.push(part),
                        None => join.questions.push(Question { sides, parts: vec![part] }),
                    }
                }
            }
        }
        join.questions.sort_by_key(|question| std::cmp::Reverse(question.parts.len()));
        join
    }

    /// `follow` has the lamp to follow for each question, by its place. Without an answer, the lamp gets nothing there.
    pub fn commands(&self, show: &Show, follow: &BTreeMap<usize, FixtureId>) -> Vec<Command> {
        let (Some(lamp), Some(&first)) = (self.lamp, self.like.first()) else { return Vec::new() };
        let mut commands = Vec::new();
        let (own, other) = (&show.fixtures[&lamp], &show.fixtures[&first]);
        let same = self.like.iter().map(|id| &show.fixtures[id]).all(|it| {
            (&it.merge, &it.no_fade, &it.modifiers)
                == (&other.merge, &other.no_fade, &other.modifiers)
        });
        let mut new = own.clone();
        if same {
            (new.merge, new.no_fade) = (other.merge.clone(), other.no_fade.clone());
            new.modifiers = other.modifiers.clone();
        }
        if new != *own {
            commands.push(Command::PutFixture(lamp, new));
        }
        let agreed = self.agreed.iter().map(|part| (part, first));
        let answered = self.questions.iter().enumerate().filter_map(|(at, question)| {
            let follow = *follow.get(&at)?;
            Some(question.parts.iter().map(move |part| (part, follow)))
        });
        for (part, follow) in agreed.chain(answered.flatten()) {
            let duty = Duty::of(show, part, follow);
            if Duty::of(show, part, lamp) != duty {
                commands.extend(duty.give(show, part, lamp, follow, &self.like));
            }
        }
        commands
    }
}
