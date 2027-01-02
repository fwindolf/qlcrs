//! The list of the heads that an effect moves, with the settings of each.

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{InputState, NumberInput};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Drives, EfxFixture, FixtureId, Show};
use qlcrs_language::{text, tr, translate};

use super::EfxEditor;
use crate::shared::panel::{has_panels, table_row};
use crate::shared::parts::{focus_ring, number};
use crate::theme::{colours, sizes};

const MODES: [(Drives, &str); 3] = [
    (Drives::Position, text!("Position")),
    (Drives::Dimmer, text!("Dimmer")),
    (Drives::Colour, text!("RGB")),
];

/// The columns with the names of QLC+. Widths are in parts of the text size.
const COLUMNS: [(&str, f32); 5] = [
    (text!("Step"), 3.5),
    (text!("Fixture"), 14.0),
    (text!("Mode"), 7.5),
    (text!("Reverse"), 5.5),
    (text!("Start Offset"), 9.5),
];
const FIXTURE: usize = 1;

/// What an effect can do with a head, in the order of QLC+.
pub fn modes_of(show: &Show, fixture: FixtureId, head: u16) -> Vec<Drives> {
    let head = show
        .fixtures
        .get(&fixture)
        .and_then(|fixture| show.definitions.get(&fixture.def)?.head(&fixture.mode, head));
    let Some(head) = head else { return Vec::new() };
    MODES.iter().map(|(mode, _)| *mode).filter(|mode| head.can(*mode)).collect()
}

struct Row {
    entry: EfxFixture,
    name: SharedString,
    modes: Vec<Drives>,
}

pub struct Rows {
    editor: WeakEntity<EfxEditor>,
    offset: Entity<InputState>,
    rows: Vec<Row>,
    /// The row where the offset is being typed.
    pub typing: Option<usize>,
    rem: Pixels,
}

impl Rows {
    pub fn new(editor: WeakEntity<EfxEditor>, offset: Entity<InputState>, rem: Pixels) -> Self {
        Self { editor, offset, rows: Vec::new(), typing: None, rem }
    }

    pub fn show(&mut self, show: &Show, entries: &[EfxFixture]) {
        let row = |entry: &EfxFixture| {
            let name = show.head_name(entry.fixture, entry.head);
            let name = name.unwrap_or_else(|| tr!("Missing").into()).into();
            let modes = modes_of(show, entry.fixture, entry.head);
            Row { entry: entry.clone(), name, modes }
        };
        self.rows = entries.iter().map(row).collect();
    }

    fn mode(&self, row: usize) -> Option<impl IntoElement + use<>> {
        let Row { entry, modes, name } = self.rows.get(row)?;
        let (now, modes, editor) = (entry.drives, modes.clone(), self.editor.clone());
        let title = translate(MODES.iter().find(|(mode, _)| *mode == now)?.1);
        Some(
            Button::new(("mode", row))
                .outline()
                .small()
                .w_full()
                .label(title)
                .accessibility_label(tr!("Mode of {name}: {title}", name, title))
                .dropdown_caret(true)
                .disabled(modes.is_empty())
                .dropdown_menu(move |menu, _, _| {
                    let offered = MODES.iter().filter(|(mode, _)| modes.contains(mode));
                    offered.fold(menu, |menu, &(mode, title)| {
                        let editor = editor.clone();
                        let item = PopupMenuItem::new(translate(title)).checked(mode == now);
                        menu.item(item.on_click(move |_, _, cx| {
                            // The editor may be closed by now.
                            _ = editor.update(cx, |editor, cx| {
                                editor.change_mode(row, mode, cx);
                            });
                        }))
                    })
                }),
        )
    }
}

impl TableDelegate for Rows {
    fn columns_count(&self, _: &App) -> usize {
        COLUMNS.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn render_tr(
        &mut self,
        row: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        table_row(row, cx)
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (name, width) = COLUMNS[index];
        // The bar for scrolling lies on the last column.
        let right = if index == COLUMNS.len() - 1 { 16.0 } else { 8.0 };
        let paddings = Edges { left: px(8.0), right: px(right), ..Edges::default() };
        let least = if index == FIXTURE { 7.0 } else { width };
        Column::new(name, translate(name))
            .width(rems(width).to_pixels(self.rem))
            .min_width(rems(least).to_pixels(self.rem))
            .paddings(paddings)
    }

    fn fill_column(&self, index: usize, _: &App) -> bool {
        index == FIXTURE
    }

    fn cell_label(&self, row: usize, index: usize, _: &App) -> Option<SharedString> {
        let Row { entry, name, .. } = self.rows.get(row)?;
        Some(match index {
            0 => (row + 1).to_string().into(),
            FIXTURE => name.clone(),
            2 => translate(MODES.iter().find(|(mode, _)| *mode == entry.drives)?.1).into(),
            3 => if entry.backward { tr!("Reverse") } else { "" }.into(),
            _ => format!("{}°", entry.start_offset).into(),
        })
    }

    fn render_td(
        &mut self,
        row: usize,
        index: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(Row { entry, name, .. }) = self.rows.get(row) else {
            return Empty.into_any_element();
        };
        let (name, editor) = (name.clone(), self.editor.clone());
        let cell = match index {
            0 => div()
                .id(("head", row))
                .test_support()
                .w_full()
                .child(number((row + 1).to_string()))
                .into_any_element(),
            FIXTURE => div()
                .id(("fixture", row))
                .min_w_0()
                .truncate()
                .child(name.clone())
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .into_any_element(),
            2 => div().w_full().children(self.mode(row)).into_any_element(),
            3 => Checkbox::new(("reverse", row))
                .checked(entry.backward)
                .accessibility_label(tr!("Reverse {name}", name))
                .on_click(move |backward, _, cx| {
                    let backward = *backward;
                    _ = editor.update(cx, |editor, cx| {
                        editor.change_head(row, tr!("Reverse a head"), cx, |entry| {
                            entry.backward = backward;
                        });
                    });
                })
                .into_any_element(),
            _ if self.typing == Some(row) => NumberInput::new(&self.offset)
                .small()
                .suffix("°")
                .accessibility_label(tr!("Start offset of {name}", name))
                .into_any_element(),
            // Looks like the field that it becomes.
            _ => h_flex()
                .id(("offset", row))
                .test_support()
                .role(Role::Button)
                .aria_label(tr!(
                    "Start offset of {name}: {degrees}°",
                    name,
                    degrees = entry.start_offset
                ))
                .tab_index(0)
                .focus_visible(|cell| cell.shadow(focus_ring(cx)))
                .w_full()
                .h(sizes(cx).control)
                .px_2()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(colours(cx).edge)
                .when(has_panels(cx), |cell| {
                    cell.bg(colours(cx).control).border_color(colours(cx).control_line)
                })
                .cursor_text()
                .child(number(format!("{}°", entry.start_offset)))
                .on_click(move |_, window, cx| {
                    _ = editor.update(cx, |editor, cx| editor.type_offset(row, window, cx));
                })
                .into_any_element(),
        };
        let editor = self.editor.clone();
        h_flex()
            .id(("cell", row * COLUMNS.len() + index))
            .size_full()
            .child(cell)
            .when(index > FIXTURE, |cell| {
                // The mode and the direction are for all that are selected, so they stay selected.
                cell.on_click(move |_, _, cx| {
                    let is_selected =
                        |editor: &EfxEditor, cx: &App| editor.selected(cx).contains(&row);
                    if editor.read_with(cx, is_selected).unwrap_or(false) {
                        cx.stop_propagation();
                    }
                })
            })
            .into_any_element()
    }

    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        Empty
    }
}
