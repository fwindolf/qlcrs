//! The console in the modern look: what the selected widgets are beside it, and what can be added below it.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{self as core, ButtonAction, FunctionId, Widget, WidgetId, WidgetKind};
use qlcrs_language::{count, tr, translate};

use super::Console;
use super::button::OnPress;
use super::tools::{ADD_TOOLS, CLIPBOARD, DELETE, Do, LOOKS, OTHERS, STACKING};
use super::widgets::is_page;
use crate::functions::form::label;
use crate::functions::inspector::{has_inspector, inspector, segments};
use crate::settings::settings;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::{kind_of, name_of};
use crate::shared::parts::menu_row;
use crate::shared::spot::{Spot, Spotted as _};
use crate::shared::swatches::swatches;
use crate::theme::{colours, sizes};

fn title_of(kind: &WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Frame(frame) if frame.solo.is_some() => tr!("Solo frame"),
        WidgetKind::Frame(_) => tr!("Frame"),
        WidgetKind::Button(_) => tr!("Button"),
        WidgetKind::Slider(slider) if slider.knob => tr!("Knob"),
        WidgetKind::Slider(_) => tr!("Slider"),
        WidgetKind::SpeedDial(_) => tr!("Speed dial"),
        WidgetKind::CueList(_) => tr!("Cue list"),
        WidgetKind::XyPad(_) => tr!("XY pad"),
        WidgetKind::Label => tr!("Label"),
        WidgetKind::Clock(_) => tr!("Clock"),
        WidgetKind::AudioTriggers(_) => tr!("Audio triggers"),
        WidgetKind::Matrix(_) => tr!("Animation"),
    }
}

/// What all of them have, if it is the same.
fn common<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let first = all.next()?;
    all.all(|other| other == first).then_some(first)
}

impl Console {
    pub(super) fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_inspector = has_inspector(window, cx);
        cx.notify();
    }

    /// Called whenever something changed, because widgets are selected in many ways.
    pub(super) fn show_caption(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.selected != self.captioned {
            // It was typed for those that were selected before.
            self.keep_typed(cx);
            self.captioned.clone_from(&self.editing.selected);
        }
        let console = &self.session.read(cx).ahead().console;
        let captions = self.captioned.iter().filter_map(|id| console.get(id));
        let caption = common(captions.map(|widget| &widget.caption)).cloned();
        self.caption.show(caption.unwrap_or_default(), window, cx);
    }

    pub(super) fn keep_typed(&mut self, cx: &mut Context<Self>) {
        let ids = self.captioned.clone();
        self.take_fades(&ids, cx);
        let Some(typed) = self.caption.take(cx) else { return };
        if self.is_designing() && !ids.is_empty() {
            let set = |widget: &mut Widget| widget.caption.clone_from(&typed);
            self.change_all(tr!("Rename"), &ids, set, cx);
        }
    }

    /// Below the console, where nothing covers a widget.
    pub(super) fn foot(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (radius, back) = (sizes(cx).radius_page, colours(cx).surface);
        let height = sizes(cx).control_lg;
        let chip = || h_flex().flex_shrink_0().h(height).p_1().gap_1().rounded(radius).bg(back);
        h_flex()
            .flex_shrink_0()
            .children(self.is_designing().then(|| {
                chip()
                    .child(div().child(self.add_menu(cx)).spot(Spot::NewWidget))
                    .children(self.add_button(cx))
            }))
            .child(div().flex_1())
            .child(
                chip()
                    .children(Self::zoom_parts(cx).map(|part| part.w(rems(2.5))))
                    .spot(Spot::Zoom),
            )
    }

    fn add_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (console, set) = (cx.entity(), cx.weak_entity());
        let button = Button::new("add-widget").icon(IconName::Plus).label(tr!("Widget"));
        Popover::new("widget-menu")
            .anchor(Anchor::BottomLeft)
            .p_2()
            .trigger(button)
            .open(self.is_menu_open)
            .on_open_change(move |&open, _, cx| {
                _ = set.update(cx, |this, cx| {
                    this.is_menu_open = open;
                    cx.notify();
                });
            })
            .content(move |_, _, cx| console.update(cx, |this, cx| this.widget_menu(cx)))
    }

    fn widget_menu(&self, cx: &mut Context<Self>) -> Div {
        let mut row = |(id, icon, name, short, what): (_, _, _, &'static str, Do)| {
            let tool = self.edit_tool(id, icon, name, what, cx);
            menu_row(tool, translate(short)).on_click(cx.listener(move |this, _, window, cx| {
                this.is_menu_open = false;
                this.act(what, window, cx);
            }))
        };
        let (left, right): (Vec<_>, Vec<_>) =
            ADD_TOOLS.into_iter().enumerate().partition(|(index, _)| index % 2 == 0);
        let columns = [left, right].map(|tools| {
            v_flex().w(rems(12.0)).children(tools.into_iter().map(|(_, tool)| row(tool)))
        });
        h_flex().items_start().gap_1().children(columns)
    }

    /// What the selected widgets are, or what the console is if none is selected.
    pub(super) fn beside(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show = self.session.read(cx).ahead();
        let ids = self.editing.selected.clone();
        let widgets: Vec<_> = ids.iter().filter_map(|id| show.console.get(id)).collect();
        let heading = |title: SharedString| div().font_semibold().child(title);
        let tools = |tools: &[_], cx: &mut Context<Self>| {
            h_flex().gap_1().children(self.edit_tools(tools, cx))
        };
        let title = match &widgets[..] {
            [] => tr!("Virtual Console").into(),
            [widget] if is_page(widget) => tr!("Virtual Console").into(),
            [widget] => title_of(&widget.kind).into(),
            _ => count!(widgets.len(), "{count} widget", "{count} widgets").into(),
        };
        if widgets.is_empty() {
            let looks =
                v_flex().gap_2().child(label(tr!("Background"), cx)).child(tools(&LOOKS, cx));
            let parts = [
                heading(title).into_any_element(),
                looks.into_any_element(),
                tools(&[CLIPBOARD[2], OTHERS[0], OTHERS[1]], cx).into_any_element(),
            ];
            return inspector(parts, cx);
        }
        let is_same = common(widgets.iter().map(|widget| &widget.caption)).is_some();
        let hint = (!is_same).then(|| label(tr!("Mixed"), cx));
        let caption = Input::new(&self.caption.input).aria_label(tr!("Caption"));
        let caption = v_flex()
            .gap_2()
            .child(heading(title))
            .child(
                h_flex()
                    .gap_2()
                    .child(label(tr!("Caption"), cx))
                    .child(div().flex_1())
                    .children(hint),
            )
            .child(div().id("caption").test_support().child(caption));
        let buttons: Option<Vec<_>> = (widgets.iter())
            .map(|widget| match &widget.kind {
                WidgetKind::Button(button) => Some(button),
                _ => None,
            })
            .collect();
        let mut parts = vec![caption.into_any_element()];
        if let Some(buttons) = buttons {
            parts.extend(self.about_buttons(&buttons, &ids, cx));
        }
        let background = common(widgets.iter().map(|widget| widget.style.background));
        let mixed = background.is_none().then(|| label(tr!("Mixed"), cx));
        let colour = v_flex()
            .gap_2()
            .child(h_flex().justify_between().child(label(tr!("Color"), cx)).children(mixed))
            .child(swatches(background, true, cx, |this, colour, _, cx| {
                let set = |widget: &mut Widget| {
                    widget.style.background = colour;
                    // It would cover the colour.
                    widget.style.picture = None;
                };
                let ids = this.editing.selected.clone();
                this.change_all(tr!("Background color"), &ids, set, cx);
            }))
            .child(tools(&LOOKS, cx));
        parts.push(colour.into_any_element());
        parts.extend(self.light_rows(cx).map(IntoElement::into_any_element));
        let [cut, copy, paste] = CLIPBOARD;
        let [front, back] = STACKING;
        parts.push(tools(&[cut, copy, paste, front, back, DELETE], cx).into_any_element());
        // At the end, because it is not the same for all widgets, and the rest would move.
        parts.extend(self.alike_row(cx).map(IntoElement::into_any_element));
        parts.extend(self.swap_row(cx).map(IntoElement::into_any_element));
        let more = Button::new("properties")
            .outline()
            .label(tr!("All properties…"))
            .disabled(!self.can(Do::Properties, cx))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Do::Properties, window, cx);
            }));
        if ids.len() == 1 {
            parts.push(more.into_any_element());
        }
        inspector(parts, cx)
    }

    fn about_buttons(
        &self,
        buttons: &[&core::Button],
        ids: &[WidgetId],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let press = common(buttons.iter().map(|button| OnPress::of(&button.action)));
        if let ([button], [id]) = (buttons, ids)
            && let ButtonAction::Toggle { function, .. } | ButtonAction::Flash { function, .. } =
                button.action
        {
            let function = self.function_of(*id, function, cx).children(self.fade_rows(cx));
            parts.push(function.into_any_element());
        } else if let Some(fades) = self.fade_rows(cx) {
            let all = v_flex().gap_2().child(label(tr!("Functions"), cx)).child(fades);
            parts.push(all.into_any_element());
        }
        let options = OnPress::ALL.map(|(_, id, name)| (SharedString::from(id), name));
        let chosen = press.and_then(|press| OnPress::ALL.iter().position(|it| it.0 == press));
        let ids = ids.to_vec();
        let choose = move |this: &mut Self, index: usize, cx: &mut Context<Self>| {
            let (press, ..) = OnPress::ALL[index];
            let set = |widget: &mut Widget| {
                if let WidgetKind::Button(button) = &mut widget.kind {
                    button.action = press.instead_of(&button.action);
                }
            };
            this.change_all(tr!("On button press"), &ids, set, cx);
        };
        let title = tr!("On button press");
        parts.push(segments("on-press", title, options, chosen, cx, choose).into_any_element());
        parts
    }

    fn function_of(
        &self,
        id: WidgetId,
        function: Option<FunctionId>,
        cx: &mut Context<Self>,
    ) -> Div {
        let show = &self.session.read(cx).now().show;
        let known = function.and_then(|id| Some((id, show.functions.get(&id)?)));
        let icon = known.map(|(_, function)| kind_of(&function.kind).icon.image());
        let name = known.map_or(tr!("No function").into(), |(id, function)| {
            SharedString::from(name_of(id, function))
        });
        let whole = name.clone();
        let name = div()
            .id("function")
            .test_support()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(name)
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let attach = Button::new("attach")
            .outline()
            .label(tr!("Attach…"))
            .on_click(cx.listener(move |this, _, window, cx| this.attach(id, window, cx)));
        let detach = Button::new("detach")
            .outline()
            .label(tr!("Detach"))
            .disabled(function.is_none())
            .on_click(cx.listener(move |this, _, _, cx| this.set_function(id, None, None, cx)));
        v_flex()
            .gap_2()
            .child(label(tr!("Function"), cx))
            .child(h_flex().gap_2().text_sm().children(icon).child(name))
            .child(h_flex().gap_1().child(attach).child(detach))
    }

    fn attach(&mut self, id: WidgetId, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: tr!("Select function").into(),
            several: false,
            fits: |_| true,
            without: Default::default(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, _, cx| {
            let Some(&function) = chosen.first() else { return };
            // The console may be closed by now.
            _ = this.update(cx, |this, cx| {
                let show = this.session.read(cx).ahead();
                let caption = show.console.get(&id).map(|widget| &widget.caption);
                // As in QLC+, the first label has the number of the widget in it.
                let is_first = caption.is_some_and(|caption| caption.contains(&id.0.to_string()));
                let takes = settings(cx).takes_function_name.unwrap_or(is_first);
                let name = show.functions.get(&function).map(|function| function.name.clone());
                this.set_function(id, Some(function), name.filter(|_| takes), cx);
            });
        });
    }

    fn set_function(
        &mut self,
        id: WidgetId,
        new: Option<FunctionId>,
        caption: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let set = |widget: &mut Widget| {
            if let Some(caption) = &caption {
                widget.caption.clone_from(caption);
            }
            if let WidgetKind::Button(button) = &mut widget.kind
                && let ButtonAction::Toggle { function, .. } | ButtonAction::Flash { function, .. } =
                    &mut button.action
            {
                *function = new;
            }
        };
        self.change_all(tr!("Function"), &[id], set, cx);
    }
}
