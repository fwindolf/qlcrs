//! The window that adds a panel of pixels, as fixtures and a group.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{IndexPath, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Corner, GroupId, NewPanel, PIXEL_ORDERS, Show, UNIVERSE_SIZE};
use qlcrs_language::tr;

use super::group::SIDES;
use super::new_fixture::universe_names;
use crate::session::Session;
use crate::shared::dialog::ask_when;
use crate::shared::number_field::NumberField;
use crate::shared::parts::{form_line, number};
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 48.0;
const HEAD_AND_FOOT: f32 = 13.0;

/// What QLC+ starts with.
const SIDE: u32 = 10;
const SIZE_MM: u32 = 100;
const LARGEST_MM: u32 = 99_999;

/// Behind the order of the colours, when each has two channels.
const FINE: &str = " 16bit";

type Choice = SelectState<Vec<SharedString>>;

struct PanelForm {
    session: Entity<Session>,
    show: Arc<Show>,
    /// [`Session::opened`] of the project that the panel is for.
    opened: u64,
    name: Entity<InputState>,
    universe: Entity<Choice>,
    address: Entity<NumberField>,
    pixel: Entity<Choice>,
    fine: bool,
    columns: Entity<NumberField>,
    rows: Entity<NumberField>,
    width: Entity<NumberField>,
    height: Entity<NumberField>,
    first: Corner,
    snake: bool,
    vertical: bool,
}

/// The last one that has a name, a line or a fixture.
fn last_universe(show: &Show) -> Option<u16> {
    let known = show.universes.keys().copied();
    known.chain(show.fixtures.values().map(|fixture| fixture.universe)).max()
}

/// Where a panel fits, in this universe or a later one: in the first gap that is large enough. One
/// that needs several universes goes behind the other fixtures.
fn free_place(show: &Show, panel: &NewPanel, from: u16) -> Option<(u16, u16)> {
    let lines = if panel.vertical { panel.columns } else { panel.rows };
    let all = panel.line_channels()? * usize::from(lines);
    let end = last_universe(show).map_or(0, |last| last.saturating_add(1)).max(from);
    let places = (from..=end).flat_map(|universe| {
        let fixtures = show.fixtures.values().filter(move |it| it.universe == universe);
        let ends = fixtures.map(|it| usize::from(it.address) + show.channel_count(it));
        let starts: BTreeSet<_> = ends.chain([0]).filter(|&at| at < UNIVERSE_SIZE).collect();
        starts.into_iter().map(move |address| (universe, address))
    });
    let is_whole = |address| all > UNIVERSE_SIZE || address + all <= UNIVERSE_SIZE;
    let mut places = places
        .filter(|&(_, address)| is_whole(address))
        .map(|(universe, address)| (universe, address as u16));
    places.find(|&(universe, address)| NewPanel { universe, address, ..panel.clone() }.fits(show))
}

impl PanelForm {
    fn new(
        session: Entity<Session>,
        last: Option<NewPanel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            if this.opened == session.opened {
                this.show = session.now().show.clone();
            }
            cx.notify();
        })
        .detach();
        let show = session.read(cx).now().show.clone();
        let side = SIDE as u16;
        // A wall has many panels of the same kind.
        let panel = last.unwrap_or_else(|| NewPanel {
            name: String::new(),
            universe: 0,
            address: 0,
            columns: side,
            rows: side,
            pixel: PIXEL_ORDERS[0].into(),
            first: Corner::TopLeft,
            snake: true,
            vertical: false,
            size_mm: (SIZE_MM, SIZE_MM),
        });
        let (universe, address) = free_place(&show, &panel, 0).unwrap_or_default();
        let order = panel.pixel.trim_end_matches(FINE);
        let order_at = PIXEL_ORDERS.iter().position(|&known| known == order).unwrap_or(0);
        let mut choice = |items: Vec<SharedString>, at: usize| {
            let at = Some(IndexPath::default().row(at));
            let choice = cx.new(|cx| SelectState::new(items, at, window, cx));
            cx.observe(&choice, |_, _, cx| cx.notify()).detach();
            choice
        };
        let universe = choice(universe_names(&show, universe), universe.into());
        let pixel = choice(PIXEL_ORDERS.map(SharedString::from).to_vec(), order_at);
        cx.subscribe_in(&universe, window, |this, _, _: &SelectEvent<Vec<SharedString>>, w, cx| {
            this.take_free_place(w, cx);
        })
        .detach();
        let mut field = |id, label, value, range| {
            let field =
                cx.new(|cx| NumberField::new(id, label, value, range, window, cx).aligned());
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        Self {
            address: field(
                "address",
                tr!("Address"),
                u32::from(address) + 1,
                1..=UNIVERSE_SIZE as u32,
            ),
            columns: field("panel-columns", tr!("Columns"), panel.columns.into(), SIDES),
            rows: field("panel-rows", tr!("Rows"), panel.rows.into(), SIDES),
            width: field("panel-width", tr!("Width"), panel.size_mm.0, 1..=LARGEST_MM),
            height: field("panel-height", tr!("Height"), panel.size_mm.1, 1..=LARGEST_MM),
            opened: session.read(cx).opened,
            session,
            show,
            name: cx.new(|cx| InputState::new(window, cx).default_value(tr!("RGB Panel"))),
            universe,
            pixel,
            fine: panel.pixel.ends_with(FINE),
            first: panel.first,
            snake: panel.snake,
            vertical: panel.vertical,
        }
    }

    fn panel(&self, cx: &App) -> NewPanel {
        let row =
            |field: &Entity<Choice>| field.read(cx).selected_index(cx).map_or(0, |index| index.row);
        let number = |field: &Entity<NumberField>| field.read(cx).value(cx);
        let order = PIXEL_ORDERS[row(&self.pixel)];
        NewPanel {
            name: self.name.read(cx).value().trim().to_owned(),
            universe: row(&self.universe) as u16,
            address: number(&self.address).saturating_sub(1) as u16,
            columns: number(&self.columns) as u16,
            rows: number(&self.rows) as u16,
            pixel: if self.fine { format!("{order}{FINE}") } else { order.to_owned() },
            first: self.first,
            snake: self.snake,
            vertical: self.vertical,
            size_mm: (number(&self.width), number(&self.height)),
        }
    }

    /// In the universe that is chosen, or the next one with room.
    fn take_free_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.panel(cx);
        if let Some((universe, address)) = free_place(&self.show, &panel, panel.universe) {
            let names = universe_names(&self.show, universe);
            let at = Some(IndexPath::default().row(universe.into()));
            self.universe.update(cx, |choice, cx| {
                choice.set_items(names, window, cx);
                choice.set_selected_index(at, window, cx);
            });
            self.address.update(cx, |field, cx| field.set(u32::from(address) + 1, window, cx));
        }
    }

    fn is_ready(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        let panel = self.panel(cx);
        !session.now().live.operating
            && session.opened == self.opened
            && !panel.name.is_empty()
            && panel.fits(&self.show)
    }

    fn radio<T: Copy + PartialEq + 'static>(
        &self,
        label: &'static str,
        value: T,
        field: fn(&mut Self) -> &mut T,
        now: T,
        cx: &mut Context<Self>,
    ) -> Radio {
        Radio::new(label).label(label).checked(now == value).on_click(cx.listener(
            move |this, _, _, cx| {
                *field(this) = value;
                cx.notify();
            },
        ))
    }
}

impl Render for PanelForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(window.rem_size());
        let panel = self.panel(cx);
        let problem = match (panel.line_channels(), panel.fits(&self.show)) {
            (None, _) if self.vertical => Some(tr!("A column has more channels than a universe")),
            (None, _) => Some(tr!("A row has more channels than a universe")),
            (Some(_), false) => Some(tr!("Address already used")),
            (Some(_), true) => None,
        };
        let problem = problem
            .map(|problem| div().id("panel-problem").test_support().child(problem.to_owned()));
        let name = div().id("panel-name").test_support();
        let fine = Checkbox::new("fine").label(tr!("16 bit")).checked(self.fine).on_change(
            cx.listener(|this, &fine: &bool, _, cx| {
                this.fine = fine;
                cx.notify();
            }),
        );
        let properties = v_flex()
            .gap_2()
            .child(form_line(
                tr!("Name"),
                name.child(Input::new(&self.name).aria_label(tr!("Name"))),
                cx,
            ))
            .child(form_line(
                tr!("Universe"),
                Select::new(&self.universe)
                    .id("panel-universe")
                    .accessibility_label(tr!("Universe")),
                cx,
            ))
            .child(
                h_flex().gap_2().child(self.address.clone()).child(
                    Button::new("next-free").label(tr!("Next free")).on_click(
                        cx.listener(|this, _, window, cx| this.take_free_place(window, cx)),
                    ),
                ),
            )
            .child(form_line(
                tr!("Components"),
                Select::new(&self.pixel).id("components").accessibility_label(tr!("Components")),
                cx,
            ))
            .child(form_line("", fine, cx))
            // Always there, so that nothing moves away from the pointer.
            .child(div().h_5().text_sm().text_color(colours(cx).danger_ink).children(problem));
        let pixels = u32::from(panel.columns) * u32::from(panel.rows);
        let size = v_flex()
            .gap_2()
            .child(self.columns.clone())
            .child(self.rows.clone())
            .child(form_line(tr!("Total pixels"), number(pixels.to_string()), cx));
        let millimetres = |field: &Entity<NumberField>| {
            h_flex().gap_2().child(field.clone()).child(div().text_sm().child(tr!("mm")))
        };
        let physical =
            v_flex().gap_2().child(millimetres(&self.width)).child(millimetres(&self.height));
        let first = self.first;
        let corner = |label, corner, cx: &mut Context<Self>| {
            div().w_1_2().child(self.radio(label, corner, |this| &mut this.first, first, cx))
        };
        let corners =
            v_flex()
                .gap_2()
                .child(h_flex().child(corner(tr!("Top-left"), Corner::TopLeft, cx)).child(corner(
                    tr!("Top-right"),
                    Corner::TopRight,
                    cx,
                )))
                .child(
                    h_flex()
                        .child(corner(tr!("Bottom-left"), Corner::BottomLeft, cx))
                        .child(corner(tr!("Bottom-right"), Corner::BottomRight, cx)),
                );
        let (snake, vertical) = (self.snake, self.vertical);
        let displacement = v_flex()
            .gap_2()
            .child(self.radio(tr!("Snake"), true, |this| &mut this.snake, snake, cx))
            .child(self.radio(tr!("Zig zag"), false, |this| &mut this.snake, snake, cx));
        let direction = v_flex()
            .gap_2()
            .child(self.radio(tr!("Horizontal"), false, |this| &mut this.vertical, vertical, cx))
            .child(self.radio(tr!("Vertical"), true, |this| &mut this.vertical, vertical, cx));
        let part = |title: &'static str, content: Div| {
            div().flex_1().min_w_0().child(GroupBox::new().title(title).child(content))
        };
        let pair = |left: Div, right: Div| h_flex().items_start().gap_4().child(left).child(right);
        v_flex()
            .id("panel-form")
            .max_h(room)
            .overflow_y_scroll()
            .gap_4()
            .child(pair(
                part(tr!("Panel properties"), properties),
                part(tr!("Orientation"), corners),
            ))
            .child(pair(part(tr!("Size"), size), part(tr!("Physical"), physical)))
            .child(pair(part(tr!("Displacement"), displacement), part(tr!("Direction"), direction)))
    }
}

/// Starts with the kind of the `last` one. `then` gets the new panel and its group.
pub fn ask_for_panel(
    session: Entity<Session>,
    last: Option<NewPanel>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(GroupId, NewPanel, &mut App) + 'static,
) {
    let form = cx.new(|cx| PanelForm::new(session, last, window, cx));
    let (asked, filled) = (form.clone(), form.clone());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    ask_when(
        tr!("Add RGB panel"),
        form.clone(),
        (tr!("OK"), ready),
        width,
        window,
        cx,
        move |_, cx| {
            let form = asked.read(cx);
            if !form.is_ready(cx) {
                return false;
            }
            let panel = form.panel(cx);
            let Some((group, commands)) = panel.commands(&form.show) else { return false };
            let label = tr!("Add {name}", name = panel.name);
            form.session.clone().update(cx, |session, cx| session.edit(label, commands, cx));
            then(group, panel, cx);
            true
        },
    );
    form.read(cx).name.clone().update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}
