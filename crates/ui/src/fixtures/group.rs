//! The grid of a fixture group, where matrices find the heads.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Cell, Command, Direction, FixtureGroup, FixtureId, GroupHead, GroupId, Show};
use qlcrs_language::{count, text, tr, translate};

use super::details::Totals;
use super::rows::members;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::Session;
use crate::shared::fixture_picker::pick_heads;
use crate::shared::name_field::{NameField, Named};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::{divider, focus_ring, number, tool, toolbar};
use crate::shared::steady::steady;
use crate::theme::{colours, sizes};

actions!(
    fixture_group,
    [GoRight, GoLeft, GoDown, GoUp, MoveRight, MoveLeft, MoveDown, MoveUp, ClearCell]
);

/// Where the keys for the grid work.
const GRID: &str = "GroupGrid";

pub fn bindings() -> Vec<KeyBinding> {
    let grid = Some(GRID);
    vec![
        KeyBinding::new("right", GoRight, grid),
        KeyBinding::new("left", GoLeft, grid),
        KeyBinding::new("down", GoDown, grid),
        KeyBinding::new("up", GoUp, grid),
        KeyBinding::new(main_key!("right"), MoveRight, grid),
        KeyBinding::new(main_key!("left"), MoveLeft, grid),
        KeyBinding::new(main_key!("down"), MoveDown, grid),
        KeyBinding::new(main_key!("up"), MoveUp, grid),
        KeyBinding::new("delete", ClearCell, grid),
    ]
}

// In rems, with the gap to the next one.
const CELL_WIDTH: f32 = 7.0;
const CELL_HEIGHT: f32 = 5.5;
const GAP: f32 = 0.25;

/// As many columns or rows as QLC+ allows.
pub const SIDES: RangeInclusive<u32> = 1..=999;

const FILLS: [(&str, QlcIcon, &str, Direction); 4] = [
    (
        "fill-right",
        QlcIcon::Right,
        text!("Add heads to the right, from the selected cell"),
        Direction::Right,
    ),
    (
        "fill-left",
        QlcIcon::Left,
        text!("Add heads to the left, from the selected cell"),
        Direction::Left,
    ),
    (
        "fill-down",
        QlcIcon::Down,
        text!("Add heads downwards, from the selected cell"),
        Direction::Down,
    ),
    ("fill-up", QlcIcon::Up, text!("Add heads upwards, from the selected cell"), Direction::Up),
];

pub struct GroupEditor {
    session: Entity<Session>,
    group: GroupId,
    name: Entity<NameField>,
    columns: Entity<NumberField>,
    rows: Entity<NumberField>,
    /// What `cells` was made from.
    show: Arc<Show>,
    cells: BTreeMap<(u32, u32), GroupHead>,
    /// Matrices do not reach them.
    outside: usize,
    totals: Totals,
    selected: Cell,
    scroll: ScrollHandle,
    focus: FocusHandle,
}

/// A head on its way to another cell.
#[derive(Clone)]
struct Dragged {
    group: GroupId,
    from: Cell,
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colours = colours(cx);
        div()
            .px_2()
            .py_1()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(colours.edit_ink)
            .bg(colours.raised)
            .text_sm()
            .child(self.name.clone())
    }
}

/// The next cell, unless the grid ends there.
fn beside(group: &FixtureGroup, cell: Cell, direction: Direction) -> Option<Cell> {
    let next = match direction {
        Direction::Right => Cell { x: cell.x + 1, ..cell },
        Direction::Left => Cell { x: cell.x.checked_sub(1)?, ..cell },
        Direction::Down => Cell { y: cell.y + 1, ..cell },
        Direction::Up => Cell { y: cell.y.checked_sub(1)?, ..cell },
    };
    group.is_inside(next).then_some(next)
}

impl GroupEditor {
    pub fn new(
        session: Entity<Session>,
        id: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let show = session.read(cx).now().show.clone();
        let size = show.groups.get(&id).map_or((1, 1), |group| (group.width, group.height));
        let name = cx.new(|cx| {
            NameField::new(session.clone(), Named::Group(id), tr!("Fixture group name"), window, cx)
        });
        let columns =
            cx.new(|cx| NumberField::new("columns", tr!("Width"), size.0, SIDES, window, cx));
        let rows = cx.new(|cx| NumberField::new("rows", tr!("Height"), size.1, SIDES, window, cx));
        cx.subscribe(&columns, |this, _, Chosen(width), cx| {
            this.edit(text!("Resize {name}"), cx, |group| group.width = *width);
        })
        .detach();
        cx.subscribe(&rows, |this, _, Chosen(height), cx| {
            this.edit(text!("Resize {name}"), cx, |group| group.height = *height);
        })
        .detach();
        let mut this = Self {
            session,
            group: id,
            name,
            columns,
            rows,
            show: Arc::default(),
            cells: BTreeMap::new(),
            outside: 0,
            totals: Totals::default(),
            selected: Cell { x: 0, y: 0 },
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.session.read(cx).now();
        let (show, operating) = (now.show.clone(), now.live.operating);
        self.columns.update(cx, |field, cx| field.disable(operating, window, cx));
        self.rows.update(cx, |field, cx| field.disable(operating, window, cx));
        if let Some(group) = self.session.read(cx).ahead().groups.get(&self.group) {
            self.columns.update(cx, |field, cx| field.follow(group.width, window, cx));
            self.rows.update(cx, |field, cx| field.follow(group.height, window, cx));
        }
        if Arc::ptr_eq(&show, &self.show) {
            return;
        }
        self.show = show.clone();
        let Some(group) = show.groups.get(&self.group) else { return };
        let (inside, outside): (Vec<&GroupHead>, Vec<_>) =
            group.heads.iter().partition(|head| group.is_inside(head.cell()));
        self.cells = inside.into_iter().map(|head| ((head.y, head.x), *head)).collect();
        self.outside = outside.len();
        self.totals = Totals::of(&show, members(&show, self.group));
        if !group.is_inside(self.selected) {
            self.selected = Cell { x: 0, y: 0 };
        }
        cx.notify();
    }

    pub fn focus_name(&self, window: &mut Window, cx: &mut App) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    /// Takes a name or number that is still being typed.
    pub fn finish_typing(&self, cx: &mut App) {
        self.name.update(cx, |name, cx| name.finish(cx));
        self.columns.update(cx, |field, cx| field.finish(cx));
        self.rows.update(cx, |field, cx| field.finish(cx));
    }

    /// Not in the middle of a show, because matrices draw on the grid.
    fn can_edit(&self, cx: &App) -> bool {
        !self.session.read(cx).now().live.operating
    }

    /// `label` has the name of the group in it.
    fn edit(
        &mut self,
        label: &'static str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut FixtureGroup),
    ) {
        let ahead = self.session.read(cx).ahead();
        let Some(before) = ahead.groups.get(&self.group).filter(|_| self.can_edit(cx)) else {
            return;
        };
        let mut after = before.clone();
        change(&mut after);
        if after != *before {
            let label = qlcrs_language::fill(label, &[("name", &before.name)]);
            let command = Command::PutGroup(self.group, after);
            self.session.update(cx, |session, cx| session.edit(label, vec![command], cx));
        }
    }

    fn select(&mut self, cell: Cell, window: &Window, cx: &mut Context<Self>) {
        self.selected = cell;
        // Into view.
        let rem = f32::from(window.rem_size());
        let seen = self.scroll.bounds().size;
        let offset = self.scroll.offset();
        let near = |offset: Pixels, seen: Pixels, at: u32, size: f32| {
            let (from, size) = (px(at as f32 * size * rem), px(size * rem));
            offset.min(-from + (seen - size).max(px(0.0))).max(-from)
        };
        self.scroll.set_offset(point(
            near(offset.x, seen.width, cell.x, CELL_WIDTH),
            near(offset.y, seen.height, cell.y, CELL_HEIGHT),
        ));
        cx.notify();
    }

    fn go(&mut self, direction: Direction, window: &Window, cx: &mut Context<Self>) {
        let group = self.show.groups.get(&self.group);
        if let Some(cell) = group.and_then(|group| beside(group, self.selected, direction)) {
            self.select(cell, window, cx);
        }
    }

    fn exchange(&mut self, from: Cell, to: Cell, window: &Window, cx: &mut Context<Self>) {
        self.edit(text!("Arrange heads in {name}"), cx, |group| group.swap(from, to));
        self.select(to, window, cx);
    }

    fn shift(&mut self, direction: Direction, window: &Window, cx: &mut Context<Self>) {
        let group = self.show.groups.get(&self.group).filter(|_| self.can_edit(cx));
        if let Some(cell) = group.and_then(|group| beside(group, self.selected, direction)) {
            self.exchange(self.selected, cell, window, cx);
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let cell = self.selected;
        self.edit(text!("Remove a head from {name}"), cx, |group| group.clear(cell));
    }

    fn ask_for_heads(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.show.groups.get(&self.group).filter(|_| self.can_edit(cx)) else {
            return;
        };
        let without = group.heads.iter().map(|head| (head.fixture, head.head)).collect();
        let this = cx.weak_entity();
        let title = match direction {
            Direction::Right => tr!("Add heads to the right"),
            Direction::Left => tr!("Add heads to the left"),
            Direction::Down => tr!("Add heads downwards"),
            Direction::Up => tr!("Add heads upwards"),
        };
        pick_heads(title, self.show.clone(), without, window, cx, move |heads, cx| {
            // The group may be gone by now.
            _ = this.update(cx, |this, cx| this.fill(direction, &heads, cx));
        });
    }

    fn fill(&mut self, direction: Direction, heads: &[(FixtureId, u16)], cx: &mut Context<Self>) {
        let from = self.selected;
        let mut left = 0;
        let mut next = from;
        let mut replaced = 0;
        self.edit(text!("Add heads to {name}"), cx, |group| {
            let before = group.heads.len();
            left = group.fill(from, direction, heads.iter().copied());
            replaced = before + heads.len() - left - group.heads.len();
            for _ in left..heads.len() {
                next = beside(group, next, direction).unwrap_or(next);
            }
        });
        // Where the next ones go, as in QLC+.
        self.selected = next;
        let replaced = match replaced {
            0 => None,
            _ => Some(count!(
                replaced,
                "1 head was replaced and is not in the group any more.",
                "{count} heads were replaced and are not in the group any more."
            )),
        };
        let left = match left {
            0 => None,
            _ => Some(count!(
                left,
                "1 head did not fit into the grid.",
                "{count} heads did not fit into the grid."
            )),
        };
        let told: Vec<_> = replaced.into_iter().chain(left).collect();
        if !told.is_empty() {
            self.session.update(cx, |session, cx| session.tell(told.join(" "), cx));
        }
        cx.notify();
    }

    fn cell(
        &self,
        cell: Cell,
        size: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let head = self.cells.get(&(cell.y, cell.x));
        let fixture = head.and_then(|head| Some((head, self.show.fixtures.get(&head.fixture)?)));
        let selected = self.selected == cell;
        let gap = size.height * (GAP / CELL_HEIGHT);
        let place = tr!("column {column}, row {row}", column = cell.x + 1, row = cell.y + 1);
        let look = div()
            .id(SharedString::from(format!("cell-{}-{}", cell.x, cell.y)))
            .test_support()
            .role(Role::Cell)
            .aria_selected(selected)
            .absolute()
            .left(size.width * cell.x as f32)
            .top(size.height * cell.y as f32)
            .w(size.width - gap)
            .h(size.height - gap)
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(colours.line)
            .bg(if head.is_some() { colours.raised } else { colours.well })
            .when(selected, |cell| {
                cell.border_2().border_color(colours.edit_ink).bg(colours.edit_soft)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.select(cell, window, cx);
                }),
            );
        let group = self.group;
        let look = look.when(self.can_edit(cx), |look| {
            look.can_drop(move |dragged, _, _| {
                let dragged = dragged.downcast_ref::<Dragged>();
                dragged.is_some_and(|dragged| dragged.group == group)
            })
            .drag_over::<Dragged>(move |style, _, _, _| {
                style.border_2().border_color(colours.edit_ink)
            })
            .on_drop(cx.listener(move |this, dragged: &Dragged, window, cx| {
                this.exchange(dragged.from, cell, window, cx);
            }))
        });
        let Some((head, fixture)) = fixture else {
            return look.aria_label(tr!("Empty, {place}", place));
        };
        let name = SharedString::from(fixture.name.clone());
        let facts = format!(
            "H:{} A:{} U:{}",
            u32::from(head.head) + 1,
            u32::from(fixture.address) + 1,
            u32::from(fixture.universe) + 1
        );
        let tip = SharedString::from(format!("{name}\n{facts}"));
        look.aria_label(tr!(
            "{name}, head {number}, {place}",
            name,
            number = u32::from(head.head) + 1,
            place
        ))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .when(self.can_edit(cx), |look| {
            let dragged = Dragged { group, from: cell, name: name.clone() };
            look.child(steady()).on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
        })
        .child(
            v_flex()
                .size_full()
                .px_2()
                .justify_center()
                .child(div().text_sm().line_height(rems(1.2)).w_full().line_clamp(3).child(name))
                .child(number(facts).text_xs().truncate().text_color(colours.ink_muted)),
        )
    }

    /// Draws only the cells in sight.
    fn grid(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (width, height) =
            self.show.groups.get(&self.group).map_or((0, 0), |group| (group.width, group.height));
        let rem = window.rem_size();
        let cell = size(rems(CELL_WIDTH).to_pixels(rem), rems(CELL_HEIGHT).to_pixels(rem));
        let offset = self.scroll.offset();
        let view = window.viewport_size();
        let in_sight = |offset: Pixels, view: Pixels, cell: Pixels, all: u32| {
            let first = (-offset / cell).max(0.0) as u32;
            first..(first + (view / cell) as u32 + 2).min(all)
        };
        let columns = in_sight(offset.x, view.width, cell.width, width);
        let rows = in_sight(offset.y, view.height, cell.height, height);
        let cells: Vec<_> = rows
            .flat_map(|y| columns.clone().map(move |x| Cell { x, y }))
            .map(|at| self.cell(at, cell, cx))
            .collect();
        div()
            .id("grid")
            .role(Role::Grid)
            .aria_label(tr!("Fixture group"))
            .key_context(GRID)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &GoRight, window, cx| {
                this.go(Direction::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoLeft, window, cx| {
                this.go(Direction::Left, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoDown, window, cx| {
                this.go(Direction::Down, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GoUp, window, cx| this.go(Direction::Up, window, cx)))
            .on_action(cx.listener(|this, _: &MoveRight, window, cx| {
                this.shift(Direction::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveLeft, window, cx| {
                this.shift(Direction::Left, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.shift(Direction::Down, window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.shift(Direction::Up, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ClearCell, _, cx| this.clear(cx)))
            .size_full()
            .rounded(sizes(cx).radius_sm)
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .track_scroll(&self.scroll)
            .overflow_scroll()
            .child(
                div()
                    .relative()
                    .w(cell.width * width as f32)
                    .h(cell.height * height as f32)
                    .children(cells),
            )
    }
}

impl Render for GroupEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_edit = self.can_edit(cx);
        let filled = self.cells.contains_key(&(self.selected.y, self.selected.x));
        let fills = FILLS.map(|(id, icon, name, direction)| {
            tool(id, icon, translate(name), can_edit).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.ask_for_heads(direction, window, cx);
                },
            ))
        });
        v_flex()
            .size_full()
            .min_w_0()
            .child(
                h_flex()
                    .flex_wrap()
                    .p_2()
                    .gap_3()
                    .child(self.name.clone())
                    .child(self.columns.clone())
                    .child(self.rows.clone()),
            )
            .child(
                h_flex()
                    .id("group-totals")
                    .test_support()
                    .flex_shrink_0()
                    .flex_wrap()
                    .px_3()
                    .pb_2()
                    .gap_x_4()
                    .text_sm()
                    .child(tr!("Weight: {weight}", weight = self.totals.weight()))
                    .child(tr!("Power: {power}", power = self.totals.power())),
            )
            .child(
                toolbar(cx).children(fills).child(divider(cx)).child(
                    tool(
                        "clear-cell",
                        QlcIcon::Remove,
                        tr!("Remove the selected head"),
                        can_edit && filled,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                ),
            )
            .when(self.outside > 0, |view| {
                let what = count!(
                    self.outside,
                    "1 head is outside the grid, so matrices leave it out.",
                    "{count} heads are outside the grid, so matrices leave them out."
                );
                view.child(div().id("outside").test_support().px_3().pt_2().text_sm().child(what))
            })
            .child(div().flex_1().min_h_0().p_3().child(self.grid(window, cx)))
    }
}
