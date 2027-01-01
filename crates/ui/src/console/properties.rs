//! What the windows with the properties of a widget share.

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{Proposal, Request};
use qlcrs_core::{Command, FunctionId, Show, Widget, WidgetId, WidgetKind};
use qlcrs_language::{tr, translate};

use super::editing::{names, only_designing};
use super::{Console, edits};
use crate::shared::dialog::ask_and_keep;
use crate::shared::form::{LABEL, problem};
use crate::shared::function_tree::name_of;
use crate::theme::colours;

const WIDTH: Pixels = px(880.0);

/// What a window changes: the name of the edit for undo, and its commands.
pub(super) type Change = (String, Vec<Command>);

/// What a window shows, and why the engine refused it.
struct Page {
    form: AnyView,
    /// The show that the window was filled from. The form would take back what others changed since then, so the
    /// engine refuses that.
    since: u64,
    problem: Option<String>,
    sending: Option<Task<()>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.problem.clone().map(|text| {
            let again = tr!("Your input is still here. OK tries it again, and replaces what others have changed.");
            div().id("refused").test_support().child(problem(format!("{text} {again}"), cx))
        });
        v_flex().gap_2().child(self.form.clone()).children(problem)
    }
}

impl Console {
    /// Opens the window with the focus in the field for the caption. `take` gives what "OK" changes, or `None`
    /// if something is missing. The window closes once the engine has taken that, so that nothing that was
    /// entered is lost.
    pub(super) fn open_properties<Form: Render>(
        &mut self,
        title: String,
        form: Entity<Form>,
        caption: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, &Entity<Form>, &mut Context<Self>) -> Option<Change> + 'static,
    ) {
        let form = (form, |_: &Form, _: &App| true, |_: &Form, _: &mut App| {});
        self.open_properties_when(title, form, caption, window, cx, take);
    }

    /// The same, with an "OK" that waits until the form is `ready`, and first lets it `finish` its fields.
    pub(super) fn open_properties_when<Form: Render>(
        &mut self,
        title: String,
        (form, ready, finish): (
            Entity<Form>,
            impl Fn(&Form, &App) -> bool + 'static,
            impl Fn(&Form, &mut App) + 'static,
        ),
        caption: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
        take: impl Fn(&mut Self, &Entity<Form>, &mut Context<Self>) -> Option<Change> + 'static,
    ) {
        self.has_asked = true;
        let since = self.session.read(cx).now().number;
        let view = form.clone().into();
        let page = cx.new(|_| Page { form: view, since, problem: None, sending: None });
        let (this, take) = (cx.weak_entity(), Rc::new(take));
        let (filled, asked, leaving) = (form.clone(), page.clone(), page.clone());
        let ready = move |cx: &App| asked.read(cx).sending.is_none() && ready(filled.read(cx), cx);
        let shown = page.clone();
        let send = move |window: &mut Window, cx: &mut App| {
            if page.read(cx).sending.is_some() {
                return false;
            }
            form.update(cx, |form, cx| finish(form, cx));
            let (this, take) = (this.clone(), take.clone());
            let (form, page) = (form.clone(), page.clone());
            // Once the form has heard of it.
            window.defer(cx, move |window, cx| {
                let sent = this.update(cx, |this, cx| {
                    if let Some(change) = take(this, &form, cx) {
                        this.send_properties(&page, change, window, cx);
                    }
                });
                // Without a console, there is nothing left to change.
                if sent.is_err() {
                    window.close_dialog(cx);
                }
            });
            false
        };
        // Otherwise the answer would close whatever is open then.
        let leave = move |_: &mut Window, cx: &mut App| leaving.read(cx).sending.is_none();
        ask_and_keep(title, shown, (tr!("OK"), ready), WIDTH, window, cx, (send, leave));
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }

    fn send_properties(
        &mut self,
        page: &Entity<Page>,
        (label, commands): Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if commands.is_empty() {
            return window.close_dialog(cx);
        }
        let is_designing = self.is_designing();
        let session = self.session.clone();
        page.update(cx, |page, cx| {
            cx.notify();
            // The mode can change while the window is open.
            if !is_designing {
                page.problem = Some(only_designing().into());
                return;
            }
            let edit = Proposal { label, commands, blind: false, number: page.since };
            let answer = session
                .update(cx, |session, cx| session.question_from_window(Request::Apply(edit), cx));
            page.sending = Some(cx.spawn_in(window, async move |page, cx| {
                let answer = answer.await;
                _ = page.update_in(cx, |page, window, cx| {
                    page.sending = None;
                    match answer {
                        Ok(_) => window.close_dialog(cx),
                        Err(error) => {
                            page.problem = Some(error);
                            page.since = session.read(cx).now().number;
                        }
                    }
                    cx.notify();
                });
            }));
        });
    }

    /// What the window says about a widget.
    pub(super) fn set_properties(
        &self,
        id: WidgetId,
        caption: &Entity<InputState>,
        kind: WidgetKind,
        cx: &App,
    ) -> Change {
        let caption = caption.read(cx).value().to_string();
        let set = |widget: &mut Widget| {
            widget.kind = kind.clone();
            widget.caption.clone_from(&caption);
        };
        self.change_properties(id, set, cx)
    }

    pub(super) fn change_properties(
        &self,
        id: WidgetId,
        set: impl Fn(&mut Widget),
        cx: &App,
    ) -> Change {
        let show = &self.session.read(cx).ahead();
        let commands = edits::change(show, [id], |_, widget| set(widget));
        (tr!("Properties: {names}", names = names(show, &[id])), commands)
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
