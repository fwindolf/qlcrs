//! Windows in front of the page that ask for something.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::{Disableable as _, WindowExt as _};
use gpui_kit::*;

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
    let (title, content, action) = (title.into(), content.into(), action.into());
    let take = Rc::new(take);
    window.open_dialog(cx, move |dialog, _, cx| {
        let take = take.clone();
        let footer =
            DialogFooter::new()
                .child(div().child(DialogClose::new().trigger(|button| button.label("Cancel"))))
                .child(div().child(DialogAction::new().child(
                    Button::new("take").primary().label(action.clone()).disabled(!ready(cx)),
                )));
        dialog
            .w(width)
            .title(title.clone())
            .child(content.clone())
            .button_props(DialogButtonProps::default().on_ok(move |_, window, cx| take(window, cx)))
            .footer(footer)
    });
}
