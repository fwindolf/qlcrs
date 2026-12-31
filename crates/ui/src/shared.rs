//! What several areas of the window build on. What belongs to one area lives there.

pub mod channel_mark;
pub mod dialog;
pub mod fixture_picker;
#[cfg_attr(not(test), expect(dead_code, reason = "the first caller removes this"))]
pub mod function_picker;
pub mod function_rows;
pub mod function_tree;
pub mod look;
pub mod name_field;
pub mod number_field;
pub mod parts;
pub mod tree;
