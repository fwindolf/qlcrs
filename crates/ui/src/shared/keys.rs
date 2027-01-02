//! The names that QLC+ gives to keys.

use gpui_kit::{Keystroke, Modifiers};

/// The names that a key can have in a project, in the notation of Qt, such as `Shift+F5`. Nothing
/// for a modifier alone.
///
/// Some systems leave out Shift for a key that is a different sign with it, so `held` says what is
/// really held. They also do not tell where a digit was typed, but QLC+ does.
pub fn names_of(keystroke: &Keystroke, held: Modifiers) -> Vec<String> {
    let key = match keystroke.key.as_str() {
        "" | "shift" | "control" | "ctrl" | "alt" | "platform" | "function" | "capslock" => {
            return Vec::new();
        }
        "space" => "Space".into(),
        "enter" => "Return".into(),
        "escape" => "Esc".into(),
        "tab" => "Tab".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Del".into(),
        "insert" => "Ins".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDown".into(),
        "up" => "Up".into(),
        "down" => "Down".into(),
        "left" => "Left".into(),
        "right" => "Right".into(),
        key => key.to_uppercase(),
    };
    let modifiers =
        Modifiers { shift: keystroke.modifiers.shift || held.shift, ..keystroke.modifiers };
    // On a Mac, Qt calls the command key Ctrl and the control key Meta.
    let (ctrl, meta) = match cfg!(target_os = "macos") {
        true => (modifiers.platform, modifiers.control),
        false => (modifiers.control, modifiers.platform),
    };
    let mut name = String::new();
    for (held, modifier) in
        [(meta, "Meta+"), (ctrl, "Ctrl+"), (modifiers.alt, "Alt+"), (modifiers.shift, "Shift+")]
    {
        if held {
            name.push_str(modifier);
        }
    }
    let is_on_pad = key == "Return" || key.chars().all(|sign| "0123456789+-*/.,".contains(sign));
    // QLC+ calls the other Enter key by its own name.
    let on_pad = if key == "Return" { "Num+Enter".into() } else { format!("Num+{key}") };
    let other = is_on_pad.then(|| format!("{name}{on_pad}"));
    [name + &key].into_iter().chain(other).collect()
}

/// Escape alone. Together with other keys it stops all functions, also while the user types.
pub fn is_escape(keystroke: &Keystroke) -> bool {
    keystroke.key == "escape" && !keystroke.modifiers.modified()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_like_in_qt() {
        let shift = Modifiers { shift: true, ..Modifiers::default() };
        let nothing = Modifiers::default();
        for (key, held, names) in [
            ("a", nothing, &["A"][..]),
            ("shift-f5", shift, &["Shift+F5"]),
            ("alt-shift-pageup", shift, &["Alt+Shift+PgUp"]),
            ("space", nothing, &["Space"]),
            ("ö", nothing, &["Ö"]),
            ("1", nothing, &["1", "Num+1"]),
            ("enter", nothing, &["Return", "Num+Enter"]),
            ("!", shift, &["Shift+!"]),
            ("shift", shift, &[]),
        ] {
            assert_eq!(names_of(&Keystroke::parse(key).unwrap(), held), names, "{key}");
        }
    }
}
