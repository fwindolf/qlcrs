//! The tour of the modern look, for somebody who knows QLC+ 4: a page that lists what has changed, where things are
//! and what is new, and a card that points at each of them in the window. The window works as usual meanwhile.

#[cfg(test)]
mod tests;
mod topics;

use gpui_kit::base::POPUP_PRIORITY;

use self::topics::{Part, Place as At, Topic};
use super::*;
use crate::functions::Example;
use crate::functions::inspector::has_inspector;
use crate::settings::change;
use crate::shared::panel::panel;
use crate::shared::spot::{Spot, look_for, take_found};

pub(super) const TOUR: &str = text!("Tour of the modern look");

const CARD: Rems = rems(21.0);
/// Between the card and what it is about, and the edge of the window.
const GAP: Pixels = px(12.0);
/// Between the line around a place and the place.
const AROUND: Pixels = px(3.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stop {
    part: Part,
    index: usize,
}

impl Stop {
    const FIRST: Self = Self { part: Part::Changed, index: 0 };

    fn topic(self) -> &'static Topic {
        &self.part.topics()[self.index]
    }

    /// The list of places is for looking things up, so nobody is led through it.
    fn next(self) -> Option<Self> {
        let Self { part, index } = self;
        match part {
            Part::Moved => None,
            _ if index + 1 < part.topics().len() => Some(Self { part, index: index + 1 }),
            Part::Changed => Some(Self { part: Part::Added, index: 0 }),
            Part::Added => None,
        }
    }

    fn previous(self) -> Option<Self> {
        let Self { part, index } = self;
        match (part, index) {
            (Part::Moved, _) => None,
            (_, 1..) => Some(Self { part, index: index - 1 }),
            (Part::Added, 0) => {
                Some(Self { part: Part::Changed, index: Part::Changed.topics().len() - 1 })
            }
            (Part::Changed, 0) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tour {
    /// Asks whether the user wants it, and shows where it is later.
    Offer,
    /// The page with all topics.
    List,
    At(Stop, Example),
}

/// Where the card goes if there is room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Below,
    Left,
    Right,
}

/// Beside the target, or in its corner if it takes the whole room.
fn beside(
    target: Bounds<Pixels>,
    card: Size<Pixels>,
    room: Bounds<Pixels>,
    side: Side,
) -> Point<Pixels> {
    let last = room.bottom_right() - point(card.width, card.height);
    let within = |at: Point<Pixels>| at.min(&last).max(&room.origin);
    let below = point(target.left(), target.bottom() + GAP);
    let above = point(target.left(), target.top() - GAP - card.height);
    let right = point(target.right() + GAP, target.top());
    let left = point(target.left() - GAP - card.width, target.top());
    let in_order = match side {
        Side::Below => [below, above, right, left],
        Side::Left => [left, right, below, above],
        Side::Right => [right, left, below, above],
    };
    let is_free = |at: &Point<Pixels>| !Bounds::new(*at, card).intersects(&target);
    let corner =
        || target.intersect(&room).bottom_right() - point(card.width + GAP, card.height + GAP);
    in_order.into_iter().map(within).find(is_free).unwrap_or_else(|| within(corner()))
}

impl App {
    /// Once, when somebody comes to the modern look for the first time.
    pub fn offer_tour(&mut self, cx: &mut Context<Self>) {
        if theme::skin(cx) == Skin::Modern && !settings(cx).knows_tour && self.tour.is_none() {
            self.tour = Some(Tour::Offer);
            look_for(Some(Spot::Project), cx);
            cx.notify();
        }
    }

    pub(super) fn tour_tool(&self, cx: &mut Context<Self>) -> Button {
        let sign = Icon::new(IconName::Map).size(sizes(cx).sign).text_color(colours(cx).ink_muted);
        Button::new("tour")
            .ghost()
            .accessibility_label(translate(TOUR))
            .disabled(!self.can_lead(cx))
            .child(sign)
            .on_click(cx.listener(|this, _, window, cx| this.list_topics(window, cx)))
    }

    fn list_topics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.finish_typing(cx);
        self.close_settings(cx);
        change(cx, |settings| settings.knows_tour = true);
        look_for(None, cx);
        self.tour = Some(Tour::List);
        self.tour_focus.focus(window, cx);
        cx.notify();
    }

    fn end_tour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_tour(cx);
        self.focus_page(window, cx);
    }

    fn forget_tour(&mut self, cx: &mut Context<Self>) {
        change(cx, |settings| settings.knows_tour = true);
        look_for(None, cx);
        self.tour = None;
        cx.notify();
    }

    /// The page with all topics is in place of the others.
    pub(super) fn close_topics(&mut self, cx: &mut Context<Self>) {
        if self.tour == Some(Tour::List) {
            self.forget_tour(cx);
        }
    }

    pub(super) fn shows_topics(&self, cx: &gpui_kit::App) -> bool {
        self.tour == Some(Tour::List) && self.can_lead(cx)
    }

    /// Not during the show, where it could cover a control or leave the console.
    fn can_lead(&self, cx: &gpui_kit::App) -> bool {
        theme::skin(cx) == Skin::Modern && !self.session.read(cx).now().live.operating
    }

    fn go_to(&mut self, stop: Stop, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_lead(cx) {
            return;
        }
        let place = stop.topic().place;
        self.close_topics(cx);
        self.is_menu_open = matches!(place, At::Menu(_));
        match place {
            At::Settings(chapter) if has_inspector(window, cx) => {
                self.show_settings(chapter, window, cx);
            }
            At::Settings(_) | At::Bar(_) | At::Menu(_) => self.close_settings(cx),
            _ => {}
        }
        let page = place.page().filter(|page| !self.is_detached(*page));
        // The user did not ask for what is open there, so it does not go on stage.
        let is_led = page.is_some_and(|page| page != self.page);
        if is_led {
            self.functions.update(cx, |functions, cx| functions.go_blind(cx));
            self.shows.update(cx, |shows, cx| shows.go_blind(cx));
        }
        if let Some(page) = page {
            self.show_page(page, window, cx);
        }
        let example = match place.example().filter(|_| page.is_some()) {
            Some((fits, _)) => {
                let functions = self.functions.clone();
                match functions.update(cx, |it, cx| it.show_example(fits, window, cx)) {
                    Example::WasOpen if is_led => Example::Opened,
                    example => example,
                }
            }
            None => Example::WasOpen,
        };
        if matches!(place, At::Scene(Spot::SceneFixtures)) {
            self.functions.update(cx, |functions, cx| functions.show_tiles(cx));
        }
        self.tour = Some(Tour::At(stop, example));
        look_for(Some(place.spot()), cx);
        self.tour_focus.focus(window, cx);
        cx.notify();
    }

    /// Also for the menu that the tour has opened, which takes the focus.
    pub(super) fn tour_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tour::At(stop, _)) = self.tour else { return };
        if event.keystroke.modifiers.modified() || !self.can_lead(cx) {
            return;
        }
        let next = match &event.keystroke.key[..] {
            "escape" => return self.end_tour(window, cx),
            "right" => stop.next(),
            "left" => stop.previous(),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(next) = next {
            self.go_to(next, window, cx);
        }
    }

    /// In front of the page, and behind menus and dialogs. But the line around a place in a menu is in front of it.
    pub(super) fn tour_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tour = self.tour.filter(|tour| *tour != Tour::List)?;
        if !self.can_lead(cx) {
            return None;
        }
        let app = cx.entity();
        let (side, priority) = match tour {
            Tour::At(stop, _) => match stop.topic().place {
                At::Menu(_) => (Side::Right, POPUP_PRIORITY + 1),
                At::Steps(_) => (Side::Left, POPUP_PRIORITY - 1),
                _ => (Side::Below, POPUP_PRIORITY - 1),
            },
            _ => (Side::Below, POPUP_PRIORITY - 1),
        };
        let (ring, radius) = (colours(cx).edit_ink, sizes(cx).radius_page);
        let bar = sizes(cx).bar;
        let layer = canvas(
            move |_, window, cx| {
                let rem = window.rem_size();
                let found = take_found(window, cx);
                let card = app.update(cx, |this, cx| this.card(tour, found.is_some(), window, cx));
                let mut card = card.into_any_element();
                let size = card.layout_as_root(AvailableSpace::min_size(), window, cx);
                let whole = Bounds::new(Point::default(), window.viewport_size());
                // Stop all and Blackout are never covered.
                let top = bar.to_pixels(rem);
                let room = Bounds::from_corners(
                    point(GAP, top + GAP),
                    whole.bottom_right() - point(GAP, GAP),
                );
                let at = match found {
                    Some(target) => beside(target, size, room, side),
                    None => room.center() - point(size.width / 2.0, size.height / 2.0),
                };
                card.prepaint_at(at, window, cx);
                let around =
                    found.map(|it| it.dilate(AROUND).intersect(&whole.dilate(-AROUND / 3.0)));
                (around, card)
            },
            move |_, (around, mut card), window, cx| {
                if let Some(around) = around {
                    let corners = radius.to_pixels(window.rem_size());
                    window.paint_quad(
                        outline(around, ring, BorderStyle::Solid)
                            .corner_radii(corners)
                            .border_widths(px(2.0)),
                    );
                }
                card.paint(window, cx);
            },
        );
        Some(deferred(layer.absolute().size_full()).with_priority(priority))
    }

    fn card(
        &self,
        tour: Tour,
        is_found: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let look = colours(cx);
        let (title, caption) = match tour {
            Tour::At(stop, _) => {
                let (number, all) = (stop.index + 1, stop.part.topics().len());
                let part = translate(stop.part.title());
                let caption = match stop.part {
                    Part::Moved => part.to_owned(),
                    _ => tr!("{part}, {number} of {all}", part, number, all),
                };
                (translate(stop.topic().title), caption)
            }
            _ => (tr!("You know QLC+?"), translate(TOUR).to_owned()),
        };
        let close = Button::new("end-tour")
            .ghost()
            .small()
            .icon(IconName::X)
            .mr(rems(-0.375))
            .tooltip(tr!("Close"))
            .accessibility_label(tr!("Close"))
            .on_click(cx.listener(|this, _, window, cx| this.end_tour(window, cx)));
        let head = h_flex()
            .justify_between()
            .child(div().text_xs().text_color(look.ink_muted).child(caption))
            .child(close);
        v_flex()
            .id("tour-card")
            .test_support()
            .role(Role::Group)
            .aria_label(title)
            .occlude()
            .track_focus(&self.tour_focus)
            .on_key_down(cx.listener(Self::tour_key))
            .w(CARD)
            .p_4()
            .gap_3()
            .rounded(sizes(cx).radius_page)
            .bg(look.raised)
            .border_1()
            .border_color(look.line)
            .shadow_lg()
            .text_sm()
            .child(v_flex().gap_1().child(head).child(div().text_base().font_semibold().child(title)))
            .map(|card| match tour {
                Tour::At(stop, example) => card
                    .children(self.told(stop, example, cx))
                    .children(
                        (!is_found).then(|| self.why_not_there(stop, example, window, cx)),
                    )
                    .child(Self::steps(stop, cx)),
                _ => card
                    .child(tr!(
                        "See what has changed in the modern look and why, where you find things, and what is new. Later, \
                         the tour is in this menu."
                    ))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("decline-tour").ghost().label(tr!("Not now")).on_click(
                                cx.listener(|this, _, window, cx| this.end_tour(window, cx)),
                            ))
                            .child(Button::new("take-tour").primary().label(tr!("Show me")).on_click(
                                cx.listener(|this, _, window, cx| this.list_topics(window, cx)),
                            )),
                    ),
            })
    }

    fn told(&self, stop: Stop, example: Example, cx: &gpui_kit::App) -> Vec<AnyElement> {
        let look = colours(cx);
        let topic = stop.topic();
        let muted = |text: SharedString| div().text_color(look.ink_muted).child(text);
        let text =
            (!topic.text.is_empty()).then(|| div().child(translate(topic.text)).into_any_element());
        let blind =
            (example == Example::Opened && matches!(topic.place, At::Scene(_))).then(|| {
                muted(tr!("The tour shows this scene with “Blind”, so it is not on stage.").into())
                    .into_any_element()
            });
        let note = translate(topic.note);
        let note = match stop.part {
            Part::Changed => v_flex()
                .pl_3()
                .border_l_2()
                .border_color(look.line)
                .child(muted(tr!("In QLC+ 4").into()).text_xs())
                .child(muted(note.into()))
                .into_any_element(),
            Part::Moved => div().child(note).into_any_element(),
            Part::Added => return [text, blind].into_iter().flatten().collect(),
        };
        let parts = match stop.part {
            Part::Changed => [text, Some(note), blind],
            Part::Moved | Part::Added => [Some(note), text, blind],
        };
        parts.into_iter().flatten().collect()
    }

    /// Instead of the line around it.
    fn why_not_there(
        &self,
        stop: Stop,
        example: Example,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let place = stop.topic().place;
        let why = if place.needs_room() && !has_inspector(window, cx) {
            Some(tr!("This looks different in a narrow window. Make it wider to see it."))
        } else if place.page().is_some() && self.is_waiting_for_show(cx) {
            Some(tr!("Open a show to see this."))
        } else if place.page().is_some_and(|page| self.is_detached(page)) {
            Some(tr!("This area is in a window of its own."))
        } else {
            place.example().filter(|_| example == Example::Missing).map(|(_, why)| translate(why))
        };
        match why {
            Some(why) => h_flex()
                .id("why-not-there")
                .test_support()
                .w_full()
                .gap_2()
                .items_start()
                .child(Icon::new(IconName::TriangleAlert).small().mt(px(4.0)))
                .child(div().flex_1().min_w_0().whitespace_normal().child(why))
                .into_any_element(),
            // The user went elsewhere.
            None => h_flex()
                .child(
                    Button::new("show-topic")
                        .outline()
                        .small()
                        .border_color(colours(cx).control_line)
                        .label(tr!("Show me"))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.go_to(stop, window, cx)),
                        ),
                )
                .into_any_element(),
        }
    }

    fn steps(stop: Stop, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let to =
            |id: &'static str, name: &'static str, stop: Option<Stop>, cx: &mut Context<Self>| {
                Button::new(id).label(name).disabled(stop.is_none()).on_click(cx.listener(
                    move |this, _, window, cx| {
                        if let Some(stop) = stop {
                            this.go_to(stop, window, cx);
                        }
                    },
                ))
            };
        let all = Button::new("all-topics")
            .ghost()
            .label(tr!("All topics"))
            .on_click(cx.listener(|this, _, window, cx| this.list_topics(window, cx)));
        let row = h_flex().gap_2().child(all.ml(rems(-0.65))).child(div().flex_1());
        if stop.part == Part::Moved {
            return row;
        }
        let next = match stop.next() {
            None => Button::new("finish-tour")
                .label(tr!("Done"))
                .on_click(cx.listener(|this, _, window, cx| this.end_tour(window, cx))),
            next => to("next-topic", tr!("the tour" => "Next"), next, cx),
        };
        row.child(to("previous-topic", tr!("the tour" => "Back"), stop.previous(), cx).ghost())
            .child(next.primary())
    }

    /// The page with all topics, in three lists.
    pub(super) fn topics(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let close = Button::new("close-topics")
            .ghost()
            .icon(IconName::X)
            .tooltip(tr!("Close"))
            .accessibility_label(tr!("Close"))
            .on_click(cx.listener(|this, _, window, cx| this.end_tour(window, cx)));
        let start = Button::new("start-tour")
            .primary()
            .icon(IconName::Play)
            .label(tr!("Start the tour"))
            .on_click(cx.listener(|this, _, window, cx| this.go_to(Stop::FIRST, window, cx)));
        let head = h_flex()
            .w_full()
            .px_4()
            .py_3()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_lg()
                    .font_semibold()
                    .child(translate(TOUR)),
            )
            .child(start)
            .child(close);
        let gap = sizes(cx).page_gap;
        v_flex()
            .id("topics")
            .test_support()
            .track_focus(&self.tour_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    this.end_tour(window, cx);
                }
            }))
            .size_full()
            .gap(gap)
            .child(panel(head, cx).h_auto().flex_shrink_0())
            .child(h_flex().flex_1().min_h_0().items_stretch().gap(gap).children(
                Part::ALL.map(|part| panel(Self::list_of(part, cx), cx).flex_1().min_w_0()),
            ))
    }

    fn list_of(part: Part, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = *colours(cx);
        let title = translate(part.title());
        let rows = part.topics().iter().enumerate().map(|(index, topic)| {
            let line = |text: SharedString| div().w_full().whitespace_normal().child(text);
            let note = translate(topic.note);
            let note = match part {
                Part::Changed => tr!("In QLC+ 4: {note}", note).into(),
                _ => note.into(),
            };
            Button::new(topic.id)
                .ghost()
                .w_full()
                .h_auto()
                .justify_start()
                .px_2()
                .py_2()
                .accessibility_label(translate(topic.title))
                .child(
                    v_flex()
                        .w_full()
                        .text_left()
                        .child(line(translate(topic.title).into()).font_medium())
                        .child(line(note).font_normal().text_color(look.ink_muted)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.go_to(Stop { part, index }, window, cx);
                }))
        });
        v_flex()
            .size_full()
            .child(div().flex_shrink_0().px_4().pt_3().pb_1().font_semibold().child(title))
            .child(
                v_flex()
                    .id(part.title())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .children(rows),
            )
    }
}
