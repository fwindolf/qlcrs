//! What the windows with the properties of a widget share.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FunctionId, Show, Widget, WidgetId, WidgetKind};
use qlcrs_language::{tr, translate};

use super::editing::names;
use super::{Console, edits};
use crate::shared::dialog::ask_when;
use crate::shared::form::LABEL;
use crate::shared::function_tree::name_of;
use crate::theme::colours;

const WIDTH: Pixels = px(880.0);

impl Console {
    /// Opens the window with the focus in the field for the caption. `take` is what "OK" does, and
    /// gives whether the window closes. It gets the number of the show that the window was filled from, and has
    /// to hand it on with its edit: the form would take back what others changed since then.
    pub(super) fn open_properties<Form: Render>(
        &mut self,
        title: String,
        form: Entity<Form>,
        caption: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, &Entity<Form>, u64, &mut Context<Self>) -> bool + 'static,
    ) {
        self.open_properties_when(title, (form, |_, _| true), caption, window, cx, take);
    }

    /// The same, with an "OK" that waits until the form is `ready`.
    pub(super) fn open_properties_when<Form: Render>(
        &mut self,
        title: String,
        (form, ready): (Entity<Form>, impl Fn(&Form, &App) -> bool + 'static),
        caption: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, &Entity<Form>, u64, &mut Context<Self>) -> bool + 'static,
    ) {
        self.has_asked = true;
        let since = self.session.read(cx).now().number;
        let this = cx.weak_entity();
        let (shown, filled) = (form.clone(), form.clone());
        let ready = move |cx: &App| ready(filled.read(cx), cx);
        ask_when(title, form, (tr!("OK"), ready), WIDTH, window, cx, move |_, cx| {
            // Without a console, there is nothing left to change.
            this.update(cx, |this, cx| take(this, &shown, since, cx)).unwrap_or(true)
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }

    /// Takes over what the window says about a widget.
    pub(super) fn take_properties(
        &mut self,
        id: WidgetId,
        caption: &Entity<InputState>,
        kind: WidgetKind,
        since: u64,
        cx: &mut Context<Self>,
    ) {
        let caption = caption.read(cx).value().to_string();
        let set = |widget: &mut Widget| {
            widget.kind = kind.clone();
            widget.caption.clone_from(&caption);
        };
        self.change_properties(id, set, since, cx);
    }

    pub(super) fn change_properties(
        &mut self,
        id: WidgetId,
        set: impl Fn(&mut Widget),
        since: u64,
        cx: &mut Context<Self>,
    ) {
        let show = &self.session.read(cx).ahead();
        let commands = edits::change(show, [id], |_, widget| set(widget));
        self.edit_since(
            since,
            tr!("Properties: {names}", names = names(show, &[id])),
            commands,
            cx,
        );
    }
}

/// The tabs of a window. Their names are marked with `text!`.
pub fn tabs<Form: 'static, const COUNT: usize>(
    id: &'static str,
    names: [&'static str; COUNT],
    open: usize,
    cx: &Context<Form>,
    on_open: impl Fn(&mut Form, usize, &mut Context<Form>) + 'static,
) -> Div {
    let on_open = cx.listener(move |form, open: &usize, _, cx| {
        on_open(form, *open, cx);
        cx.notify();
    });
    let tabs = TabBar::new(id).segmented().selected_index(open);
    h_flex().child(tabs.children(names.map(translate)).on_click(on_open))
}

/// The function of a widget, and the buttons to choose another one or none.
pub fn function_line(
    show: &Show,
    function: Option<FunctionId>,
    enabled: bool,
    attach: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    detach: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let known = function.and_then(|id| Some((id, show.functions.get(&id)?)));
    let name = known.map_or(SharedString::from(tr!("No function")), |(id, function)| {
        name_of(id, function).into()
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
    let button = |id: &'static str, name: &'static str| Button::new(id).outline().label(name);
    let label = |text| div().w(LABEL).text_color(colours(cx).ink_muted).child(text);
    let attach = button("attach", tr!("Attach…")).disabled(!enabled).on_click(attach);
    let detach =
        button("detach", tr!("Detach")).disabled(!enabled || function.is_none()).on_click(detach);
    v_flex()
        .gap_2()
        .text_sm()
        .child(h_flex().gap_2().child(label(tr!("Function"))).child(name))
        .child(h_flex().gap_2().child(label("")).child(attach).child(detach))
}

/// A line with a text field for the name of a widget.
pub fn name_line(label: &'static str, field: &Entity<InputState>, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(div().w(LABEL).text_sm().text_color(colours(cx).ink_muted).child(label))
        .child(
            div().id("caption").test_support().flex_1().child(Input::new(field).aria_label(label)),
        )
}

/// Lets the content scroll in a window that is too low for it.
pub fn in_window(content: Div, window: &Window) -> impl IntoElement + use<> {
    use gpui_kit::component::scroll::ScrollableElement as _;
    let rem = |rems: f32| gpui_kit::rems(rems).to_pixels(window.rem_size());
    let most = (window.viewport_size().height - rem(17.0)).max(rem(10.0));
    // At its edges it cuts off what is outside, so focus rings need some room.
    let scrolled = div().id("properties").max_h(most).overflow_y_scrollbar();
    div().mx_neg_1().child(scrolled.child(content.px_1()))
}

/// The same height for every tab, so that the tabs and buttons stay where they are.
pub fn tab_page(page: Div, window: &Window) -> impl IntoElement + use<> {
    div().h(tab_height(window)).child(in_window(page, window))
}

pub fn tab_height(window: &Window) -> Pixels {
    let rem = window.rem_size();
    let height = rems(36.0).to_pixels(rem);
    let most = window.viewport_size().height - rems(17.0).to_pixels(rem);
    height.min(most.max(rems(10.0).to_pixels(rem)))
}
