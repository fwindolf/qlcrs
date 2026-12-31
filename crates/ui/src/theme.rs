//! Calm colours, so that the light on stage and in the lists stands out.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::*;
use qlcrs_core::FunctionKind;

const LIGHT: &str = include_str!("theme/light.json");
const DARK: &str = include_str!("theme/dark.json");

pub fn init(cx: &mut App) {
    let read = |text| Rc::new(serde_json::from_str::<ThemeConfig>(text).expect("a valid theme"));
    let (light, dark) = (read(LIGHT), read(DARK));
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    follow_system(cx);
}

pub fn follow_system(cx: &mut App) {
    Theme::change(ThemeMode::from(cx.window_appearance()), None, cx);
}

pub fn toggle(cx: &mut App) {
    let mode = if Theme::global(cx).is_dark() { ThemeMode::Light } else { ThemeMode::Dark };
    Theme::change(mode, None, cx);
}

/// Every kind of function has its colour everywhere.
pub fn kind_colour(kind: &FunctionKind, cx: &App) -> Hsla {
    let theme = Theme::global(cx);
    match kind {
        FunctionKind::Scene(_) => theme.blue,
        FunctionKind::Collection(_) => theme.green,
        FunctionKind::Chaser(_) => theme.yellow,
        FunctionKind::Sequence(_) => theme.cyan,
        FunctionKind::Efx(_) => theme.magenta,
        FunctionKind::Matrix(_) => theme.red,
    }
}
