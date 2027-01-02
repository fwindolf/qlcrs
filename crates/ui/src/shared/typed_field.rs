//! A text field that shows something of the show, such as a time.

use gpui_kit::component::input::InputState;
use gpui_kit::*;

/// Follows the show, but never over what somebody types.
pub struct TypedField {
    pub input: Entity<InputState>,
    /// What stands in it unless somebody types.
    shown: String,
}

impl TypedField {
    pub fn new(input: Entity<InputState>) -> Self {
        Self { input, shown: String::new() }
    }

    pub fn show(&mut self, text: String, window: &mut Window, cx: &mut App) {
        // What was typed may still have to be taken, although the field lost the focus already.
        if text == self.shown {
            return;
        }
        let input = self.input.read(cx);
        if input.focus_handle(cx).is_focused(window) && input.value() != self.shown {
            return;
        }
        self.shown.clone_from(&text);
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// Puts back what stood there before somebody typed.
    pub fn forget(&mut self, window: &mut Window, cx: &mut App) {
        let shown = self.shown.clone();
        self.input.update(cx, |input, cx| input.set_value(shown, window, cx));
    }

    /// What somebody typed since the last time. What it shows by itself may be rounded, so that never counts.
    pub fn take(&mut self, cx: &App) -> Option<String> {
        let now = self.input.read(cx).value();
        (now != self.shown).then(|| {
            self.shown = now.to_string();
            self.shown.clone()
        })
    }
}
