//! Small pictures of the console that nobody can operate: of how it is, and of how it would be after a change.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qlcrs_core::{Area, Frame, Show, Widget, WidgetId, WidgetKind};
use qlcrs_language::tr;

use super::widgets::{
    Around, OFF, button_look, caption_within, face_above, header_look, is_page, place, rim,
    size_of, with_font,
};
use crate::shared::dialog::show;
use crate::shared::scaled::{scaled, unit};
use crate::theme::{colours, sizes};

/// Around what stands out, so that it is seen at any size.
const OUTLINE: Pixels = px(3.0);
/// The positions in a project leave this much for the header of a frame, in pixels.
const HEADER: f32 = 40.0;
/// No picture is larger than the console itself.
const LARGEST: f32 = 1.0;
/// Left free around what is shown, in pixels of the console: enough to recognize the place.
const MARGIN: i32 = 60;
/// The same where the console ends.
const EDGE: i32 = 8;
/// In rems: what is around the pictures in a dialog, with its title and buttons, and between them.
const AROUND: Size<f32> = size(7.0, 14.0);
const GAP: f32 = 1.0;
const TITLE: f32 = 2.0;
/// A list of choices beside them, in rems, and the most of the window that it takes.
const CHOICES: f32 = 18.0;
const MOST_CHOICES: f32 = 0.25;
/// How wide a dialog with pictures is: all but this.
const BESIDE: f32 = 4.0;

/// How a widget stands out. All others are pale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    One,
    Other,
}

pub type Marks = BTreeMap<WidgetId, Mark>;

/// Which pages are open in a picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Opened {
    /// The page of the console, in a project of QLC+ 5.
    page: Option<WidgetId>,
    frames: BTreeMap<WidgetId, u16>,
}

impl Opened {
    /// What has to be open to see a widget.
    fn to_see(show: &Show, id: WidgetId) -> Self {
        let mut opened = Self::default();
        let mut inner = show.console.get(&id);
        while let Some((id, frame)) =
            inner.and_then(|widget| widget.parent).and_then(|id| Some((id, show.console.get(&id)?)))
        {
            let page = inner.map_or(0, |widget| widget.page);
            if is_page(frame) {
                opened.page = Some(id);
            } else if frame.frame().is_some_and(|frame| frame.pages.is_some()) {
                opened.frames.insert(id, page);
            }
            inner = Some(frame);
        }
        opened
    }

    fn take_in(&mut self, other: &Self) -> bool {
        let is_same_page = self.page.is_none() || other.page.is_none() || self.page == other.page;
        let fits = is_same_page
            && other
                .frames
                .iter()
                .all(|(id, page)| self.frames.get(id).is_none_or(|it| it == page));
        if fits {
            self.page = self.page.or(other.page);
            self.frames.extend(&other.frames);
        }
        fits
    }

    /// As few pictures as show all these widgets.
    fn for_all<'a>(widgets: impl IntoIterator<Item = (&'a Show, WidgetId)>) -> Vec<Self> {
        let mut all = Vec::<Self>::new();
        for needed in widgets.into_iter().map(|(show, id)| Self::to_see(show, id)) {
            if !all.iter_mut().any(|opened| opened.take_in(&needed)) {
                all.push(needed);
            }
        }
        all
    }
}

struct Picture<'a> {
    show: &'a Show,
    opened: &'a Opened,
    marks: &'a Marks,
    zoom: f32,
}

/// From its left and top edge to its right and bottom one, in pixels of the console.
#[derive(Clone, Copy)]
struct Extent {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Extent {
    fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn of((x, y): (i32, i32), (width, height): (u32, u32), margin: i32) -> Self {
        Self {
            left: x.saturating_sub(margin),
            top: y.saturating_sub(margin),
            right: x.saturating_add_unsigned(width).saturating_add(margin),
            bottom: y.saturating_add_unsigned(height).saturating_add(margin),
        }
    }

    /// What both have in common.
    fn within(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn size(self) -> Size<f32> {
        let length = |from: i32, to: i32| to.saturating_sub(from).max(1) as f32;
        size(length(self.left, self.right), length(self.top, self.bottom))
    }

    /// Takes in more around it while there is room for that.
    fn grown(self, room: Size<Pixels>, zoom: f32) -> Self {
        let size = self.size();
        let more = |room: Pixels, length: f32| ((room / px(zoom) - length) / 2.0).max(0.0) as i32;
        let (x, y) = (more(room.width, size.width), more(room.height, size.height));
        Self {
            left: self.left.saturating_sub(x),
            top: self.top.saturating_sub(y),
            right: self.right.saturating_add(x),
            bottom: self.bottom.saturating_add(y),
        }
    }

    /// How much smaller it has to be drawn to fit.
    fn zoom(self, room: Size<Pixels>) -> f32 {
        let size = self.size();
        let by = [room.width / px(size.width), room.height / px(size.height)];
        by.into_iter().fold(LARGEST, f32::min).max(0.01)
    }
}

impl Picture<'_> {
    /// The open page of a frame.
    fn page_of(&self, id: WidgetId, frame: &Frame) -> u16 {
        self.opened.frames.get(&id).copied().unwrap_or_else(|| frame.first_page())
    }

    fn inside(&self, frame: Option<WidgetId>) -> Vec<(WidgetId, &Widget)> {
        let console = &self.show.console;
        let paged = frame.and_then(|id| Some((id, console.get(&id)?.frame()?)));
        let page = paged.filter(|(_, it)| it.pages.is_some()).map(|(id, it)| self.page_of(id, it));
        let is_open = |widget: &Widget| page.is_none_or(|page| widget.page == page);
        let inside = console.iter().filter(|(_, it)| it.parent == frame && is_open(it));
        let mut inside: Vec<_> = inside.map(|(&id, widget)| (id, widget)).collect();
        inside.sort_by_key(|(id, widget)| (widget.layer, *id));
        inside
    }

    /// Those that are on no frame, or directly on the page of the console.
    fn top(&self) -> Vec<(WidgetId, &Widget)> {
        let mut top = self.inside(None);
        top.retain(|(_, widget)| !is_page(widget));
        top.extend(self.opened.page.into_iter().flat_map(|page| self.inside(Some(page))));
        top
    }

    /// The room that everything marked takes that can be seen. `None` if that is nothing.
    fn extent(&self) -> Option<Extent> {
        let mut found = Vec::new();
        let mut open: Vec<_> = self.top().into_iter().map(|it| (it, (0, 0))).collect();
        while let Some(((id, widget), (left, top))) = open.pop() {
            let Area { x, y, .. } = widget.area;
            let (x, y) = (x.saturating_add(left), y.saturating_add(top));
            if self.marks.contains_key(&id) {
                found.push(Extent::of((x, y), size_of(widget), MARGIN));
            }
            if widget.frame().is_some_and(|frame| !frame.collapsed) {
                open.extend(self.inside(Some(id)).into_iter().map(|it| (it, (x, y))));
            }
        }
        found.into_iter().reduce(Extent::with)
    }

    /// The room that all widgets take.
    fn whole(&self) -> Option<Extent> {
        let of = |(_, widget): (WidgetId, &Widget)| {
            Extent::of((widget.area.x, widget.area.y), size_of(widget), EDGE)
        };
        self.top().into_iter().map(of).reduce(Extent::with)
    }

    fn draw(&self, extent: Extent, cx: &App) -> Div {
        let zoom = self.zoom;
        let Size { width, height } = extent.size();
        let page = self.opened.page.and_then(|page| self.show.console.get(&page));
        let around = Around::nothing(cx);
        let around = page.map_or(around.clone(), |page| around.inside(&page.style, true));
        let widgets = self.draw_all(self.top(), &around, None, cx);
        let moved = div()
            .absolute()
            .left(unit(-extent.left as f32))
            .top(unit(-extent.top as f32))
            .children(widgets);
        let board = div()
            .relative()
            .overflow_hidden()
            .w(unit(width))
            .h(unit(height))
            .bg(around.background)
            .child(moved);
        div().flex_shrink_0().w(px(width * zoom)).h(px(height * zoom)).child(scaled(zoom, board))
    }

    /// `outer` is how the frame around them stands out.
    fn draw_all(
        &self,
        widgets: Vec<(WidgetId, &Widget)>,
        around: &Around,
        outer: Option<Mark>,
        cx: &App,
    ) -> Vec<AnyElement> {
        let mut drawn = Vec::new();
        let mut outlines = Vec::new();
        for (id, widget) in widgets {
            let mark = self.marks.get(&id).copied().or(outer);
            drawn.push(self.draw_one(id, widget, around, mark, cx));
            // One line around a frame says it for all that is in it and belongs to the same side.
            let line = match mark.filter(|_| mark != outer) {
                Some(Mark::One) => colours(cx).pair_one,
                Some(Mark::Other) => colours(cx).pair_other,
                None => continue,
            };
            outlines.push(self.outline(widget, line, cx));
        }
        // Nothing covers them.
        drawn.extend(outlines);
        drawn
    }

    fn draw_one(
        &self,
        id: WidgetId,
        widget: &Widget,
        around: &Around,
        mark: Option<Mark>,
        cx: &App,
    ) -> AnyElement {
        let is_bright = mark.is_some();
        let (drawn, own, edge) = match &widget.kind {
            WidgetKind::Button(_) => button_look(widget, around, cx),
            _ => {
                let own = around.below(widget, cx).inside(&widget.style, true);
                (Cow::Borrowed(widget), own, None)
            }
        };
        let widget = drawn.as_ref();
        let ink = crate::theme::readable_on(own.background);
        let ink = widget.style.foreground.map_or(ink, rgb);
        let element = place(widget.area, size_of(widget))
            .overflow_hidden()
            .bg(own.background)
            .text_color(ink);
        let element = with_font(element, own.font.as_deref());
        if let WidgetKind::Frame(frame) = &widget.kind {
            let header = frame.has_header().then(|| {
                let (shade, foreground) = header_look(widget, frame, &own, cx);
                let name = h_flex().size_full().px(unit(4.0)).overflow_hidden();
                let name = name.when_some(shade, |name, shade| name.bg(shade));
                let name = name.rounded(sizes(cx).radius_sm).font_weight(FontWeight::BOLD);
                let name = name.text_color(foreground).whitespace_nowrap();
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(unit(HEADER))
                    .p(unit(4.0))
                    .when(!is_bright, |header| header.opacity(OFF))
                    .child(
                        name.gap(unit(8.0))
                            .child(SharedString::from(widget.caption.clone()))
                            .children(frame.pages.as_ref().map(|_| {
                                tr!("Page: {number}", number = self.page_of(id, frame) + 1)
                            })),
                    )
            });
            let children = match frame.collapsed {
                true => Vec::new(),
                false => self.draw_all(self.inside(Some(id)), &own, mark, cx),
            };
            let line = match frame.solo {
                Some(_) => colours(cx).console_override,
                None => colours(cx).line,
            };
            return element
                .rounded(sizes(cx).radius_frame)
                .border_1()
                .border_color(if is_bright { line } else { Rgba { a: OFF, ..line } })
                .children(header)
                .children(children)
                .into_any_element();
        }
        element
            .flex()
            .items_center()
            .justify_center()
            .when(!is_bright, |element| element.opacity(OFF))
            .when(matches!(widget.kind, WidgetKind::Slider(_)), |element| {
                element.items_end().pb(unit(4.0)).child(track(cx))
            })
            .when(matches!(widget.kind, WidgetKind::Button(_)), |element| {
                element.rounded(sizes(cx).radius_pad)
            })
            .when_some(edge, |element, (colour, height)| {
                let element = element.pb(unit(height));
                if is_bright {
                    return element.bg(colour).child(face_above(height, &own, cx));
                }
                // The colour would shine through what is above it.
                let edge = div().absolute().bottom_0().left_0().w_full().h(unit(height));
                element.child(edge.rounded_b(sizes(cx).radius_pad).bg(colour))
            })
            .child(caption_within(widget, &own, edge.map_or(0.0, |(_, height)| height)))
            .map(|element| match widget.kind {
                WidgetKind::Label => element.children(rim(widget, &own)),
                _ => element.border_1().border_color(colours(cx).console_off),
            })
            .into_any_element()
    }

    /// Around the widget, because it would cover the caption of a small one.
    fn outline(&self, widget: &Widget, line: Rgba, cx: &App) -> AnyElement {
        let beyond = (OUTLINE / px(self.zoom)).ceil() as i32;
        let (Area { x, y, .. }, (width, height)) = (widget.area, size_of(widget));
        let area = Area { x: x.saturating_sub(beyond), y: y.saturating_sub(beyond), ..widget.area };
        let wider = |length: u32| length.saturating_add_signed(beyond.saturating_mul(2));
        // The dark line keeps it visible on any colour, as around the buttons of the console.
        place(area, (wider(width), wider(height)))
            .border(OUTLINE)
            .border_color(line)
            .rounded(sizes(cx).radius_frame)
            .child(
                div()
                    .size_full()
                    .border_1()
                    .border_color(colours(cx).console_outline)
                    .rounded(sizes(cx).radius_frame),
            )
            .into_any_element()
    }
}

/// What tells a slider from a button.
fn track(cx: &App) -> Div {
    let line = div().absolute().top(unit(10.0)).bottom(unit(30.0)).w(unit(4.0));
    let handle = div().absolute().top(relative(0.5)).left(unit(-8.0)).w(unit(20.0)).h(unit(10.0));
    let handle = handle.rounded(sizes(cx).radius_sm).bg(colours(cx).console_off);
    line.bg(colours(cx).console_outline).child(handle)
}

/// How wide a dialog with pictures should be.
pub fn dialog_width(window: &Window) -> Pixels {
    window.viewport_size().width - window.rem_size() * BESIDE
}

/// How wide the list of choices beside the pictures is.
pub fn choices_width(window: &Window) -> Pixels {
    (window.rem_size() * CHOICES).min(window.viewport_size().width * MOST_CHOICES)
}

/// The console before a change and after it, as large as a dialog has room for.
pub struct Comparison {
    /// Whether a list of choices stands beside it in the dialog.
    pub has_choices: bool,
    shows: [Arc<Show>; 2],
    marks: [Marks; 2],
    /// As few as show everything that is marked.
    views: Vec<Opened>,
    view: usize,
    /// What the two colours of the lines mean.
    pub names: Option<[SharedString; 2]>,
}

impl Comparison {
    pub fn new() -> Self {
        let (shows, marks, views) = Default::default();
        Self { has_choices: false, shows, marks, views, view: 0, names: None }
    }

    pub fn set(&mut self, shows: [Arc<Show>; 2], marks: [Marks; 2]) {
        let all = shows.iter().zip(&marks).flat_map(|(show, marks)| {
            marks.keys().filter(|id| show.console.contains_key(id)).map(|id| (&**show, *id))
        });
        let mut all: Vec<_> = all.collect();
        // What only stays has to be seen, too, but not first.
        all.sort_by_key(|(_, id)| shows[0].console.get(id) == shows[1].console.get(id));
        self.views = Opened::for_all(all);
        (self.shows, self.marks, self.view) = (shows, marks, 0);
    }

    /// Goes through the pages on which something stands out, if it is more than one.
    fn pages(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (at, all) = (self.view, self.views.len());
        let turn = |id, icon, name: &'static str, to: Option<usize>| {
            let button = Button::new(id).small().icon(icon).tooltip(name).disabled(to.is_none());
            button.on_click(cx.listener(move |this, _, _, cx| {
                this.view = to.unwrap_or(this.view);
                cx.notify();
            }))
        };
        let previous = at.checked_sub(1);
        let next = Some(at + 1).filter(|next| *next < all);
        (all > 1).then(|| {
            h_flex()
                .gap_2()
                .child(turn("previous-view", IconName::ChevronLeft, tr!("Previous view"), previous))
                .child(tr!("View {number} of {count}", number = at + 1, count = all))
                .child(turn("next-view", IconName::ChevronRight, tr!("Next view"), next))
        })
    }
}

impl Render for Comparison {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let length = |rems: f32| window.rem_size() * rems;
        let screen = window.viewport_size();
        let pages = self.pages(cx);
        let names = self.names.clone().map(|[one, other]| {
            let sign = |line, name| {
                let inner = div().size_full().border_1().border_color(colours(cx).console_outline);
                let sign = div().size_4().flex_shrink_0().border(OUTLINE).border_color(line);
                let sign = sign.child(inner);
                h_flex().gap_2().min_w_0().child(sign).child(div().truncate().child(name))
            };
            let (one, other) =
                (sign(colours(cx).pair_one, one), sign(colours(cx).pair_other, other));
            h_flex().gap_4().min_w_0().child(one).child(other)
        });
        let is_told = pages.is_some() || names.is_some();
        let above = if is_told { TITLE + GAP } else { 0.0 };
        let beside = if self.has_choices { choices_width(window) + length(GAP) } else { px(0.0) };
        let width = screen.width - length(AROUND.width) - beside;
        let height = (screen.height - length(AROUND.height + above)).max(length(10.0));
        let opened = self.views.get(self.view).cloned().unwrap_or_default();
        let [before, after] = [0, 1].map(|at| Picture {
            show: &self.shows[at],
            opened: &opened,
            marks: &self.marks[at],
            zoom: LARGEST,
        });
        // The same for both, so that nothing seems to move that does not.
        let both = |one: Option<Extent>, other: Option<Extent>| {
            one.into_iter().chain(other).reduce(Extent::with)
        };
        let whole = both(before.whole(), after.whole());
        let whole = whole.unwrap_or(Extent { left: 0, top: 0, right: 1, bottom: 1 });
        // A widget can reach beyond its frame.
        let extent = both(before.extent(), after.extent()).unwrap_or(whole).within(whole);
        let below = size(width, (height - length(GAP)) / 2.0 - length(TITLE));
        let beside = size((width - length(GAP)) / 2.0, height - length(TITLE));
        let [by_rows, by_columns] = [below, beside].map(|room| extent.zoom(room));
        let zoom = by_rows.max(by_columns);
        let is_below = by_rows >= by_columns;
        let extent = extent.grown(if is_below { below } else { beside }, zoom).within(whole);
        let pane = |id: &'static str, name: &'static str, picture: Picture| {
            let picture = Picture { zoom, ..picture };
            v_flex()
                .id(id)
                .test_support()
                .role(Role::Image)
                .aria_label(name)
                .child(div().h(rems(TITLE)).font_weight(FontWeight::SEMIBOLD).child(name))
                .child(picture.draw(extent, cx))
        };
        let panes = div()
            .flex()
            .gap(rems(GAP))
            .when(is_below, |panes| panes.flex_col())
            .child(pane("console-before", tr!("Before"), before))
            .child(pane("console-after", tr!("After"), after));
        let told = is_told.then(|| {
            let line = h_flex().h(rems(TITLE)).flex_shrink_0().gap_4().children(names);
            line.child(div().flex_1()).children(pages)
        });
        // The buttons of the dialog stay where they are.
        let all = v_flex().w(width).h(height + length(above)).overflow_hidden();
        all.gap(rems(GAP)).children(told).child(panes)
    }
}

/// Shows everything that is different on the console of the second show.
pub fn compare_consoles(
    title: SharedString,
    shows: [Arc<Show>; 2],
    window: &mut Window,
    cx: &mut App,
) {
    let marks = [(0, 1), (1, 0)].map(|(this, other)| {
        let (console, other) = (&shows[this].console, &shows[other].console);
        let differs = console.iter().filter(|(id, widget)| other.get(id) != Some(widget));
        differs.map(|(id, _)| (*id, Mark::One)).collect()
    });
    let mut comparison = Comparison::new();
    comparison.set(shows, marks);
    let (content, width) = (cx.new(|_| comparison), dialog_width(window));
    show(title, content, width, window, cx);
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Area, Frame, Pages, Show, Style, Widget, WidgetId, WidgetKind};

    use std::sync::Arc;

    use super::{Comparison, Mark, Marks, Opened, Picture};

    fn widget(parent: Option<u32>, page: u16, kind: WidgetKind) -> Widget {
        Widget {
            parent: parent.map(WidgetId),
            page,
            layer: 0,
            caption: String::new(),
            area: Area { x: 0, y: 0, width: 100, height: 100 },
            style: Style::default(),
            kind,
        }
    }

    #[test]
    fn as_few_pages_as_possible_show_every_change() {
        let paged =
            || WidgetKind::Frame(Frame { pages: Some(Pages::default()), ..Frame::default() });
        let console = [
            (1, widget(None, 0, paged())),
            (2, widget(None, 0, paged())),
            (3, widget(Some(1), 0, WidgetKind::Label)),
            (4, widget(Some(1), 1, WidgetKind::Label)),
            (5, widget(Some(2), 2, WidgetKind::Label)),
            (6, widget(None, 0, WidgetKind::Label)),
        ]
        .into_iter()
        .map(|(id, widget)| (WidgetId(id), widget))
        .collect();
        let show = Show { console, ..Show::default() };
        let all = Opened::for_all([3, 4, 5, 6].map(|id| (&show, WidgetId(id))));
        let pages =
            |opened: &Opened| opened.frames.iter().map(|(id, page)| (id.0, *page)).collect();
        let pages: Vec<Vec<_>> = all.iter().map(pages).collect();
        assert_eq!(pages, [vec![(1, 0), (2, 2)], vec![(1, 1)]]);

        // A page on which something changes comes before one where all stays.
        let mut after = show.clone();
        after.console.get_mut(&WidgetId(4)).unwrap().caption = "New".into();
        let marks: Marks = [3, 4].map(|id| (WidgetId(id), Mark::One)).into();
        let mut comparison = Comparison::new();
        comparison.set([Arc::new(show), Arc::new(after)], [marks.clone(), marks]);
        let first: Vec<_> = comparison.views.iter().map(|it| it.frames[&WidgetId(1)]).collect();
        assert_eq!(first, [1, 0]);
    }

    #[test]
    fn a_frame_shows_the_page_that_it_opens_with() {
        let pages = Some(Pages { first: 1, ..Pages::default() });
        let paged = WidgetKind::Frame(Frame { pages, ..Frame::default() });
        let console = [
            (WidgetId(1), widget(None, 0, paged)),
            (WidgetId(2), widget(Some(1), 0, WidgetKind::Label)),
            (WidgetId(3), widget(Some(1), 1, WidgetKind::Label)),
        ];
        let show = Show { console: console.into(), ..Show::default() };
        let inside = |opened: &Opened| -> Vec<_> {
            let picture = Picture { show: &show, opened, marks: &Marks::new(), zoom: 1.0 };
            picture.inside(Some(WidgetId(1))).into_iter().map(|(id, _)| id).collect()
        };
        assert_eq!(inside(&Opened::default()), [WidgetId(3)]);
        let turned = Opened { frames: [(WidgetId(1), 0)].into(), ..Opened::default() };
        assert_eq!(inside(&turned), [WidgetId(2)]);
    }
}
