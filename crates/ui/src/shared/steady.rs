//! Rows that can be dragged and still be clicked by a hand that is not quite still.

use gpui_kit::*;

/// How far the pointer moves until a press becomes a drag, as in QLC+. GPUI begins one after two
/// pixels, and then the click is lost.
pub const DRAGS_AFTER: Pixels = px(10.0);

/// Where the left button went down on something that can be dragged.
struct PressedAt(Option<Point<Pixels>>);

impl Global for PressedAt {}

/// Put this into what can be dragged. It keeps small movements from its parent.
pub fn steady() -> impl IntoElement {
    canvas(
        // What lies on top of it, such as a dialog, gets every movement.
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hitbox.is_hovered(window)
                {
                    cx.set_global(PressedAt(Some(event.position)));
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && cx.has_global::<PressedAt>() {
                    cx.set_global(PressedAt(None));
                }
            });
            window.on_mouse_event(|event: &MouseMoveEvent, phase, _, cx| {
                // The parent may hear the mouse before its children, but not in this phase.
                if phase.capture()
                    && event.pressed_button == Some(MouseButton::Left)
                    && !cx.has_active_drag()
                    && let Some(PressedAt(Some(from))) = cx.try_global()
                    && (event.position - *from).magnitude() <= f64::from(DRAGS_AFTER)
                {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_full()
}
