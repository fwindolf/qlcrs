//! The fields of a text or a picture that a matrix shows.

use gpui_kit::component::input::{Input, InputEvent, InputState, NumberInput};
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{MatrixPicture, MatrixText, PatternRef, PictureMotion, TextMotion};

use super::{MatrixEditor, line};
use crate::functions::form::group;
use crate::icons::QlcIcon;
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::file::{for_project, pick_file};
use crate::shared::font::QtFont;
use crate::shared::font_dialog::pick_font;
use crate::shared::parts::tool;

/// As far as QLC+ shifts a text or a picture.
const FARTHEST: i32 = 255;

const TEXT_MOTIONS: [(TextMotion, &str); 3] = [
    (TextMotion::Letters, "Letters"),
    (TextMotion::Horizontal, "Horizontal"),
    (TextMotion::Vertical, "Vertical"),
];
const PICTURE_MOTIONS: [(PictureMotion, &str); 4] = [
    (PictureMotion::Still, "Static"),
    (PictureMotion::Horizontal, "Horizontal"),
    (PictureMotion::Vertical, "Vertical"),
    (PictureMotion::Pages, "Animation"),
];

/// The entry of the list of patterns that a pattern belongs to.
pub fn entry(pattern: &PatternRef) -> PatternRef {
    match pattern {
        PatternRef::Text(_) => PatternRef::Text(MatrixText::new()),
        PatternRef::Picture(_) => PatternRef::Picture(MatrixPicture::default()),
        PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => pattern.clone(),
    }
}

pub struct Drawn {
    text: Entity<InputState>,
    /// What the field for the text was given and made of it: it has no room for tabs and lines.
    given: (String, SharedString),
    text_motion: Entity<Choices<TextMotion>>,
    file: Entity<InputState>,
    picture_motion: Entity<Choices<PictureMotion>>,
    shift: [Entity<InputState>; 2],
    _changed: Vec<Subscription>,
}

impl Drawn {
    pub fn new(window: &mut Window, cx: &mut Context<MatrixEditor>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx));
        let file = cx.new(|cx| InputState::new(window, cx).placeholder("No image selected"));
        let shift = [0; 2].map(|start| {
            let farthest = f64::from(FARTHEST);
            cx.new(|cx| {
                let input = InputState::new(window, cx).default_value(start.to_string());
                input.min(-farthest).max(farthest).step(1.0)
            })
        });
        let (text_motion, on_text) =
            choices(named(&TEXT_MOTIONS), window, cx, |this: &mut MatrixEditor, _, _, cx| {
                this.take_typed(cx);
            });
        let (picture_motion, on_picture) =
            choices(named(&PICTURE_MOTIONS), window, cx, |this: &mut MatrixEditor, _, _, cx| {
                this.take_typed(cx);
            });
        let mut changed = vec![on_text, on_picture];
        changed.extend([&text, &shift[0], &shift[1]].map(|input| {
            cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
                InputEvent::Change => this.rest(cx),
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let now = this.matrix().map(|matrix| this.drawn.read(&matrix.pattern, cx));
                    this.take_typed(cx);
                    // What was no number, or one too far away, is not in the fields any more.
                    if let Some(now) = now {
                        this.drawn.show(&now, window, cx);
                    }
                }
                _ => {}
            })
        }));
        // Half a path is no file.
        changed.push(cx.subscribe(&file, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.take_typed(cx);
            }
        }));
        let given = Default::default();
        Self { text, given, text_motion, file, picture_motion, shift, _changed: changed }
    }

    pub fn show(&mut self, pattern: &PatternRef, window: &mut Window, cx: &mut App) {
        let mut put = |input: &Entity<InputState>, value: String, cx: &mut App| {
            if input.read(cx).value() != value {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
        };
        let (x, y) = match pattern {
            PatternRef::Text(text) => {
                if self.given.0 != text.text || self.given.1 != self.text.read(cx).value() {
                    put(&self.text, text.text.clone(), cx);
                    self.given = (text.text.clone(), self.text.read(cx).value());
                }
                text.shift
            }
            PatternRef::Picture(picture) => {
                put(&self.file, picture.file.clone(), cx);
                picture.shift
            }
            PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => return,
        };
        put(&self.shift[0], x.to_string(), cx);
        put(&self.shift[1], y.to_string(), cx);
        match pattern {
            PatternRef::Text(text) => show(&self.text_motion, &text.motion, window, cx),
            PatternRef::Picture(picture) => {
                show(&self.picture_motion, &picture.motion, window, cx);
            }
            PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => {}
        }
    }

    /// The pattern with what the fields say.
    pub fn read(&self, pattern: &PatternRef, cx: &App) -> PatternRef {
        let mut new = pattern.clone();
        let shift = |(x, y): (i32, i32)| {
            let typed = |input: &Entity<InputState>, before: i32| {
                let typed = input.read(cx).value().trim().parse::<i32>();
                typed.map_or(before, |new| match new == before {
                    // A project can have one that nobody could type here.
                    true => new,
                    false => new.clamp(-FARTHEST, FARTHEST),
                })
            };
            (typed(&self.shift[0], x), typed(&self.shift[1], y))
        };
        match &mut new {
            PatternRef::Text(text) => {
                let typed = self.text.read(cx).value();
                if typed != self.given.1 {
                    text.text = typed.to_string();
                }
                text.shift = shift(text.shift);
                if let Some(motion) = self.text_motion.read(cx).selected_value() {
                    text.motion = *motion;
                }
            }
            PatternRef::Picture(picture) => {
                picture.file = self.file.read(cx).value().to_string();
                picture.shift = shift(picture.shift);
                if let Some(motion) = self.picture_motion.read(cx).selected_value() {
                    picture.motion = *motion;
                }
            }
            PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => {}
        }
        new
    }

    /// The groups of fields for the pattern.
    pub fn groups(&self, pattern: &PatternRef, cx: &mut Context<MatrixEditor>) -> Vec<Div> {
        let own = match pattern {
            PatternRef::Text(_) => {
                let text = Input::new(&self.text).aria_label("Text");
                let font = tool("font", QlcIcon::Font, "Choose the font", true)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_font(window, cx)));
                let motion = Select::new(&self.text_motion).accessibility_label("Animation style");
                group("Animated Text").child(beside("text", text, font)).child(line(
                    "Animation".into(),
                    motion,
                    cx,
                ))
            }
            PatternRef::Picture(_) => {
                let file = Input::new(&self.file).aria_label("File");
                let open = tool("open-picture", QlcIcon::Open, "Select image", true)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx)));
                let motion =
                    Select::new(&self.picture_motion).accessibility_label("Animation style");
                group("Image").child(beside("picture", file, open)).child(line(
                    "Animation".into(),
                    motion,
                    cx,
                ))
            }
            PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => return Vec::new(),
        };
        let offset = |name: &'static str, input| {
            line(name.into(), NumberInput::new(input).accessibility_label(name), cx)
        };
        let [x, y] = &self.shift;
        vec![
            own,
            group("Offset").child(v_flex().gap_2().child(offset("X", x)).child(offset("Y", y))),
        ]
    }
}

/// A field with a button behind it.
fn beside(id: &'static str, field: Input, button: impl IntoElement) -> Div {
    let field = div().id(id).test_support().flex_1().min_w_0().child(field);
    h_flex().gap_1().child(field).child(button)
}

impl MatrixEditor {
    fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_typed(cx);
        let Some(PatternRef::Text(text)) = self.matrix().map(|matrix| &matrix.pattern) else {
            return;
        };
        let now = QtFont::read(&text.font).unwrap_or_default();
        // Without a font, it is the one of the system, which has no name here.
        let before = (!text.font.is_empty()).then(|| now.clone());
        let this = cx.weak_entity();
        pick_font("Choose the font", now, window, cx, move |font, cx| {
            if before.as_ref() == Some(&font) {
                return;
            }
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.change("Change the font", cx, |_, matrix| {
                    if let PatternRef::Text(text) = &mut matrix.pattern {
                        text.font = font.write();
                    }
                });
            });
        });
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file("Select image", window, cx, |this, path, _, cx| {
            let file = for_project(&path, this.session.read(cx).now().folder.as_deref());
            this.change("Change the picture", cx, |_, matrix| {
                if let PatternRef::Picture(picture) = &mut matrix.pattern {
                    picture.file = file;
                }
            });
        });
    }
}
