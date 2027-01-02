//! The design system in GPUI. All values come from design/tokens.json, the rules are in
//! design/README.md.

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
use qlcrs_core::Show;
use serde_json::{Map, Value, json};

use crate::settings::{Skin, change, settings};

const CLASSIC_TOKENS: &str = include_str!("../../../design/tokens.json");
const MODERN_TOKENS: &str = include_str!("../../../design/modern/tokens.json");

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
    ground = "ground",
    surface = "surface",
    raised = "raised",
    well = "well",
    pad = "pad",
    pad_alone = "pad-alone",
    pad_line = "pad-line",
    cue_back = "cue-back",
    cue_line = "cue-line",
    cue_now = "cue-now",
    on_cue_now = "on-cue-now",
    cue_sign = "cue-sign",
    line = "line",
    edge = "edge",
    hover = "hover",
    control = "control",
    control_line = "control-line",
    bar_control = "bar-control",
    ink = "ink",
    ink_muted = "ink-muted",
    live = "live",
    live_ink = "live-ink",
    live_soft = "live-soft",
    operate_bar = "operate-bar",
    edit_ink = "edit-ink",
    edit_soft = "edit-soft",
    danger = "danger",
    on_danger = "on-danger",
    danger_ink = "danger-ink",
    danger_soft = "danger-soft",
    ok_ink = "ok-ink",
    device = "device",
    device_edge = "device-edge",
    device_control = "device-control",
    device_well = "device-well",
    device_ink = "device-ink",
    gobo = "gobo",
    console_off = "console-off",
    console_on = "console-on",
    console_elsewhere = "console-elsewhere",
    console_override = "console-override",
    console_outline = "console-outline",
    fixture_even = "fixture-even",
    fixture_odd = "fixture-odd",
    held = "held",
    page = "page",
    cap = "cap",
    cap_line = "cap-line",
    cap_mid = "cap-mid",
    cap_low = "cap-low",
    cap_end = "cap-end",
    cap_edge = "cap-edge",
    master_cap = "master-cap",
    master_cap_mid = "master-cap-mid",
    submaster_cap = "submaster-cap",
    submaster_cap_mid = "submaster-cap-mid",
    submaster_cap_end = "submaster-cap-end",
    fader_back = "fader-back",
    fader_back_end = "fader-back-end",
    fader_back_edge = "fader-back-edge",
    fader_fill = "fader-fill",
    fader_fill_end = "fader-fill-end",
    fader_fill_edge = "fader-fill-edge",
    submaster_fill = "submaster-fill",
    submaster_fill_end = "submaster-fill-end",
    header = "header",
    header_end = "header-end",
    solo_header = "solo-header",
    solo_header_end = "solo-header-end",
    on_header = "on-header",
    console_key = "console-key",
    console_key_on = "console-key-on",
    console_key_held = "console-key-held",
    on_console_key = "on-console-key",
    pair_one = "pair-one",
    pair_other = "pair-other",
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
    bar_tool = "bar-tool",
    tab_bar = "tab-bar",
    sign = "sign",
    sign_lg = "sign-lg",
    inspector = "inspector",
    tile = "tile",
    page_gap = "page-gap",
    page_pad = "page-pad",
    row_inset = "row-inset",
    row_gap = "row-gap",
    fader_track = "fader-track",
    fader_cap = "fader-cap",
    cap_mark = "cap-mark",
    cap_width = "cap-width",
    cap_line = "cap-line",
    knob = "knob",
    radius_sm = "radius-sm",
    radius_page = "radius-page",
    radius_row = "radius-row",
    radius_pad = "radius-pad",
    radius_frame = "radius-frame",
    radius_track = "radius-track",
});

struct Tokens {
    dark: Map<String, Value>,
    light: Map<String, Value>,
    lengths: Map<String, Value>,
}

impl Tokens {
    fn read(content: &str) -> Self {
        let tokens: Value = serde_json::from_str(content).expect("valid tokens");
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
        Self { dark: of("color", "/value/dark"), light: of("color", "/value/light"), lengths }
    }

    fn with(mut self, other: Self) -> Self {
        self.dark.extend(other.dark);
        self.light.extend(other.light);
        self.lengths.extend(other.lengths);
        self
    }
}

/// All that a look changes, apart from its icons.
struct Values {
    tokens: Tokens,
    dark: Colours,
    light: Colours,
    sizes: Sizes,
}

impl Values {
    fn read(tokens: Tokens) -> Self {
        Self {
            dark: Colours::read(&tokens.dark),
            light: Colours::read(&tokens.light),
            sizes: Sizes::read(&tokens.lengths),
            tokens,
        }
    }
}

static CLASSIC: LazyLock<Values> = LazyLock::new(|| Values::read(Tokens::read(CLASSIC_TOKENS)));
/// Its file only has what differs.
static MODERN: LazyLock<Values> =
    LazyLock::new(|| Values::read(Tokens::read(CLASSIC_TOKENS).with(Tokens::read(MODERN_TOKENS))));

fn values(skin: Skin) -> &'static Values {
    match skin {
        Skin::Classic => &CLASSIC,
        Skin::Modern => &MODERN,
    }
}

/// Whether the menus have what changes many things at once. Classic stays like QLC+ 4 without it.
pub fn offers_batches(cx: &App) -> bool {
    skin(cx) == Skin::Modern
}

/// For the colours that are chosen in one place. Without it, Classic has them only in a show that uses them.
const CLASSIC_OFFERS_CENTRAL_COLOURS: bool = true;

pub fn offers_central_colours(show: &Show, cx: &App) -> bool {
    CLASSIC_OFFERS_CENTRAL_COLOURS || skin(cx) == Skin::Modern || !show.central_colours.is_empty()
}

/// Whether a fader is flat with a scale beside it. In Classic it is shaded as in QLC+ 4.
pub fn has_flat_faders(cx: &App) -> bool {
    skin(cx) == Skin::Modern
}

/// Whether the console is as large as it has room for until the user chooses. QLC+ 4 never changes its size.
pub fn fits_console(cx: &App) -> bool {
    skin(cx) == Skin::Modern
}

pub fn skin(cx: &App) -> Skin {
    settings(cx).skin
}

fn text<'a>(values: &'a Map<String, Value>, token: &str) -> &'a str {
    values.get(token).and_then(Value::as_str).unwrap_or_else(|| panic!("no token {token}"))
}

fn pixels(value: &str) -> f32 {
    value.strip_suffix("px").and_then(|number| number.parse().ok()).expect("a length in px")
}

/// The colours of the design system that GPUI Kit has no name for.
pub fn colours(cx: &App) -> &'static Colours {
    let values = values(skin(cx));
    if Theme::global(cx).is_dark() { &values.dark } else { &values.light }
}

/// For what is dark in both themes.
pub fn on_dark(cx: &App) -> &'static Colours {
    &values(skin(cx)).dark
}

pub fn sizes(cx: &App) -> &'static Sizes {
    &values(skin(cx)).sizes
}

/// The colour of a token that only the icons of the modern look have, in the light theme and in the dark one.
pub fn modern_colours(token: &str) -> [&'static str; 2] {
    [text(&MODERN.tokens.light, token), text(&MODERN.tokens.dark, token)]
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
fn config(skin: Skin, mode: ThemeMode) -> ThemeConfig {
    let tokens = &values(skin).tokens;
    let (name, colours) = match mode {
        ThemeMode::Dark => ("dark", &tokens.dark),
        ThemeMode::Light => ("light", &tokens.light),
    };
    let pairs = [
        ("background", "field"),
        ("foreground", "ink"),
        ("border", "line"),
        ("muted.background", "hover"),
        ("muted.foreground", "ink-muted"),
        ("accent.background", "hover"),
        ("accent.foreground", "ink"),
        ("button.background", "control"),
        ("button.hover.background", "control-hover"),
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
        ("input.border", "control-line"),
        ("ring", "edit-ink"),
        ("caret", "ink"),
        ("link", "edit-ink"),
        ("selection.background", "edit-soft"),
        ("drag.border", "edit-ink"),
        ("drop_target.background", "edit-soft"),
        ("popover.background", "raised"),
        ("popover.foreground", "ink"),
        ("sidebar.background", "bar"),
        ("sidebar.border", "bar-line"),
        ("sidebar.foreground", "ink-muted"),
        ("sidebar.accent.background", "edit-soft"),
        ("sidebar.accent.foreground", "edit-ink"),
        ("title_bar.background", "bar"),
        ("title_bar.border", "bar-line"),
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
        ("tab_bar.segmented.background", "choices"),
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
    let radius = |token| pixels(text(&tokens.lengths, token)) as usize;
    let colours: Map<_, _> =
        pairs.iter().map(|(kit, token)| ((*kit).into(), text(colours, token).into())).collect();
    let config = json!({
        "name": format!("QLCrs {name}"),
        "mode": name,
        "font.size": TEXT,
        "font.family": FONT,
        "radius": radius("radius-md"),
        "radius.lg": radius("radius-lg"),
        "shadow": skin == Skin::Modern,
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
    apply(cx);
}

/// In the look that the user chose. Light or dark as chosen, too, otherwise like the system.
pub fn apply(cx: &mut App) {
    let skin = skin(cx);
    let [light, dark] = [ThemeMode::Light, ThemeMode::Dark].map(|mode| Rc::new(config(skin, mode)));
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    let mode = match settings(cx).is_dark {
        Some(true) => ThemeMode::Dark,
        Some(false) => ThemeMode::Light,
        None => ThemeMode::from(cx.window_appearance()),
    };
    Theme::change(mode, None, cx);
    let selected = colours(cx).edit_soft.into();
    let sets_rows_apart = sizes(cx).row_gap != rems(0.0);
    // The kit makes these so transparent that nobody sees what is selected.
    Theme::update(cx, |theme| {
        theme.list_active = selected;
        theme.table_active = selected;
        if sets_rows_apart {
            theme.table_row_border = transparent_black();
        }
    });
}

/// From then on the window no longer follows the system, which might change during a show.
pub fn toggle(cx: &mut App) {
    let is_dark = !Theme::global(cx).is_dark();
    change(cx, |settings| settings.is_dark = Some(is_dark));
    apply(cx);
}

pub fn change_skin(skin: Skin, cx: &mut App) {
    change(cx, |settings| settings.skin = skin);
    apply(cx);
}

/// Digits of one width, so a number that changes does not jitter.
pub fn tabular() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{Rgba, TestAppContext};
    use serde_json::{Map, Value};

    use super::{Skin, text, values};
    use crate::icons::INKS;

    fn luminance(colours: &Map<String, Value>, token: &str) -> f32 {
        let Rgba { r, g, b, .. } = Rgba::try_from(text(colours, token)).unwrap();
        let linear =
            |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    #[test]
    fn everything_can_be_read_in_both_themes() {
        const PLAIN: [&str; 6] = ["ground", "surface", "raised", "page", "field", "bar"];
        let pairs: &[(&str, &[&str], f32)] = &[
            ("device-ink", &["device", "device-control", "device-well"], 3.0),
            ("ink", &PLAIN, 7.0),
            ("ink", &["hover", "well", "live-soft", "edit-soft", "danger-soft"], 7.0),
            ("on-cue-now", &["cue-now"], 4.5),
            ("cue-sign", &["cue-now"], 3.0),
            ("ink", &["pad", "pad-alone", "cue-back"], 7.0),
            ("ink", &["control", "control-hover", "bar-control", "choices"], 7.0),
            ("ink-muted", &["control", "choices"], 4.5),
            ("edit-ink", &["control", "choices"], 4.5),
            ("ink", &["fixture-even", "fixture-odd"], 7.0),
            // A free address has no fill.
            ("fixture-even", &["surface"], 1.25),
            ("fixture-odd", &["surface"], 1.25),
            ("ink", &["held"], 4.5),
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
            ("on-header", &["header", "header-end", "solo-header", "solo-header-end"], 4.5),
            ("on-console-key", &["console-key"], 4.5),
            ("cap-line", &["cap-mid", "cap-low"], 3.0),
            ("cap-line", &["master-cap-mid"], 3.0),
            // Users give the buttons any colour, so the border only has the line beside it.
            ("console-off", &["console-outline"], 3.0),
            ("console-on", &["console-outline"], 3.0),
            ("console-elsewhere", &["console-outline"], 3.0),
            ("console-override", &["console-outline", "ground"], 3.0),
            ("pair-one", &["console-outline"], 3.0),
            ("pair-other", &["console-outline"], 3.0),
        ];
        let themes = [Skin::Classic, Skin::Modern].map(|skin| {
            let tokens = &values(skin).tokens;
            [(skin, "dark", &tokens.dark), (skin, "light", &tokens.light)]
        });
        let icons = INKS.map(|ink| (ink, &["bar", "page", "raised", "edit-soft"][..], 3.0));
        for (skin, theme, colours) in themes.into_iter().flatten() {
            let icons = icons.iter().filter(|_| skin == Skin::Modern);
            for (front, backs, least) in pairs.iter().chain(icons) {
                for back in *backs {
                    let (a, b) = (luminance(colours, front), luminance(colours, back));
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(
                        contrast >= *least,
                        "{skin:?}, {theme}: {front} on {back} is {contrast:.2}"
                    );
                }
            }
        }
    }

    #[gpui_kit::test]
    fn the_colours_follow_the_look_and_the_theme(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            for skin in [Skin::Classic, Skin::Classic, Skin::Modern, Skin::Modern] {
                super::change_skin(skin, cx);
                super::toggle(cx);
                // Hues lose a little on their way through the kit.
                let (ours, kits) = (super::colours(cx).ink, Rgba::from(cx.theme().foreground));
                assert!((ours.r - kits.r).abs() < 0.01, "{ours:?} is not {kits:?}");
            }
        });
    }
}
