//! The windows that ask how widgets look and what they are called.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{IndexPath, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Widget, WidgetId, WidgetKind};

use super::editing::names;
use super::font::QtFont;
use super::widgets::{Around, readable_on};
use super::{Console, edits};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::dialog::ask;
use crate::shared::number_field::NumberField;
use crate::theme::colours;

/// The width of these windows.
const WIDTH: Pixels = px(420.0);
/// How wide the labels are.
pub const LABEL: Rems = rems(10.0);

/// The font where nobody chose one.
fn default_font() -> QtFont {
    QtFont::new("Arial", 9)
}

impl Console {
    /// What the user sees of a widget: its background and its font.
    fn seen_look(&self, id: WidgetId, cx: &App) -> Around {
        let console = &self.session.read(cx).now().show.console;
        let above = std::iter::successors(console.get(&id), |it| console.get(&it.parent?));
        let mut above: Vec<_> = above.collect();
        above.reverse();
        above.into_iter().fold(Around::nothing(cx), |around, widget| {
            let background = match widget.kind {
                // A button does not take over the colour of its frame.
                WidgetKind::Button(_) => colours(cx).raised,
                _ => around.background,
            };
            Around { background, ..around }.inside(&widget.style, true)
        })
    }

    /// Whose looks a window is about, and its title. The last one is what the window starts with.
    fn ask_about(&mut self, what: &str, cx: &App) -> Option<(Vec<WidgetId>, WidgetId, String)> {
        self.ask_about_these(self.looked_at(), what, cx)
    }

    fn ask_about_these(
        &mut self,
        ids: Vec<WidgetId>,
        what: &str,
        cx: &App,
    ) -> Option<(Vec<WidgetId>, WidgetId, String)> {
        let last = *ids.last()?;
        self.has_asked = true;
        let title = match ids.len() {
            1 => what.to_owned(),
            _ => format!("{what}: {}", names(&self.session.read(cx).now().show, &ids)),
        };
        Some((ids, last, title))
    }

    pub(super) fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rename_these(self.looked_at(), window, cx);
    }

    pub(super) fn rename_these(
        &mut self,
        ids: Vec<WidgetId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self.ask_about_these(ids, "Rename widget", cx);
        let Some((ids, last, title)) = asked else { return };
        let console = &self.session.read(cx).now().show.console;
        let name = console.get(&last).map_or(String::new(), |widget| widget.caption.clone());
        let is_same = |id| console.get(id).is_none_or(|widget| widget.caption == name);
        let (name, hint) = if ids.iter().all(is_same) { (name, "") } else { ("".into(), "Mixed") };
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(name.clone()));
        let shown = input.clone();
        let form = cx.new(|_| {
            Form::new(move |_, _| {
                let input = Input::new(&shown).aria_label("Caption");
                let line = h_flex().gap_2().child("Caption");
                line.child(div().id("caption").test_support().flex_1().child(input))
                    .into_any_element()
            })
        });
        let this = cx.weak_entity();
        let typed = input.clone();
        ask(title, form, "OK", WIDTH, window, cx, move |_, cx| {
            let new = typed.read(cx).value().to_string();
            if new == name {
                return true;
            }
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.change_all("Rename", &ids, |widget| widget.caption.clone_from(&new), cx);
            });
            true
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub(super) fn choose_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about("Background colour", cx) else { return };
        let now = code(self.seen_look(last, cx).background);
        let this = cx.weak_entity();
        pick_colour(title, now, window, cx, move |colour, cx| {
            let set = |widget: &mut Widget| {
                widget.style.background = Some(colour);
                // It would cover the colour.
                widget.style.picture = None;
            };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all("Background colour", &ids, set, cx));
        });
    }

    pub(super) fn choose_text_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about("Font colour", cx) else { return };
        let widget = self.session.read(cx).now().show.console.get(&last);
        let own = widget.and_then(|widget| widget.style.foreground);
        let now = own.unwrap_or_else(|| code(readable_on(self.seen_look(last, cx).background)));
        let this = cx.weak_entity();
        pick_colour(title, now, window, cx, move |colour, cx| {
            let set = |widget: &mut Widget| widget.style.foreground = Some(colour);
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all("Font colour", &ids, set, cx));
        });
    }

    pub(super) fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select background image".into()),
        };
        let chosen = cx.prompt_for_paths(options);
        // The rest of the window goes on working meanwhile.
        let ids = self.looked_at();
        let opened = self.opened;
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(path) = paths.first()
            {
                // The console may be closed by now.
                _ = this.update(cx, |this, cx| {
                    if this.opened == opened && this.is_designing() {
                        this.set_picture(&ids, path, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn set_picture(&mut self, ids: &[WidgetId], path: &Path, cx: &mut Context<Self>) {
        let project = self.session.read(cx).now().project.clone();
        let picture = for_project(path, project.as_deref());
        let set = |widget: &mut Widget| {
            widget.style.picture = Some(picture.clone());
            // As in QLC+, only one of them is set.
            widget.style.background = None;
        };
        self.change_all("Background image", ids, set, cx);
    }

    fn font_of(&self, id: WidgetId, cx: &App) -> QtFont {
        let font = self.seen_look(id, cx).font;
        font.and_then(|font| QtFont::read(&font)).unwrap_or_else(default_font)
    }

    pub(super) fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about("Font", cx) else { return };
        let before = self.font_of(last, cx);
        let mut families = cx.text_system().all_font_names();
        // This computer may not have it, but another one may.
        families.push(before.family.clone());
        families.retain(|family| !family.starts_with('.'));
        families.sort_unstable();
        families.dedup();
        let row = families.iter().position(|family| *family == before.family);
        let families: Vec<_> = families.into_iter().map(SharedString::from).collect();
        let family = cx.new(|cx| {
            let row = row.map(|row| IndexPath::default().row(row));
            SelectState::new(SearchableVec::new(families), row, window, cx).searchable(true)
        });
        let size = number("Size", before.points(), 1..=200, window, cx);
        let font = Rc::new(RefCell::new(before.clone()));
        let (shown, field, state) = (font.clone(), size.clone(), family.clone());
        let form = cx.new(|_| {
            Form::new(move |_, _| {
                let tick = |name: &'static str, on: bool, set: fn(&mut QtFont, bool)| {
                    let font = shown.clone();
                    Checkbox::new(name).label(name).checked(on).on_change(move |on, window, _| {
                        set(&mut font.borrow_mut(), *on);
                        window.refresh();
                    })
                };
                let font = shown.borrow().clone();
                let select = Select::new(&state).accessibility_label("Font");
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().w_40().text_sm().child("Font"))
                            .child(div().id("family").test_support().flex_1().child(select)),
                    )
                    .child(field.clone())
                    .child(
                        h_flex()
                            .gap_4()
                            .child(tick("Bold", font.is_bold(), QtFont::set_bold))
                            .child(tick("Italic", font.italic, |font, on| font.italic = on))
                            .child(tick("Underline", font.underline, |font, on| {
                                font.underline = on
                            })),
                    )
                    .into_any_element()
            })
        });
        let this = cx.weak_entity();
        ask(title, form, "OK", WIDTH, window, cx, move |_, cx| {
            let points = size.read(cx).value(cx);
            let mut chosen = font.borrow().clone();
            if let Some(family) = family.read(cx).selected_value() {
                chosen.family = family.to_string();
            }
            chosen.set_points(points);
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.set_font(&ids, &before, &chosen, cx));
            true
        });
    }

    /// Several widgets keep the parts of their fonts that were not changed.
    fn set_font(
        &mut self,
        ids: &[WidgetId],
        before: &QtFont,
        chosen: &QtFont,
        cx: &mut Context<Self>,
    ) {
        if before == chosen {
            return;
        }
        let new = |id: WidgetId| {
            let mut font = self.font_of(id, cx);
            font.take_changes(before, chosen);
            Some(font.write())
        };
        let fonts: BTreeMap<_, _> = ids.iter().map(|id| (*id, new(*id))).collect();
        let show = &self.session.read(cx).ahead();
        let commands = edits::change(show, ids.iter().copied(), |id, widget| {
            widget.style.font.clone_from(&fonts[&id]);
        });
        let label = format!("Font: {}", names(show, ids));
        self.edit(label, commands, cx);
    }
}

/// A line of a window of the console.
pub fn number(
    label: &'static str,
    value: u32,
    range: RangeInclusive<u32>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<NumberField> {
    cx.new(|cx| NumberField::new(label, label, value, range, window, cx).aligned_to(LABEL))
}

/// Red, green and blue in one number.
fn code(colour: Rgba) -> u32 {
    u32::from(colour) >> 8
}

/// The path that finds the picture again after the project has moved together with it.
fn for_project(path: &Path, project: Option<&Path>) -> String {
    let folder = project.and_then(Path::parent);
    match folder.and_then(|folder| path.strip_prefix(folder).ok()) {
        // Windows reads both, and the others only this.
        Some(inside) => inside.to_string_lossy().replace('\\', "/"),
        None => path.to_string_lossy().into_owned(),
    }
}

type Draw = dyn Fn(&mut Window, &mut App) -> AnyElement;

/// The content of a window that is drawn from what the caller keeps.
pub struct Form {
    draw: Box<Draw>,
}

impl Form {
    pub fn new(draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self { draw: Box::new(draw) }
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.draw)(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::for_project;

    #[test]
    fn a_picture_beside_the_project_moves_with_it() {
        let project = Some(Path::new("/shows/a.qxw"));
        assert_eq!(for_project(Path::new("/shows/pictures/b.png"), project), "pictures/b.png");
        assert_eq!(for_project(Path::new("/other/b.png"), project), "/other/b.png");
        assert_eq!(for_project(Path::new("/other/b.png"), None), "/other/b.png");
    }
}
