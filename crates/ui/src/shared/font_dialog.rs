//! The window that chooses a font.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{IndexPath, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_language::tr;

use crate::shared::dialog::ask;
use crate::shared::font::QtFont;
use crate::shared::number_field::NumberField;
use crate::theme::colours;

const WIDTH: Pixels = px(420.0);
/// The one of Qt.
const SAMPLE: &str = "AaBbYyZz";
/// In pixels.
const LARGEST_SAMPLE: f32 = 48.0;
const LABEL: Rems = rems(10.0);

struct FontChoice {
    font: QtFont,
    family: Entity<SelectState<SearchableVec<SharedString>>>,
    size: Entity<NumberField>,
    _changed: [Subscription; 2],
}

impl FontChoice {
    fn new(font: QtFont, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut families = cx.text_system().all_font_names();
        // This computer may not have it, but another one may.
        families.push(font.family.clone());
        families.retain(|family| !family.starts_with('.'));
        families.sort_unstable();
        families.dedup();
        let row = families.iter().position(|family| *family == font.family);
        let families: Vec<_> = families.into_iter().map(SharedString::from).collect();
        let family = cx.new(|cx| {
            let row = row.map(|row| IndexPath::default().row(row));
            SelectState::new(SearchableVec::new(families), row, window, cx).searchable(true)
        });
        let size = cx.new(|cx| {
            NumberField::new("Size", tr!("Size"), font.points(), 1..=200, window, cx)
                .aligned_to(LABEL)
        });
        let changed = [
            cx.observe(&family, |_, _, cx| cx.notify()),
            cx.observe(&size, |_, _, cx| cx.notify()),
        ];
        Self { font, family, size, _changed: changed }
    }

    fn chosen(&self, cx: &App) -> QtFont {
        let mut font = self.font.clone();
        if let Some(family) = self.family.read(cx).selected_value() {
            font.family = family.to_string();
        }
        font.set_points(self.size.read(cx).value(cx));
        font
    }
}

impl Render for FontChoice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tick = |name: &'static str, on: bool, set: fn(&mut QtFont, bool)| {
            Checkbox::new(name).label(name).checked(on).on_change(cx.listener(
                move |this, on, _, cx| {
                    set(&mut this.font, *on);
                    cx.notify();
                },
            ))
        };
        let select = Select::new(&self.family)
            .search_placeholder(tr!("Search"))
            .accessibility_label(tr!("Font"));
        let font = self.chosen(cx);
        let sample = div()
            .h_16()
            .overflow_hidden()
            .font_family(font.family.clone())
            .text_size(px(font.size.min(LARGEST_SAMPLE)))
            .font_weight(FontWeight(font.weight))
            .when(font.italic, |sample| sample.italic())
            .when(font.underline, |sample| sample.underline())
            .child(SAMPLE);
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .w(LABEL)
                            .text_sm()
                            .text_color(colours(cx).ink_muted)
                            .child(tr!("Font")),
                    )
                    .child(div().id("family").test_support().flex_1().child(select)),
            )
            .child(self.size.clone())
            .child(
                h_flex()
                    .gap_4()
                    .child(tick(tr!("Bold"), font.is_bold(), QtFont::set_bold))
                    .child(tick(tr!("Italic"), font.italic, |font, on| font.italic = on))
                    .child(tick(tr!("Underline"), font.underline, |font, on| font.underline = on)),
            )
            .child(sample)
    }
}

/// Starts with the font `now`. `then` gets the chosen one, which can be the same.
pub fn pick_font(
    title: impl Into<SharedString>,
    now: QtFont,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(QtFont, &mut App) + 'static,
) {
    let form = cx.new(|cx| FontChoice::new(now, window, cx));
    let choice = form.clone();
    ask(title, form, tr!("OK"), WIDTH, window, cx, move |_, cx| {
        then(choice.read(cx).chosen(cx), cx);
        true
    });
}
