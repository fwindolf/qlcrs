//! The fixtures of a scene as a table of the modern look: what each of them does, by kind of channel.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{ChannelDef, FixtureId, Show};
use qlcrs_language::{count, tr};

use super::channels::{self, Aspect, Channel, Ticked};
use super::{Fader, SceneEditor, View, has_table, position};
use crate::shared::parts::{empty, number};
use crate::shared::position_dialog::degrees;
use crate::shared::range_picker::holds;
use crate::theme::{colours, readable_on, sizes};

/// In rems.
const NAME: f32 = 10.0;
/// Less room than this for the table and the inspector side by side, and the inspector goes below.
const NARROW: f32 = 60.0;
const LIST: f32 = 21.0;

/// The columns with their part of the room. What is set less often shares the last one.
const COLUMNS: [Column; 7] = [
    Column(&[Aspect::Position], 7.0),
    Column(&[Aspect::Dimmer], 5.5),
    Column(&[Aspect::Colour], 4.5),
    Column(&[Aspect::Gobo], 5.5),
    Column(&[Aspect::Beam], 5.5),
    Column(&[Aspect::Shutter], 5.0),
    Column(&[Aspect::Speed, Aspect::Effect, Aspect::Other], 4.5),
];

/// What it is about, and its width in rems, which grows and shrinks with the others.
#[derive(Clone, Copy)]
struct Column(&'static [Aspect], f32);

impl Column {
    fn name(self) -> &'static str {
        match self.0 {
            [Aspect::Beam] => tr!("Beam"),
            [.., last] => last.name(),
            [] => "",
        }
    }

    fn cell(self) -> Div {
        div().flex_grow(1.0).flex_shrink(1.0).flex_basis(rems(self.1)).min_w_0()
    }
}

/// Fixtures of the same type and mode, under its name.
pub(super) struct Type {
    pub key: SharedString,
    pub name: SharedString,
    pub fixtures: Vec<FixtureId>,
}

enum Row {
    Type(SharedString, SharedString, Rc<Vec<FixtureId>>),
    Fixture(FixtureId),
}

/// The types in the order of their first fixture.
pub(super) fn types(show: &Show, fixtures: Vec<FixtureId>) -> Vec<Type> {
    let mut types: Vec<Type> = Vec::new();
    for id in fixtures {
        let Some(fixture) = show.fixtures.get(&id) else { continue };
        let key = format!("type-{}-{}", fixture.def.0, fixture.mode);
        match types.iter_mut().find(|known| known.key == key) {
            Some(known) => known.fixtures.push(id),
            None => {
                let model = show.definitions.get(&fixture.def).map(|def| def.model.clone());
                let name = model.unwrap_or_else(|| fixture.def.0.clone()).into();
                types.push(Type { key: key.into(), name, fixtures: vec![id] });
            }
        }
    }
    types
}

fn rows(types: Vec<Type>) -> Vec<Row> {
    let rows = types.into_iter().flat_map(|Type { key, name, fixtures }| {
        let all = Rc::new(fixtures);
        let own: Vec<_> = all.iter().copied().map(Row::Fixture).collect();
        std::iter::once(Row::Type(key, name, all)).chain(own)
    });
    rows.collect()
}

fn of_any(show: &Show, aspects: &[Aspect], among: &[FixtureId]) -> Vec<Channel> {
    let found = |aspect: &Aspect| channels::of_aspect(show, *aspect, among.iter().copied());
    aspects.iter().flat_map(found).collect()
}

impl SceneEditor {
    /// Whether the editor shows all fixtures as tiles or in the table.
    pub(super) fn is_overview(&self, cx: &App) -> bool {
        matches!(self.view, View::Tiles | View::General) && has_table(cx)
    }

    /// The fixtures in the order in which the list or table has them.
    pub(super) fn listed(&self, cx: &App) -> Vec<FixtureId> {
        let fixtures = self.fixtures(cx);
        if !self.is_overview(cx) {
            return fixtures;
        }
        types(self.show(cx), fixtures).into_iter().flat_map(|it| it.fixtures).collect()
    }

    pub(super) fn show_in_overview(&self, id: FixtureId, cx: &App) {
        if !self.is_overview(cx) {
            return;
        }
        if self.view == View::Tiles {
            self.tile_to_show.set(Some(id));
            return;
        }
        let rows = rows(types(self.show(cx), self.fixtures(cx)));
        if let Some(row) = rows.iter().position(|row| matches!(row, Row::Fixture(it) if *it == id))
        {
            self.table_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    fn tiles_or_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.view {
            View::Tiles => self.tiles(cx),
            _ => self.rows(cx),
        }
    }

    pub(super) fn select_all_of(&mut self, all: &[FixtureId], cx: &mut Context<Self>) {
        self.picked.clear();
        self.selected = all.iter().copied().collect();
        self.anchor = all.first().copied();
        cx.notify();
    }

    /// Those of them that the scene sets, or somebody right now.
    pub(super) fn set_of(&self, all: Vec<Channel>, cx: &App) -> Vec<Channel> {
        let values = self.values(cx);
        let is_set = |channel: &Channel| {
            values.is_some_and(|all| channels::ticked(all, &[*channel]) == Ticked::All)
                || self.held_value(Fader::Channel(*channel), cx).is_some()
        };
        all.into_iter().filter(is_set).collect()
    }

    /// All fixtures, and beside them what the selected ones do.
    pub(super) fn overview(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        if self.has_inspector_elsewhere || self.is_wide {
            return v_flex().size_full().child(self.tiles_or_rows(cx));
        }
        let room = window.viewport_size().width / window.rem_size() - LIST;
        let (list, inspector) = (self.tiles_or_rows(cx), self.inspector(window, cx));
        let edge = colours(cx).line;
        match room < NARROW {
            true => v_flex()
                .size_full()
                .child(div().flex_1().min_h_0().child(list))
                .child(div().h(relative(0.5)).border_t_1().border_color(edge).child(inspector)),
            false => h_flex()
                .size_full()
                .items_stretch()
                .child(div().flex_1().min_w_0().child(list))
                .child(
                    div()
                        .w(sizes(cx).inspector)
                        .flex_shrink_0()
                        .border_l_1()
                        .border_color(edge)
                        .child(inspector),
                ),
        }
    }

    fn rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let fixtures = self.fixtures(cx);
        if fixtures.is_empty() {
            return empty(self.without_fixtures(cx), None, cx).into_any_element();
        }
        let show = self.show(cx).clone();
        let look = colours(cx);
        let has = |column: &&Column| !of_any(&show, column.0, &fixtures).is_empty();
        let columns: Rc<Vec<_>> = Rc::new(COLUMNS.iter().filter(has).copied().collect());
        let names =
            columns.iter().map(|column| column.cell().px_2().truncate().child(column.name()));
        let head = h_flex()
            .flex_shrink_0()
            .h(sizes(cx).row_sm)
            .px_2()
            .gap_1()
            .text_sm()
            .text_color(look.ink_muted)
            .child(div().w(rems(NAME)).flex_shrink_0().px_1().child(count!(
                fixtures.len(),
                "{count} fixture",
                "{count} fixtures"
            )))
            .children(names);
        let rows = Rc::new(rows(types(&show, fixtures)));
        let list = uniform_list(
            "scene-table",
            rows.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let row = |row: &Row| match row {
                    Row::Type(key, name, all) => this.type_row(key, name, all.clone(), cx),
                    Row::Fixture(id) => this.fixture_row(*id, &columns, cx),
                };
                rows[range].iter().map(row).collect::<Vec<_>>()
            }),
        );
        v_flex()
            .size_full()
            .p_2()
            .child(head)
            .child(
                div()
                    .id("scene-fixtures")
                    .test_support()
                    .role(Role::ListBox)
                    .aria_label(tr!("Fixtures"))
                    .track_focus(&self.list)
                    .tab_index(0)
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        if this.press_in_list(&event.keystroke, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .border_1()
                    .border_color(transparent_black())
                    .focus_visible(|list| list.border_color(look.edit_ink))
                    .flex_1()
                    .min_h_0()
                    .child(list.size_full().track_scroll(&self.table_scroll)),
            )
            .into_any_element()
    }

    /// A click selects all fixtures of the type.
    fn type_row(
        &self,
        key: &SharedString,
        name: &SharedString,
        all: Rc<Vec<FixtureId>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = colours(cx);
        h_flex()
            .id(key.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(name.clone())
            .h(sizes(cx).row_sm)
            .w_full()
            .px_2()
            .gap_2()
            .text_sm()
            .text_color(look.ink_muted)
            .hover(|row| row.text_color(look.ink))
            .child(div().truncate().child(name.clone()))
            .child(number(all.len().to_string()))
            .on_click(cx.listener(move |this, _, _, cx| this.select_all_of(&all, cx)))
            .into_any_element()
    }

    fn fixture_row(&self, id: FixtureId, columns: &[Column], cx: &mut Context<Self>) -> AnyElement {
        let show = self.show(cx).clone();
        let Some(fixture) = show.fixtures.get(&id) else { return Empty.into_any_element() };
        let (look, on) = (colours(cx), self.selected.contains(&id));
        let radius = sizes(cx).radius_sm;
        let name = h_flex()
            .w(rems(NAME))
            .flex_shrink_0()
            .px_1()
            .gap_2()
            .children(self.light_mark(id, cx))
            .child(div().min_w_0().truncate().child(fixture.name.clone()));
        h_flex()
            .id(("scene-fixture", id.0 as usize))
            .role(Role::ListBoxOption)
            .aria_label(fixture.name.clone())
            .aria_selected(on)
            .test_support()
            .h(sizes(cx).row_sm)
            .w_full()
            .py(sizes(cx).row_gap * 0.5)
            .child(
                h_flex()
                    .relative()
                    .size_full()
                    .px_2()
                    .gap_1()
                    .rounded(radius)
                    .when(on, |row| row.bg(look.edit_soft).text_color(look.edit_ink))
                    .when(!on, |row| row.hover(|style| style.bg(look.hover)))
                    .children(on.then(|| {
                        let mark = div().absolute().left_0().top_0().bottom_0();
                        mark.w(sizes(cx).row_gap * 2.0).rounded_l(radius).bg(look.edit_ink)
                    }))
                    .child(name)
                    .children(columns.iter().map(|column| self.cell(&show, id, *column, cx))),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.select(id, event.modifiers(), cx);
            }))
            .into_any_element()
    }

    /// Empty where the fixture has no such channel, and with an outline where the scene leaves it alone.
    fn cell(&self, show: &Show, id: FixtureId, column: Column, cx: &App) -> Div {
        let aspects = column.0;
        let look = colours(cx);
        let cell =
            column.cell().flex().items_center().h(sizes(cx).control_sm).px_2().gap_2().text_sm();
        let cell = cell.rounded(sizes(cx).radius_sm).border_1().border_color(transparent_black());
        let all = of_any(show, aspects, &[id]);
        if all.is_empty() {
            return cell;
        }
        let set = self.set_of(all, cx);
        let Some(&first) = set.first() else {
            // On a selected row, a line would be as good as none.
            let is_selected = self.selected.contains(&id);
            return cell.border_color(if is_selected { look.edge } else { look.line });
        };
        let cell = cell.bg(look.hover).text_color(look.ink);
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let central = self.central_of(&[id], cx).and_then(|id| show.central_colours.get(&id));
        match aspects {
            [Aspect::Position] => {
                let (at, _) = position::now(show, &[id], value);
                let (pan, tilt) = degrees(show, id);
                let angle = |at: u16, all: u16| f32::from(at) / 65535.0 * f32::from(all);
                let text = format!("{:.0}° {:.0}°", angle(at[0], pan), angle(at[1], tilt));
                cell.child(number(text).truncate())
            }
            [Aspect::Dimmer] => {
                let level = f32::from(value(first)) / 255.0;
                let bar = div().flex_1().min_w_0().h(rems(0.375)).rounded_full();
                let full = div().h_full().w(relative(level)).rounded_full().bg(look.fader_fill);
                let bar = bar.bg(look.fader_back).child(full);
                cell.child(bar).child(number(value(first).to_string()))
            }
            [Aspect::Colour] if let Some(colour) = channels::colour_of(show, id, value) => {
                // White and the like are lamps of their own. Mixed into the colour, it would be a wrong one.
                let more = channels::more_light(show, &set, value);
                let radius = sizes(cx).radius_sm;
                let end = more.len();
                let parts = [colour].into_iter().chain(more).enumerate().map(|(at, colour)| {
                    let part = div().h_full().bg(rgb(colour));
                    let part = if at == 0 { part.flex_1() } else { part.w(rems(0.625)) };
                    part.when(at == 0, |part| part.rounded_l(radius))
                        .when(at == end, |part| part.rounded_r(radius))
                });
                // White could not be told from a light ground.
                let bar = h_flex().flex_1().h(rems(0.875)).rounded(radius).border_1();
                let name = central.map(|central| {
                    let ink = readable_on(rgb(colour));
                    let name = div().absolute().inset_0().px_1().text_xs().truncate();
                    name.line_height(relative(1.0)).text_color(ink).child(central.name.clone())
                });
                let bar = bar.relative().border_color(look.edge).children(parts).children(name);
                cell.px_1().child(bar)
            }
            _ => {
                let Some(def) = show.channel(id, first.1) else { return cell };
                let ranges = self.ranges(first, def, cx);
                let sign = ranges.and_then(|ranges| ranges.picture(rems(1.0), cx));
                let more = (set.len() > 1).then(|| format!("+{}", set.len() - 1));
                // The sign shows which colour of its wheel this is.
                let name = match central.filter(|_| aspects == [Aspect::Colour]) {
                    Some(central) => central.name.clone(),
                    None => said(def, value(first)),
                };
                cell.children(sign)
                    .child(div().min_w_0().truncate().child(name))
                    .children(more.map(|more| number(more).text_color(look.ink_muted)))
            }
        }
    }
}

/// The range that a value is in, or the channel with the number.
pub(super) fn said(def: &ChannelDef, value: u8) -> String {
    let range = def.capabilities.iter().filter(|_| def.capabilities.len() > 1);
    let range = range.clone().find(|range| holds(range, value));
    match range.filter(|range| !range.name.is_empty()) {
        Some(range) => range.name.clone(),
        None => format!("{} {value}", def.name),
    }
}
