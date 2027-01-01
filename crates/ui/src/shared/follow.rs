//! Following the mouse while something is held.

use gpui_kit::{Context, MouseButton, MouseMoveEvent, MouseUpEvent, WeakEntity, Window};

/// Hears the mouse everywhere in the window until the next frame, so call it whenever the view is
/// painted, also while nothing is held: the button can be released before the next frame. Only the
/// left button holds something, so releasing another one does not let go.
pub fn follow_mouse<V: 'static>(
    view: WeakEntity<V>,
    window: &mut Window,
    moved: impl Fn(&mut V, &MouseMoveEvent, &mut Window, &mut Context<V>) + 'static,
    let_go: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    // The view may be closed when one of these comes.
    let moving = view.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() {
            _ = moving.update(cx, |view, cx| moved(view, event, window, cx));
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        // With Ctrl, macOS reports the left button as the right one.
        let is_left = event.button == MouseButton::Left
            || event.button == MouseButton::Right && event.modifiers.control;
        if phase.capture() && is_left {
            _ = view.update(cx, |view, cx| let_go(view, window, cx));
        }
    });
}
