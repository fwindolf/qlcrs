//! The page in the modern look: the list on the left, the addresses of a universe in the middle, and what is
//! selected on the right.

use gpui_kit::assets::IconName;
use gpui_kit::component::tab::Tab;
use gpui_kit::component::{Disableable as _, StyledExt as _};
use qlcrs_core::{Fixture, UNIVERSE_SIZE};

use super::details::{fact, facts};
use super::*;
use crate::functions::form::label;
use crate::functions::inspector::inspector;
use crate::shared::channel_mark::channel_mark;
use crate::shared::panel::beside as side_by_side;
use crate::shared::panel::{after, before, panel, split};
use crate::shared::spot::{Spot, Spotted as _};

/// The list at first, and at least.
const LIST_WIDTH: [Rems; 2] = [rems(24.0), rems(19.0)];

/// How many addresses are beside each other.
const COLUMNS: usize = 32;

/// A narrower part of a fixture has no room for its name.
const NAMED: usize = 4;

/// More channels than these scroll.
const CHANNELS: usize = 24;

/// The part of a fixture that is in one line.
struct Part {
    id: FixtureId,
    line: usize,
    from: usize,
    length: usize,
    is_first: bool,
    /// The name is in the first part that has room for it.
    is_named: bool,
    /// Fixtures of another type than the one before have the other shade.
    is_even: bool,
}

/// The line, the place in it and the length of each part of these addresses. What is too long goes on at the start
/// of the next line.
fn pieces(first: usize, end: usize) -> Vec<(usize, usize, usize)> {
    let lines = first / COLUMNS..end.div_ceil(COLUMNS);
    let piece = |line: usize| {
        let (from, to) = (first.max(line * COLUMNS), end.min((line + 1) * COLUMNS));
        (line, from % COLUMNS, to - from)
    };
    lines.map(piece).collect()
}

fn parts(show: &Show, universe: u16) -> Vec<Part> {
    let ids = show.fixtures.iter().filter(|(_, it)| it.universe == universe).map(|(&id, _)| id);
    let mut is_even = false;
    let mut before = None;
    let mut parts = Vec::new();
    for id in in_order(show, ids) {
        let fixture = &show.fixtures[&id];
        if before.replace(&fixture.def).is_some_and(|before| *before != fixture.def) {
            is_even = !is_even;
        }
        let first = usize::from(fixture.address);
        let end = (first + show.channel_count(fixture).max(1)).min(UNIVERSE_SIZE);
        let pieces = pieces(first, end);
        let named = pieces.iter().position(|&(_, _, length)| length >= NAMED);
        parts.extend(pieces.into_iter().enumerate().map(|(index, (line, from, length))| Part {
            id,
            line,
            from,
            length,
            is_first: index == 0,
            is_named: named == Some(index),
            is_even,
        }));
    }
    parts
}

impl Fixtures {
    pub(super) fn modern(
        &self,
        list: AnyElement,
        beside: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let [width, least] = LIST_WIDTH.map(|width| width.to_pixels(window.rem_size()));
        let all = self.tools(cx);
        let name = match self.in_channels {
            true => tr!("Channel group"),
            false => tr!("Fixture"),
        };
        let can_add = self.can_edit(cx) && !(self.in_channels && self.show.fixtures.is_empty());
        let add = Button::new("add-fixture")
            .icon(IconName::Plus)
            .label(name)
            .disabled(!can_add)
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let foot = h_flex()
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .border_t_1()
            .border_color(colours(cx).line)
            .child(div().child(add).spot(Spot::NewFixture))
            .child(div().flex_1());
        let (foot, middle, right) = match self.in_channels {
            true => (foot.children([all.up, all.down, all.properties, all.delete]), beside, None),
            false => {
                let tools = h_flex()
                    .gap_1()
                    .children([all.properties])
                    .child(all.group)
                    .children([all.ungroup, all.delete])
                    .spot(Spot::AboutFixtures);
                let middle = match &self.beside {
                    Beside::Group(..) => beside,
                    _ => self.addresses([all.channels, all.remap], cx).into_any_element(),
                };
                let right = self.about(tools.into_any_element(), cx).into_any_element();
                (foot.children([all.panel, all.import, all.export]), middle, Some(right))
            }
        };
        let list = v_flex().size_full().child(div().flex_1().min_h_0().child(list)).child(foot);
        let middle = match right {
            Some(right) => side_by_side(middle, right, cx),
            None => panel(middle, cx),
        };
        split("fixtures-modern", Axis::Horizontal)
            .child(resizable_panel().size(width).size_range(least..Pixels::MAX).child(before(
                panel(list, cx),
                Axis::Horizontal,
                cx,
            )))
            .child(resizable_panel().child(after(middle, Axis::Horizontal, cx)))
    }

    /// The universe of what is selected.
    fn universe(&self) -> u16 {
        let of = |row: &Row| match row {
            Row::Universe(universe) => Some(*universe),
            row => Some(self.show.fixtures.get(&row.fixture()?)?.universe),
        };
        let first = || self.show.fixtures.values().map(|fixture| fixture.universe).min();
        self.selected.iter().find_map(of).or_else(first).unwrap_or_default()
    }

    fn select_rows(&mut self, rows: BTreeSet<Row>, window: &mut Window, cx: &mut Context<Self>) {
        let fixtures = rows.iter().filter_map(|row| self.show.fixtures.get(&row.fixture()?));
        self.open.extend(fixtures.map(|fixture| Row::Universe(fixture.universe).item()));
        self.selected = rows;
        self.reveal = true;
        self.list(cx);
        self.show_beside(window, cx);
    }

    fn addresses(&self, tools: [Button; 2], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let universe = self.universe();
        let fixtures = self.show.fixtures.iter().filter(|(_, it)| it.universe == universe);
        let totals = Totals::of(&self.show, fixtures.map(|(&id, _)| id));
        let universes: BTreeSet<u16> =
            self.show.fixtures.values().map(|fixture| fixture.universe).collect();
        let universes: Vec<_> = universes.into_iter().collect();
        let switch = (universes.len() > 1).then(|| {
            TabBar::new("mapped-universe")
                .segmented()
                .selected_index(universes.iter().position(|it| *it == universe).unwrap_or(0))
                .children(universes.iter().map(|it| Tab::new().label((it + 1).to_string())))
                .on_click(cx.listener(move |this, &at: &usize, window, cx| {
                    this.select_rows(BTreeSet::from([Row::Universe(universes[at])]), window, cx);
                }))
        });
        let used = tr!("{used} of {all} channels", used = totals.channels, all = UNIVERSE_SIZE);
        let header = h_flex()
            .h(sizes(cx).row_lg)
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .child(div().truncate().font_semibold().child(universe_name(&self.show, universe)))
            .child(number(used).flex_shrink_0().text_sm().text_color(look.ink_muted))
            .child(div().flex_1())
            .children(switch)
            .child(h_flex().gap_1().children(tools).spot(Spot::Channels));
        let mut lines: Vec<Vec<AnyElement>> =
            (0..UNIVERSE_SIZE / COLUMNS).map(|_| Vec::new()).collect();
        for part in parts(&self.show, universe) {
            lines[part.line].push(self.part(&part, cx).into_any_element());
        }
        let lines = lines.into_iter().enumerate().map(|(line, parts)| {
            let first = number(format!("{:03}", line * COLUMNS + 1))
                .w_8()
                .flex_shrink_0()
                .text_xs()
                .text_color(look.ink_muted);
            let cells = div().relative().flex_1().h_full().rounded(sizes(cx).radius_sm);
            h_flex()
                .flex_1()
                .min_h(sizes(cx).row_sm)
                .max_h(sizes(cx).row_lg)
                .gap_2()
                .child(first)
                .child(cells.border_1().border_color(look.line).children(parts))
        });
        v_flex().size_full().spot(Spot::Addresses).child(header).child(
            v_flex()
                .id("addresses")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_4()
                .pb_4()
                .gap_1()
                .children(lines),
        )
    }

    /// The list has the same fixtures for the keyboard.
    fn part(&self, part: &Part, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let (id, fixture) = (part.id, &self.show.fixtures[&part.id]);
        let is_selected = self.selected.iter().any(|row| row.fixture() == Some(id));
        let shade = if part.is_even { look.fixture_even } else { look.fixture_odd };
        let frames = &self.session.read(cx).mirror.frames;
        let lights = part.is_named.then(|| self.looks.get(&id)).flatten();
        let lights = lights.map_or(Vec::new(), |look| look.lights(frames));
        let title = format!("{}, {}", fixture.name, address_range(&self.show, fixture));
        let hint = title.clone();
        let text = part.is_named.then(|| {
            h_flex()
                .size_full()
                .px_1()
                .gap_1()
                .child(div().flex_1().min_w_0().text_xs().truncate().child(fixture.name.clone()))
                .children(lights.into_iter().take(1).map(|light| lamp(light, look)))
        });
        let at = |cell: usize| relative(cell as f32 / COLUMNS as f32);
        let block = div()
            .size_full()
            .overflow_hidden()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(if is_selected { look.edit_ink } else { shade })
            .bg(if is_selected { look.edit_soft } else { shade })
            .children(text);
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(at(part.from))
            .w(at(part.length))
            .pr(px(2.0))
            .id((if part.is_first { "mapped" } else { "mapped-on" }, id.0 as usize))
            .test_support()
            .role(Role::Button)
            .aria_label(title)
            .aria_selected(is_selected)
            .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let mut rows = BTreeSet::new();
                if event.modifiers().secondary(cx) {
                    rows =
                        this.selected.iter().copied().filter(|it| it.fixture().is_some()).collect();
                }
                let others = rows.len();
                rows.retain(|row| row.fixture() != Some(id));
                // A second click takes it out again.
                if rows.len() == others {
                    rows.insert(Row::Fixture(id));
                }
                this.select_rows(rows, window, cx);
                if event.click_count() == 2 && this.can_edit(cx) {
                    this.change_fixture(window, cx);
                }
            }))
            .child(block)
    }

    fn about(&self, tools: AnyElement, cx: &App) -> Stateful<Div> {
        let heading = |name: String| div().truncate().font_semibold().child(name);
        let (name, totals) = match &self.beside {
            Beside::Fixture(id) => match self.show.fixtures.get(id) {
                Some(fixture) => return self.about_one(*id, fixture, tools, cx),
                None => return inspector([], cx),
            },
            Beside::Totals(name, totals) => (name.clone(), *totals),
            Beside::Group(id, _) => {
                let name = self.show.groups.get(id).map(|group| group.name.clone());
                (name.unwrap_or_default(), Totals::of(&self.show, members(&self.show, *id)))
            }
        };
        let sums = facts()
            .child(fact(tr!("Fixtures"), totals.fixtures.to_string(), cx))
            .child(fact(tr!("Channels"), totals.channels.to_string(), cx))
            .child(fact(tr!("Weight"), totals.weight(), cx))
            .child(fact(tr!("Power"), totals.power(), cx));
        let about = v_flex().id("totals").test_support().gap_3().child(heading(name)).child(sums);
        inspector([about.into_any_element(), tools], cx)
    }

    fn about_one(
        &self,
        id: FixtureId,
        fixture: &Fixture,
        tools: AnyElement,
        cx: &App,
    ) -> Stateful<Div> {
        let look = colours(cx);
        let show = &self.show;
        let frames = &self.session.read(cx).mirror.frames;
        let lights = self.looks.get(&id).map_or(Vec::new(), |look| look.lights(frames));
        let model = show.definitions.get(&fixture.def);
        let model = model.map(|def| format!("{} {}", def.manufacturer, def.model));
        let totals = Totals::of(show, [id]);
        let groups = show.groups.values();
        let groups = groups.filter(|it| it.heads.iter().any(|head| head.fixture == id));
        let groups: Vec<_> = groups.map(|group| group.name.as_str()).collect();
        let title = v_flex()
            .child(div().truncate().font_semibold().child(fixture.name.clone()))
            .children(model.map(|it| div().text_sm().text_color(look.ink_muted).child(it)));
        let lamps = h_flex().flex_wrap().gap_1();
        let about = v_flex()
            .id("fixture-details")
            .test_support()
            .gap_3()
            .child(title)
            .when(!lights.is_empty(), |it| {
                it.child(lamps.children(lights.into_iter().map(|light| lamp(light, look))))
            })
            .child(
                facts()
                    .child(fact(tr!("Mode"), fixture.mode.clone(), cx))
                    .child(fact(tr!("Universe"), universe_name(show, fixture.universe), cx))
                    .child(fact(tr!("Address"), address_range(show, fixture), cx))
                    .when(!groups.is_empty(), |it| {
                        it.child(fact(tr!("Groups"), groups.join(", "), cx))
                    })
                    .child(fact(tr!("Weight"), totals.weight(), cx))
                    .child(fact(tr!("Power"), totals.power(), cx)),
            );
        let many = show.channel_count(fixture);
        let (first, universe) = (usize::from(fixture.address), usize::from(fixture.universe));
        let values: Vec<_> = (first..first + many)
            .map(|at| frames.get(universe).and_then(|frame| frame.get(at)).copied())
            .collect();
        let of = show.clone();
        let line = sizes(cx).row_sm;
        let list = uniform_list(("channels", id.0 as usize), many, move |range, _, cx| {
            let channels = of.fixtures.get(&id).and_then(|fixture| of.channels(fixture));
            let row = |at: usize| {
                let Some(&channel) = channels.as_ref().and_then(|all| all.get(at)) else {
                    return h_flex().h(line);
                };
                let muted = colours(cx).ink_muted;
                let value = values[at].map_or(String::new(), |value| value.to_string());
                h_flex()
                    .w_full()
                    .h(line)
                    .gap_2()
                    .text_sm()
                    .child(number(format!("{:03}", first + at + 1)).text_color(muted))
                    .child(channel_mark(channel, cx))
                    .child(div().flex_1().min_w_0().truncate().child(channel.name.clone()))
                    .child(number(value))
            };
            range.map(row).collect::<Vec<_>>()
        });
        let channels = v_flex()
            .gap_1()
            .child(label(tr!("Channels"), cx))
            .child(list.h(line * many.min(CHANNELS) as f32));
        inspector([about.into_any_element(), tools, channels.into_any_element()], cx)
    }
}

#[cfg(test)]
mod tests {
    use super::pieces;

    #[test]
    fn a_fixture_goes_on_in_the_next_line() {
        assert_eq!(pieces(0, 32), [(0, 0, 32)]);
        assert_eq!(pieces(63, 70), [(1, 31, 1), (2, 0, 6)]);
        assert_eq!(pieces(40, 100), [(1, 8, 24), (2, 0, 32), (3, 0, 4)]);
    }
}
