//! The page with all topics of the tour: what is searched, and how it looked in QLC+ 4 and looks now.

use std::ops::Range;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::TabBar;

use super::pictures::{Age, picture_of};
use super::topics::Part;
use super::*;
use crate::functions::inspector::is_wider;
use crate::shared::panel::panel;
use crate::shared::tree::{fits, search_field};

/// From here on, the text is beside the pictures and not above them.
const WIDE: Rems = rems(77.5);
const TEXT_BESIDE: Rems = rems(20.0);
const TEXT_ABOVE: Rems = rems(8.75);
/// Wider ones would be blurred.
const WIDEST_PICTURE: Rems = rems(45.0);
/// Of what is only new.
const WIDEST_ALONE: Rems = rems(28.0);
const SHAPE: f32 = 960.0 / 600.0;
/// Between the parts of a row, and around them.
const GAP: Rems = rems(1.0);
/// Above and below a row, for the line of the focus.
const EDGE: Rems = rems(0.25);
const CONTEXT_OF_TOPICS: &str = "Topics";

actions!(topics, [Next, Previous]);

pub(in crate::app) fn bindings() -> Vec<KeyBinding> {
    let typing = format!("{CONTEXT_OF_TOPICS} > Input");
    let place = Some(typing.as_str());
    vec![KeyBinding::new("down", Next, place), KeyBinding::new("up", Previous, place)]
}

pub(in crate::app) struct Overview {
    app: WeakEntity<App>,
    search: Entity<InputState>,
    /// All if there is none.
    part: Option<Part>,
    found: Rc<[Stop]>,
    /// The row that the keys are for.
    chosen: usize,
    scroll: UniformListScrollHandle,
}

/// The sizes of a row in this window.
#[derive(Clone, Copy)]
struct Measures {
    is_wide: bool,
    /// QLC+ 4 has some of them.
    has_old: bool,
    picture: Size<Pixels>,
    row: Pixels,
}

impl Measures {
    fn of(found: &[Stop], window: &Window, cx: &gpui_kit::App) -> Self {
        let rem = window.rem_size();
        let gap = GAP.to_pixels(rem);
        let has_old = found.iter().any(|stop| picture_of(stop.topic().id, Age::Old).is_some());
        let is_wide = !has_old || is_wider(WIDE, window);
        let page = window.viewport_size().width - sizes(cx).page_gap.to_pixels(rem) * 2.0;
        // Of the list and of the row.
        let room = page - gap * 4.0;
        let (beside, above) = match is_wide {
            true => (TEXT_BESIDE.to_pixels(rem) + gap, px(0.0)),
            false => (px(0.0), TEXT_ABOVE.to_pixels(rem) + gap),
        };
        let (width, widest) = match has_old {
            true => ((room - beside - gap) / 2.0, WIDEST_PICTURE),
            false => (room - beside, WIDEST_ALONE),
        };
        let width = width.min(widest.to_pixels(rem)).floor();
        let picture = size(width, (width / SHAPE).floor());
        let around = (gap + EDGE.to_pixels(rem)) * 2.0;
        Self { is_wide, has_old, picture, row: picture.height + above + around }
    }
}

/// Those that are called so come first.
fn found(search: &str, part: Option<Part>) -> Rc<[Stop]> {
    let parts = Part::ALL.into_iter().filter(|it| part.is_none_or(|part| part == *it));
    let all =
        parts.flat_map(|part| (0..part.topics().len()).map(move |index| Stop { part, index }));
    let fitting = all.filter(|stop| {
        let topic = stop.topic();
        let texts = [topic.title, topic.note, topic.text];
        let texts = texts.iter().chain(topic.words()).copied().map(translate);
        fits(&texts.collect::<Vec<_>>().join(" "), search)
    });
    let mut found: Vec<_> = fitting.collect();
    found.sort_by_key(|stop| !fits(translate(stop.topic().title), search));
    found.into()
}

impl Overview {
    pub fn new(app: WeakEntity<App>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hint = tr!("Search what you know from QLC+");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.list(cx),
            InputEvent::PressEnter { .. } => {
                if let Some(stop) = this.found.get(this.chosen) {
                    this.go_to(*stop, window, cx);
                }
            }
            _ => {}
        })
        .detach();
        let scroll = UniformListScrollHandle::new();
        Self { app, search, part: None, found: found("", None), chosen: 0, scroll }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.focus(window, cx));
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        self.found = found(&self.search.read(cx).value(), self.part);
        self.choose(0, cx);
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        self.chosen = row;
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn show_part(
        &mut self,
        part: Option<Part>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.part = part;
        self.list(cx);
        self.focus(window, cx);
    }

    fn go_to(&self, stop: Stop, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        window.defer(cx, move |window, cx| {
            _ = app.update(cx, |app, cx| app.go_to(stop, window, cx));
        });
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let app = self.app.clone();
        let close = Button::new("close-topics")
            .ghost()
            .icon(IconName::X)
            .tooltip(tr!("Close"))
            .accessibility_label(tr!("Close"))
            .on_click(move |_, window, cx| {
                _ = app.update(cx, |app, cx| app.end_tour(window, cx));
            });
        let start = Button::new("start-tour")
            .icon(IconName::Play)
            .label(tr!("Start the tour"))
            .on_click(cx.listener(|this, _, window, cx| this.go_to(Stop::FIRST, window, cx)));
        let title = div().flex_1().min_w_0().truncate().text_lg().font_semibold();
        let search = div().id("find-topic").test_support().flex_1().min_w_0();
        let names = std::iter::once(tr!("All"));
        let names = names.chain(Part::ALL.map(|part| translate(part.title())));
        let chosen = Part::ALL.iter().position(|part| Some(*part) == self.part);
        let parts = TabBar::new("topic-parts")
            .segmented()
            .selected_index(chosen.map_or(0, |index| index + 1))
            .children(names)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                this.show_part(index.checked_sub(1).map(|index| Part::ALL[index]), window, cx);
            }));
        v_flex()
            .w_full()
            .px_4()
            .py_3()
            .gap_3()
            .child(h_flex().gap_3().child(title.child(translate(TOUR))).child(start).child(close))
            .child(
                h_flex()
                    .gap_3()
                    .child(search.child(search_field(&self.search).aria_label(tr!("Search"))))
                    .child(div().flex_shrink_0().child(parts)),
            )
    }

    /// What the two columns of pictures are.
    fn columns(measures: Measures, cx: &gpui_kit::App) -> impl IntoElement + use<> {
        let name = |name: &'static str| div().w(measures.picture.width).child(name);
        h_flex()
            .flex_shrink_0()
            .w_full()
            .px(GAP * 2.0)
            .pt_3()
            .gap(GAP)
            .text_xs()
            .text_color(colours(cx).ink_muted)
            .when(measures.is_wide, |row| row.child(div().flex_1().min_w(TEXT_BESIDE)))
            .when(measures.has_old, |row| row.child(name("QLC+ 4")))
            .child(name(tr!("the tour" => "Now")))
    }

    fn picture(name: Option<&'static str>, size: Size<Pixels>, cx: &gpui_kit::App) -> Div {
        let look = colours(cx);
        let frame = div()
            .flex_shrink_0()
            .w(size.width)
            .h(size.height)
            .overflow_hidden()
            .rounded(sizes(cx).radius_sm)
            .border_1()
            .border_color(look.line);
        match name {
            Some(name) => frame.child(
                img(name).size_full().rounded(sizes(cx).radius_sm).object_fit(ObjectFit::Cover),
            ),
            None => frame
                .flex()
                .items_center()
                .justify_center()
                .text_color(look.ink_muted)
                .font_normal()
                .child(tr!("Not in QLC+ 4")),
        }
    }

    /// Says so if the filter hides what is searched.
    fn nothing(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let part = self.part.filter(|_| !found(&self.search.read(cx).value(), None).is_empty());
        let text = match part {
            Some(part) => tr!("Nothing found under “{part}”", part = translate(part.title())),
            None => tr!("Nothing found").to_owned(),
        };
        let all = part.map(|_| {
            Button::new("search-all-topics")
                .small()
                .label(tr!("Search in all topics"))
                .on_click(cx.listener(|this, _, window, cx| this.show_part(None, window, cx)))
        });
        h_flex().p_4().gap_3().text_sm().text_color(colours(cx).ink_muted).child(text).children(all)
    }

    fn row(&self, index: usize, measures: Measures, cx: &mut Context<Self>) -> AnyElement {
        let look = *colours(cx);
        let stop = self.found[index];
        let topic = stop.topic();
        let line = |text: SharedString| div().w_full().whitespace_normal().child(text);
        let note = translate(topic.note);
        let note = match stop.part {
            Part::Changed => tr!("In QLC+ 4: {note}", note).into(),
            _ => note.into(),
        };
        let text = (!topic.text.is_empty()).then(|| line(translate(topic.text).into()));
        let told = v_flex()
            .text_left()
            .font_normal()
            .overflow_hidden()
            .gap_1()
            .children(self.part.is_none().then(|| {
                line(translate(stop.part.title()).into()).text_xs().text_color(look.ink_muted)
            }))
            .child(line(translate(topic.title).into()).text_base().font_semibold())
            .child(line(note).text_color(look.ink_muted))
            .children(text);
        let pictures = h_flex().flex_shrink_0().gap(GAP).children(
            [Age::Old, Age::New]
                .into_iter()
                .filter(|age| measures.has_old || matches!(age, Age::New))
                .map(|age| Self::picture(picture_of(topic.id, age), measures.picture, cx)),
        );
        let content = match measures.is_wide {
            true => h_flex()
                .items_start()
                .child(told.flex_1().min_w(TEXT_BESIDE).h(measures.picture.height)),
            false => v_flex().child(told.w_full().h(TEXT_ABOVE)),
        };
        let button = Button::new(topic.id)
            .ghost()
            .size_full()
            .p(GAP)
            .when(index == self.chosen, |row| row.bg(look.hover))
            .accessibility_label(translate(topic.title))
            .child(content.size_full().gap(GAP).child(pictures))
            .on_click(cx.listener(move |this, _, window, cx| this.go_to(stop, window, cx)));
        div().w_full().h(measures.row).px(GAP).py(EDGE).child(button).into_any_element()
    }
}

impl Render for Overview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let measures = Measures::of(&self.found, window, cx);
        let draw = cx.processor(move |this, range: Range<usize>, _, cx| {
            range.map(|index| this.row(index, measures, cx)).collect()
        });
        let list = match self.found.is_empty() {
            true => div().child(self.nothing(cx)).into_any_element(),
            false => v_flex()
                .size_full()
                .child(Self::columns(measures, cx))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        // They are large, so they go with the page.
                        .image_cache(retain_all("tour-pictures"))
                        .child(
                            uniform_list("topic-list", self.found.len(), draw)
                                .track_scroll(&self.scroll)
                                .size_full(),
                        )
                        .vertical_scrollbar(&self.scroll),
                )
                .into_any_element(),
        };
        v_flex()
            .key_context(CONTEXT_OF_TOPICS)
            .on_action(cx.listener(|this, _: &Next, _, cx| {
                this.choose((this.chosen + 1).min(this.found.len().saturating_sub(1)), cx);
            }))
            .on_action(cx.listener(|this, _: &Previous, _, cx| {
                this.choose(this.chosen.saturating_sub(1), cx);
            }))
            .size_full()
            .gap(sizes(cx).page_gap)
            .child(panel(self.head(cx), cx).h_auto().flex_shrink_0())
            .child(div().flex_1().min_h_0().child(panel(list, cx)))
    }
}
