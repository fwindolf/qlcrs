//! The design system in GPUI. All values come from design/tokens.json, the rules are in
//! design/README.md.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
use serde_json::{Map, Value, json};

use crate::settings::{change, settings};

const TOKENS: &str = include_str!("../../../design/tokens.json");

macro_rules! font {
    ($name:literal) => {
        Cow::Borrowed(include_bytes!(concat!("../../../design/fonts/", $name, ".ttf")).as_slice())
    };
}

/// What 100% is. GPUI's text sizes are parts of it: `text_xs` is 12 px, `text_sm` is 14 px.
const TEXT: f32 = 16.0;
const FONT: &str = "Atkinson Hyperlegible Next";

macro_rules! tokens {
    ($name:ident: $type:ty, $read:expr, { $($field:ident = $token:literal,)* }) => {
        #[derive(Clone, Copy, Debug)]
        pub struct $name {
            $(pub $field: $type,)*
        }

        impl $name {
            fn read(values: &Map<String, Value>) -> Self {
                Self { $($field: $read(text(values, $token)),)* }
            }
        }
    };
}

tokens!(Colours: Rgba, |value| Rgba::try_from(value).expect("a colour"), {
    surface = "surface",
    raised = "raised",
    well = "well",
    line = "line",
    edge = "edge",
    hover = "hover",
    ink = "ink",
    ink_muted = "ink-muted",
    live = "live",
    live_ink = "live-ink",
    live_soft = "live-soft",
    edit_ink = "edit-ink",
    edit_soft = "edit-soft",
    danger = "danger",
    on_danger = "on-danger",
    danger_ink = "danger-ink",
    danger_soft = "danger-soft",
    ok_ink = "ok-ink",
    gobo = "gobo",
    console_off = "console-off",
    console_on = "console-on",
    console_elsewhere = "console-elsewhere",
    console_override = "console-override",
    console_outline = "console-outline",
});

// The sizes grow with the text when the interface is enlarged.
tokens!(Sizes: Rems, |value| rems(pixels(value) / TEXT), {
    control_sm = "control-sm",
    control = "control",
    control_lg = "control-lg",
    row_sm = "row-sm",
    row = "row",
    row_lg = "row-lg",
    bar = "bar",
    radius_sm = "radius-sm",
});

struct Tokens {
    dark: Map<String, Value>,
    light: Map<String, Value>,
    lengths: Map<String, Value>,
}

static ALL: LazyLock<Tokens> = LazyLock::new(|| {
    let tokens: Value = serde_json::from_str(TOKENS).expect("valid tokens");
    let of = |family: &str, value: &str| -> Map<String, Value> {
        let family = tokens[family]["tokens"].as_array().expect("a family of tokens");
        let entry = |token: &Value| {
            let name = token["name"].as_str().expect("a name");
            (name.to_owned(), token.pointer(value).expect("a value").clone())
        };
        family.iter().map(entry).collect()
    };
    let mut lengths = of("size", "/value");
    lengths.extend(of("radius", "/value"));
    Tokens { dark: of("color", "/value/dark"), light: of("color", "/value/light"), lengths }
});

static DARK: LazyLock<Colours> = LazyLock::new(|| Colours::read(&ALL.dark));
static LIGHT: LazyLock<Colours> = LazyLock::new(|| Colours::read(&ALL.light));
static SIZES: LazyLock<Sizes> = LazyLock::new(|| Sizes::read(&ALL.lengths));

fn text<'a>(values: &'a Map<String, Value>, token: &str) -> &'a str {
    values.get(token).and_then(Value::as_str).unwrap_or_else(|| panic!("no token {token}"))
}

fn pixels(value: &str) -> f32 {
    value.strip_suffix("px").and_then(|number| number.parse().ok()).expect("a length in px")
}

/// The colours of the design system that GPUI Kit has no name for.
pub fn colours(cx: &App) -> &'static Colours {
    if Theme::global(cx).is_dark() { &DARK } else { &LIGHT }
}

/// For what is dark in both themes.
pub fn on_dark() -> &'static Colours {
    &DARK
}

pub fn sizes() -> &'static Sizes {
    &SIZES
}

fn luminance(Rgba { r, g, b, .. }: Rgba) -> f32 {
    let linear = |part: f32| part.powf(2.2);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Black or white, whichever can be read better.
pub fn readable_on(background: Rgba) -> Rgba {
    let (black, white) = (rgb(0x00_0000), rgb(0xff_ffff));
    if contrast(black, background) > contrast(white, background) { black } else { white }
}

/// What the names of GPUI Kit mean in the design system.
fn config(name: &str, mode: &str, colours: &Map<String, Value>) -> ThemeConfig {
    let pairs = [
        ("background", "ground"),
        ("foreground", "ink"),
        ("border", "line"),
        ("muted.background", "hover"),
        ("muted.foreground", "ink-muted"),
        ("accent.background", "hover"),
        ("accent.foreground", "ink"),
        ("button.background", "raised"),
        ("button.hover.background", "hover"),
        ("button.active.background", "line"),
        ("button.foreground", "ink"),
        ("secondary.background", "raised"),
        ("secondary.hover.background", "hover"),
        ("secondary.active.background", "line"),
        ("secondary.foreground", "ink"),
        ("primary.background", "edit"),
        ("primary.hover.background", "edit-ink"),
        ("primary.active.background", "edit-ink"),
        ("primary.foreground", "on-edit"),
        ("danger.background", "danger"),
        ("danger.hover.background", "danger-ink"),
        ("danger.active.background", "danger-ink"),
        ("danger.foreground", "on-danger"),
        ("success.background", "ok-ink"),
        ("success.foreground", "ground"),
        // There is no colour for warnings, because it would look live.
        ("warning.background", "ink-muted"),
        ("warning.foreground", "ground"),
        ("info.background", "ink-muted"),
        ("info.foreground", "ground"),
        ("input.border", "edge"),
        ("ring", "edit-ink"),
        ("caret", "ink"),
        ("link", "edit-ink"),
        ("selection.background", "edit-soft"),
        ("drag.border", "edit-ink"),
        ("drop_target.background", "edit-soft"),
        ("popover.background", "raised"),
        ("popover.foreground", "ink"),
        ("sidebar.background", "surface"),
        ("sidebar.border", "line"),
        ("sidebar.foreground", "ink-muted"),
        ("sidebar.accent.background", "edit-soft"),
        ("sidebar.accent.foreground", "edit-ink"),
        ("title_bar.background", "surface"),
        ("title_bar.border", "line"),
        ("status_bar.background", "surface"),
        ("status_bar.border", "line"),
        ("list.background", "surface"),
        ("list.hover.background", "hover"),
        ("list.active.background", "edit-soft"),
        ("list.active.border", "edit-ink"),
        ("table.background", "surface"),
        ("table.hover.background", "hover"),
        ("table.active.background", "edit-soft"),
        ("table.active.border", "edit-ink"),
        ("table.row.border", "line"),
        ("tab_bar.segmented.background", "well"),
        ("tab.foreground", "ink-muted"),
        ("tab.active.background", "edit-soft"),
        ("tab.active.foreground", "edit-ink"),
        ("slider.background", "ink-muted"),
        ("slider.thumb.background", "raised"),
        ("switch.background", "edge"),
        ("progress.bar.background", "edit"),
        ("scrollbar.thumb.background", "edge"),
        ("scrollbar.thumb.hover.background", "ink-muted"),
    ];
    let radius = |token| pixels(text(&ALL.lengths, token)) as usize;
    let colours: Map<_, _> =
        pairs.iter().map(|(kit, token)| ((*kit).into(), text(colours, token).into())).collect();
    let config = json!({
        "name": name,
        "mode": mode,
        "font.size": TEXT,
        "font.family": FONT,
        "radius": radius("radius-md"),
        "radius.lg": radius("radius-lg"),
        "shadow": false,
        "colors": colours,
    });
    serde_json::from_value(config).expect("a valid theme")
}

pub fn init(cx: &mut App) {
    let fonts = vec![
        font!("AtkinsonHyperlegibleNext-Regular"),
        font!("AtkinsonHyperlegibleNext-Medium"),
        font!("AtkinsonHyperlegibleNext-SemiBold"),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        eprintln!("The font could not be loaded: {error}");
    }
    let light = Rc::new(config("QLCrs Light", "light", &ALL.light));
    let dark = Rc::new(config("QLCrs Dark", "dark", &ALL.dark));
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    apply(cx);
}

/// Light or dark as the user chose, otherwise like the system.
pub fn apply(cx: &mut App) {
    let mode = match settings(cx).is_dark {
        Some(true) => ThemeMode::Dark,
        Some(false) => ThemeMode::Light,
        None => ThemeMode::from(cx.window_appearance()),
    };
    Theme::change(mode, None, cx);
    let selected = colours(cx).edit_soft.into();
    // The kit makes these so transparent that nobody sees what is selected.
    Theme::update(cx, |theme| {
        theme.list_active = selected;
        theme.table_active = selected;
    });
}

/// From then on the window no longer follows the system, which might change during a show.
pub fn toggle(cx: &mut App) {
    let is_dark = !Theme::global(cx).is_dark();
    change(cx, |settings| settings.is_dark = Some(is_dark));
    apply(cx);
}

/// Digits of one width, so a number that changes does not jitter.
pub fn tabular() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{Rgba, TestAppContext};
    use serde_json::{Map, Value};

    use super::{ALL, DARK, LIGHT, SIZES, config, text};

    fn luminance(colours: &Map<String, Value>, token: &str) -> f32 {
        let Rgba { r, g, b, .. } = Rgba::try_from(text(colours, token)).unwrap();
        let linear =
            |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    #[test]
    fn everything_can_be_read_in_both_themes() {
        const PLAIN: [&str; 3] = ["ground", "surface", "raised"];
        let pairs: &[(&str, &[&str], f32)] = &[
            ("ink", &PLAIN, 7.0),
            ("ink", &["hover", "well", "live-soft", "edit-soft", "danger-soft"], 7.0),
            ("ink-muted", &PLAIN, 4.5),
            ("ink-muted", &["hover", "well", "live-soft", "edit-soft"], 4.5),
            ("live-ink", &PLAIN, 4.5),
            ("live-ink", &["live-soft"], 4.5),
            ("edit-ink", &PLAIN, 4.5),
            ("edit-ink", &["edit-soft"], 4.5),
            ("danger-ink", &PLAIN, 4.5),
            ("danger-ink", &["danger-soft"], 4.5),
            ("ok-ink", &PLAIN, 4.5),
            ("on-live", &["live"], 4.5),
            ("on-edit", &["edit", "edit-ink"], 4.5),
            ("on-danger", &["danger", "danger-ink"], 4.5),
            ("edge", &PLAIN, 3.0),
            // Users give the buttons any colour, so the border only has the line beside it.
            ("console-off", &["console-outline"], 3.0),
            ("console-on", &["console-outline"], 3.0),
            ("console-elsewhere", &["console-outline"], 3.0),
            ("console-override", &["console-outline", "ground"], 3.0),
        ];
        for (theme, colours) in [("dark", &ALL.dark), ("light", &ALL.light)] {
            for (front, backs, least) in pairs {
                for back in *backs {
                    let (a, b) = (luminance(colours, front), luminance(colours, back));
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(contrast >= *least, "{theme}: {front} on {back} is {contrast:.2}");
                }
            }
        }
    }

    #[test]
    fn all_tokens_exist() {
        config("Dark", "dark", &ALL.dark);
        config("Light", "light", &ALL.light);
        LazyLock::force(&DARK);
        LazyLock::force(&LIGHT);
        LazyLock::force(&SIZES);
    }

    #[gpui_kit::test]
    fn the_colours_follow_the_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            for _ in 0..2 {
                super::toggle(cx);
                // Hues lose a little on their way through the kit.
                let (ours, kits) = (super::colours(cx).ink, Rgba::from(cx.theme().foreground));
                assert!((ours.r - kits.r).abs() < 0.01, "{ours:?} is not {kits:?}");
            }
        });
    }
}
