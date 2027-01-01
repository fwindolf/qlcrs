//! Draws text in the fonts of widgets and matrices.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{AbsoluteLength, FontWeight, Styled};
pub use qlcrs_core::QtFont;

/// The size is separate, because the console scales it.
pub fn in_font<E: Styled + FluentBuilder>(
    element: E,
    font: &QtFont,
    size: impl Into<AbsoluteLength>,
) -> E {
    element
        .font_family(font.family.clone())
        .text_size(size)
        .font_weight(FontWeight(font.weight))
        .when(font.italic, |text| text.italic())
        .when(font.underline, |text| text.underline())
        .when(font.strikeout, |text| text.line_through())
}
