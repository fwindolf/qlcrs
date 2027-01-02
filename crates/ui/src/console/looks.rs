//! The windows that ask how widgets look and what they are called.

use std::collections::BTreeMap;
use std::path::Path;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;
use qlcrs_core::{Widget, WidgetId, WidgetKind};
use qlcrs_language::tr;

use super::editing::names;
use super::widgets::Around;
use super::{Console, edits};
use crate::shared::colour_dialog::pick_colour;
use crate::shared::file::{for_project, pick_file};
use crate::shared::font::QtFont;
use crate::shared::font_dialog::pick_font;
use crate::shared::form::Form;
use crate::shared::sent_dialog::{Question, Taken, ask_and_send};
use crate::theme::colours;
use crate::theme::readable_on;

/// The width of these windows.
const WIDTH: Pixels = px(420.0);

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
        let asked = self.ask_about_these(ids, tr!("Rename widget"), cx);
        let Some((ids, last, title)) = asked else { return };
        let console = &self.session.read(cx).now().show.console;
        let name = console.get(&last).map_or(String::new(), |widget| widget.caption.clone());
        let is_same = |id| console.get(id).is_none_or(|widget| widget.caption == name);
        let (name, hint) =
            if ids.iter().all(is_same) { (name, "") } else { ("".into(), tr!("Mixed")) };
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(name.clone()));
        let shown = input.clone();
        let form = cx.new(|_| {
            Form::new(move |_, _| {
                let input = Input::new(&shown).aria_label(tr!("Caption"));
                let line = h_flex().gap_2().child(tr!("Caption"));
                line.child(div().id("caption").test_support().flex_1().child(input))
                    .into_any_element()
            })
        });
        let (this, session) = (cx.weak_entity(), self.session.clone());
        let typed = input.clone();
        let take = move |_, cx: &mut App| {
            let new = typed.read(cx).value().to_string();
            if new == name {
                return Taken::Nothing;
            }
            let set = |widget: &mut Widget| widget.caption.clone_from(&new);
            let taken = this.update(cx, |this, cx| {
                this.if_designing(this.change_of_all(tr!("Rename"), &ids, set, cx))
            });
            // The console may be closed by now.
            taken.unwrap_or(Taken::Nothing)
        };
        let question = Question {
            title: title.into(),
            form: form.into(),
            action: tr!("OK").into(),
            width: WIDTH,
            since: None,
        };
        let steps = (|_: &App| true, |_: &mut App| {});
        ask_and_send(question, session, window, cx, steps, take, |_, _| {});
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    pub(super) fn choose_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about(tr!("Background colour"), cx) else { return };
        let now = code(self.seen_look(last, cx).background);
        let this = cx.weak_entity();
        pick_colour(title, now, window, cx, move |colour, cx| {
            let set = |widget: &mut Widget| {
                widget.style.background = Some(colour);
                // It would cover the colour.
                widget.style.picture = None;
            };
            // The console may be closed by now.
            _ = this
                .update(cx, |this, cx| this.change_all(tr!("Background colour"), &ids, set, cx));
        });
    }

    pub(super) fn choose_text_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about(tr!("Font colour"), cx) else { return };
        let widget = self.session.read(cx).now().show.console.get(&last);
        let own = widget.and_then(|widget| widget.style.foreground);
        let now = own.unwrap_or_else(|| code(readable_on(self.seen_look(last, cx).background)));
        let this = cx.weak_entity();
        pick_colour(title, now, window, cx, move |colour, cx| {
            let set = |widget: &mut Widget| widget.style.foreground = Some(colour);
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.change_all(tr!("Font colour"), &ids, set, cx));
        });
    }

    pub(super) fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.looked_at();
        let opened = self.opened;
        pick_file(tr!("Select background image"), window, cx, move |this, path, _, cx| {
            if this.opened == opened && this.is_designing() {
                this.set_picture(&ids, &path, cx);
            }
        });
    }

    fn set_picture(&mut self, ids: &[WidgetId], path: &Path, cx: &mut Context<Self>) {
        let picture = for_project(path, self.session.read(cx).now().folder.as_deref());
        let set = |widget: &mut Widget| {
            widget.style.picture = Some(picture.clone());
            // As in QLC+, only one of them is set.
            widget.style.background = None;
        };
        self.change_all(tr!("Background image"), ids, set, cx);
    }

    pub(super) fn choose_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.editing.selected.clone();
        let opened = self.opened;
        pick_file(tr!("Select button icon"), window, cx, move |this, path, _, cx| {
            if this.opened == opened && this.is_designing() {
                this.set_icon(&ids, Some(&path), cx);
            }
        });
    }

    pub(super) fn set_icon(
        &mut self,
        ids: &[WidgetId],
        path: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        let folder = self.session.read(cx).now().folder.clone();
        let icon = path.map(|path| for_project(path, folder.as_deref()));
        let set = |widget: &mut Widget| {
            if let WidgetKind::Button(button) = &mut widget.kind {
                button.icon.clone_from(&icon);
            }
        };
        self.change_all(tr!("Icon"), ids, set, cx);
    }

    fn font_of(&self, id: WidgetId, cx: &App) -> QtFont {
        let font = self.seen_look(id, cx).font;
        font.and_then(|font| QtFont::read(&font)).unwrap_or_default()
    }

    pub(super) fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ids, last, title)) = self.ask_about(tr!("Font"), cx) else { return };
        let before = self.font_of(last, cx);
        let this = cx.weak_entity();
        pick_font(title, before.clone(), window, cx, move |chosen, cx| {
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| this.set_font(&ids, &before, &chosen, cx));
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
        let label = tr!("Font: {names}", names = names(show, ids));
        self.edit(label, commands, cx);
    }
}

/// Red, green and blue in one number.
fn code(colour: Rgba) -> u32 {
    u32::from(colour) >> 8
}
