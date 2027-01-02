//! Windows in front of the page that ask for something.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use futures::channel::oneshot;

use crate::theme::colours;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::{
    Disableable as _, WindowExt as _, scroll::ScrollableElement as _, v_flex,
};
use gpui_kit::*;
use qlcrs_language::{tr, translate};

/// Shows `content` above "Cancel" and a button called `action`. `take` gives whether the content is
/// complete, and only then the dialog closes. The caller moves the focus into the content.
pub fn ask(
    title: impl Into<SharedString>,
    content: impl Into<AnyView>,
    action: impl Into<SharedString>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
    take: impl Fn(&mut Window, &mut App) -> bool + 'static,
) {
    ask_when(title, content, (action, |_: &App| true), width, window, cx, take);
}

/// The same, with a button that waits until something is `ready`.
pub fn ask_when(
    title: impl Into<SharedString>,
    content: impl Into<AnyView>,
    (action, ready): (impl Into<SharedString>, impl Fn(&App) -> bool + 'static),
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
    take: impl Fn(&mut Window, &mut App) -> bool + 'static,
) {
    ask_and_keep(title, content, (action, ready), width, window, cx, (take, |_, _| true));
}

/// The same for what takes long to enter. `leave` gives whether it can be lost when the user closes the
/// dialog without the action.
pub fn ask_and_keep(
    title: impl Into<SharedString>,
    content: impl Into<AnyView>,
    (action, ready): (impl Into<SharedString>, impl Fn(&App) -> bool + 'static),
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
    done: (
        impl Fn(&mut Window, &mut App) -> bool + 'static,
        impl Fn(&mut Window, &mut App) -> bool + 'static,
    ),
) {
    ask_in_steps(title, content, |_| None, (action, ready), width, window, cx, done);
}

/// The same with another button in front of the main one, such as for the next page.
#[expect(clippy::too_many_arguments, reason = "the same as for the others, and one more")]
pub fn ask_in_steps(
    title: impl Into<SharedString>,
    content: impl Into<AnyView>,
    step: impl Fn(&App) -> Option<Button> + 'static,
    (action, ready): (impl Into<SharedString>, impl Fn(&App) -> bool + 'static),
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
    (take, leave): (
        impl Fn(&mut Window, &mut App) -> bool + 'static,
        impl Fn(&mut Window, &mut App) -> bool + 'static,
    ),
) {
    let (title, content, action) = (title.into(), content.into(), action.into());
    let (take, leave) = (Rc::new(take), Rc::new(leave));
    window.open_dialog(cx, move |dialog, _, cx| {
        let (take, leave) = (take.clone(), leave.clone());
        let footer = DialogFooter::new()
            .child(div().child(DialogClose::new().trigger(|button| button.label(tr!("Cancel")))))
            .children(step(cx))
            .child(div().child(
                DialogAction::new().child(
                    Button::new("take").primary().label(action.clone()).disabled(!ready(cx)),
                ),
            ));
        dialog
            .bg(colours(cx).surface)
            .w(width)
            // A slip beside the dialog must not lose what was entered.
            .overlay_closable(false)
            .title(title.clone())
            .child(content.clone())
            .button_props(
                DialogButtonProps::default()
                    .on_ok(move |_, window, cx| take(window, cx))
                    .on_cancel(move |_, window, cx| leave(window, cx)),
            )
            .footer(footer)
    });
}

/// Shows something to look at or to try, until somebody closes it.
pub fn show(
    title: impl Into<SharedString>,
    content: impl Into<AnyView>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, content) = (title.into(), content.into());
    window.open_dialog(cx, move |dialog, _, cx| {
        let close = DialogAction::new().child(Button::new("take").primary().label(tr!("OK")));
        dialog
            .bg(colours(cx).surface)
            .w(width)
            .title(title.clone())
            .child(content.clone())
            .footer(DialogFooter::new().child(div().child(close)))
    });
}

/// Shows paragraphs until somebody closes them.
pub fn tell(title: impl Into<SharedString>, text: Vec<String>, window: &mut Window, cx: &mut App) {
    let title = title.into();
    let text: Vec<_> = text.into_iter().map(SharedString::from).collect();
    window.open_dialog(cx, move |dialog, window, cx| {
        let lines = v_flex().id("lines").gap_3().max_h_96();
        let close = DialogAction::new().child(Button::new("take").primary().label(tr!("OK")));
        dialog
            .bg(colours(cx).surface)
            .w(rems(28.0).to_pixels(window.rem_size()))
            .title(title.clone())
            .child(div().id("told").test_support().child(lines.overflow_y_scrollbar().children(
                text.iter().map(|text| {
                    // Its text is its name.
                    div().id(text.clone()).test_support().child(text.clone())
                }),
            )))
            .footer(DialogFooter::new().child(div().child(close)))
    });
}

type Reply = RefCell<Option<oneshot::Sender<usize>>>;

/// The questions that wait for an answer, with their titles.
#[derive(Default)]
struct Waiting(Vec<(SharedString, Weak<Reply>)>);

impl Global for Waiting {}

/// Asks to choose one of `answers`, the main one first. The one with the number `safe`, where
/// nothing is lost, stands on the right, and Enter takes it. Gives the number, or an error if the
/// question is closed or already waiting. Unlike the questions of GPUI, it leaves Blackout and Stop
/// all within reach and lets no click through.
pub fn choose(
    question: impl Into<SharedString>,
    text: Option<SharedString>,
    // Marked with `text!`.
    (answers, safe): (&'static [&'static str], usize),
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    let question = question.into();
    let (sender, receiver) = oneshot::channel();
    let waiting = &mut cx.default_global::<Waiting>().0;
    waiting.retain(|(_, reply)| reply.upgrade().is_some_and(|reply| reply.borrow().is_some()));
    if waiting.iter().any(|(other, _)| *other == question) {
        return receiver;
    }
    let reply = Rc::new(RefCell::new(Some(sender)));
    waiting.push((question.clone(), Rc::downgrade(&reply)));
    let focus = cx.focus_handle();
    let on_safe = focus.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let others = answers.iter().enumerate().rev().filter(|(number, _)| *number != safe);
        let buttons = others.chain([(safe, &answers[safe])]).map(|(number, answer)| {
            let reply = reply.clone();
            let button = Button::new(*answer).label(translate(answer));
            let button = match number == safe {
                true => button.primary().track_focus(&on_safe),
                false => button,
            };
            button.on_click(move |_, window, cx| {
                if let Some(sender) = reply.take() {
                    // Whoever asked may be gone.
                    _ = sender.send(number);
                    window.close_dialog(cx);
                }
            })
        });
        // It stays for a moment while it fades out.
        let dismissed = reply.clone();
        dialog
            .bg(colours(cx).surface)
            .w(rems(28.0).to_pixels(window.rem_size()))
            .overlay_closable(false)
            .on_close(move |_, _, _| _ = dismissed.take())
            .title(question.clone())
            .children(text.clone())
            .footer(DialogFooter::new().children(buttons))
    });
    focus.focus(window, cx);
    receiver
}
