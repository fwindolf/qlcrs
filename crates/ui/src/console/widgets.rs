//! Draws the widgets of the console where the project puts them, in the colours, fonts and pictures
//! that the user gave them.

use std::borrow::Cow;
use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use qlcrs_core::{
    self as core, Area, Border, ButtonAction, ButtonState, ConsoleSize, DeskAction, FunctionId,
    Level, Pages, Show, SliderDrives, Style, Widget, WidgetId, WidgetKind, WidgetState,
};
use qlcrs_language::tr;

use super::Console;
use super::edits::size_now;
use crate::app::may_close;
use crate::icons::QlcIcon;
use crate::settings::{Skin, settings};
use crate::shared::fader::{self, Sets, centred};
use crate::shared::font::{QtFont, in_font};
use crate::shared::parts::{number, play_sign};
use crate::shared::scaled::unit;
use crate::theme::{Colours, colours, contrast, readable_on, sizes, skin};

/// QLC+ numbers the page of a widget also in a frame without pages, when the one around that has some.
/// Then all of them show.
pub fn has_no_pages(show: &Show, frame: WidgetId) -> bool {
    let frame = show.console.get(&frame).and_then(Widget::frame);
    frame.is_some_and(|frame| frame.pages.is_none())
}

/// What QLC+ makes of a collapsed frame.
const COLLAPSED: (u32, u32) = (200, 40);
/// The positions in projects of QLC+ leave exactly this much for the header of a frame.
const HEADER: Rems = rems(2.5);
const HEADER_BUTTON: Rems = rems(2.0);
const HEADER_SIGN: Rems = rems(1.5);
/// The longest arc of a knob.
const KNOB_TURN: f32 = 270.0;
const LINE_HEIGHT: f32 = 1.2;
/// The size of text in widgets without a font, in pixels.
const SMALL_TEXT: f32 = 12.0;
/// The border of a button and its picture, in pixels.
const BORDER: f32 = 3.0;
/// The button of a slider in pixels, as in QLC+, and in one that is lower than this. A second button needs more.
const KEY: f32 = 36.0;
const SMALL_KEY: f32 = 24.0;
const LOW: u32 = 130;
const SECOND: u32 = 40;
const ICON: f32 = 26.0;
/// The part of a button that its colour takes, and its limits in pixels.
const EDGE: f32 = 0.18;
const LEAST_EDGE: f32 = 5.0;
const MOST_EDGE: f32 = 12.0;

/// The size on the screen, which is not the one in the project while a frame is collapsed.
pub fn size_of(widget: &Widget) -> (u32, u32) {
    match &widget.kind {
        WidgetKind::Frame(frame) if frame.collapsed => COLLAPSED,
        _ => (widget.area.width, widget.area.height),
    }
}

/// How much is seen of what does not work.
pub const OFF: f32 = 0.45;

/// See [`Widget::is_page`].
pub fn is_page(widget: &Widget) -> bool {
    widget.is_page()
}

/// What a widget takes over from the frame around it.
#[derive(Clone)]
pub struct Around {
    pub background: Rgba,
    /// Whether the user chose the background.
    pub is_coloured: bool,
    pub font: Option<String>,
    /// Whether all frames around it are on.
    pub enabled: bool,
    /// No tooltip may cover an open menu.
    pub has_tooltips: bool,
}

impl Around {
    pub fn nothing(cx: &App) -> Self {
        let background = colours(cx).page;
        Self { background, is_coloured: false, font: None, enabled: true, has_tooltips: true }
    }

    pub fn inside(&self, style: &Style, enabled: bool) -> Self {
        let chosen = style.background.map(rgb).or_else(|| {
            // The text was readable on the background that QLC+ has.
            let text = rgb(style.foreground?);
            (contrast(text, self.background) < READABLE).then(|| readable_on(text))
        });
        Self {
            background: chosen.unwrap_or(self.background),
            is_coloured: self.is_coloured || chosen.is_some(),
            font: style.font.clone().or_else(|| self.font.clone()),
            enabled: self.enabled && enabled,
            has_tooltips: self.has_tooltips,
        }
    }

    /// What a widget is drawn on. In the modern look, what is no button is a card on the console.
    pub(super) fn below(&self, widget: &Widget, cx: &App) -> Self {
        let is_flat =
            is_page(widget) || matches!(widget.kind, WidgetKind::Button(_) | WidgetKind::Label);
        let is_card = skin(cx) == Skin::Modern && !self.is_coloured && !is_flat;
        let background = if is_card { colours(cx).surface } else { self.background };
        Self { background, ..self.clone() }
    }

    /// The colours of the track of a slider, of what is filled of it, and of its edge.
    pub fn track(&self, cx: &App) -> [Rgba; 3] {
        let colours = colours(cx);
        if !self.is_coloured {
            return [colours.well, colours.ink_muted, colours.edge];
        }
        let ink = readable_on(self.background);
        [0.2, 0.85, 0.5].map(|a| Rgba { a, ..ink })
    }
}

/// The least contrast between a text and what is behind it.
const READABLE: f32 = 3.0;

/// A colour that was chosen for another background, unless it cannot be read on this one.
fn legible(chosen: Option<Rgba>, background: Rgba) -> Option<Rgba> {
    chosen.filter(|chosen| contrast(*chosen, background) >= READABLE)
}

pub(super) fn with_font<E: Styled + FluentBuilder>(element: E, font: Option<&str>) -> E {
    // Close lines, because the names have to fit where they fit in QLC+.
    let element = element.line_height(relative(LINE_HEIGHT));
    let Some(font) = font.and_then(QtFont::read) else { return element.text_xs() };
    in_font(element, &font, unit(font.size))
}

pub(super) fn place(area: Area, (width, height): (u32, u32)) -> Div {
    div()
        .absolute()
        .left(unit(area.x as f32))
        .top(unit(area.y as f32))
        .w(unit(width as f32))
        .h(unit(height as f32))
}

fn cover() -> Div {
    div().absolute().top_0().left_0().size_full()
}

impl Console {
    /// The widgets of the page that is open in a frame, or in the console itself.
    pub(super) fn draw_inside(
        &self,
        frame: Option<WidgetId>,
        page: u16,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let show = self.session.read(cx).now().show.clone();
        let ids = self.layers.inside(frame);
        let widgets = ids.iter().filter_map(|&id| Some((id, show.console.get(&id)?)));
        widgets
            .filter(|(id, widget)| match frame {
                Some(frame) => has_no_pages(&show, frame) || widget.page == page,
                None => !is_page(widget) || self.page == Some(*id),
            })
            .map(|(id, widget)| match self.editing.areas.get(&id) {
                Some(&area) => self.draw(id, &Widget { area, ..widget.clone() }, around, cx),
                None => self.draw(id, &self.as_collapsed(id, widget), around, cx),
            })
            .collect()
    }

    /// A frame as the user of a kiosk left it.
    fn as_collapsed<'a>(&self, id: WidgetId, widget: &'a Widget) -> Cow<'a, Widget> {
        let mut widget = Cow::Borrowed(widget);
        if let Some(&collapsed) = self.collapsed.get(&id)
            && let WidgetKind::Frame(frame) = &mut widget.to_mut().kind
        {
            frame.collapsed = collapsed;
        }
        widget
    }

    /// Above all widgets and with their zoom, as in QLC+.
    pub(super) fn draw_close_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let place = self.close_button?;
        let button = Button::new("close-program")
            .size_full()
            .icon(IconName::X)
            .tooltip(tr!("Close the program"))
            .on_click(cx.listener(|this, _, window, cx| {
                if may_close(&this.session, window, cx) {
                    cx.quit();
                }
            }));
        let pixels = |length: Pixels| unit(length.into());
        let element = div()
            .absolute()
            .left(pixels(place.origin.x))
            .top(pixels(place.origin.y))
            .w(pixels(place.size.width))
            .h(pixels(place.size.height));
        // What it covers must not get the click.
        Some(element.block_mouse_except_scroll().child(button))
    }

    fn draw(
        &self,
        id: WidgetId,
        widget: &Widget,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let around = &around.below(widget, cx);
        match &widget.kind {
            WidgetKind::Frame(frame) => self.draw_frame(id, widget, frame, around, cx),
            WidgetKind::Button(button) => self.draw_button(id, widget, button, around, cx),
            WidgetKind::Slider(slider) => self.draw_slider(id, widget, slider, around, cx),
            WidgetKind::Label => {
                let own = around.inside(&widget.style, true);
                self.base(id, widget, &own, cx)
                    .test_support()
                    .role(Role::Label)
                    .aria_label(widget.caption.clone())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(caption_within(widget, &own, 0.0))
                    .children(rim(widget, &own))
                    .into_any_element()
            }
            WidgetKind::SpeedDial(dial) => self.draw_dial(id, widget, dial, around, cx),
            WidgetKind::CueList(list) => self.draw_cues(id, widget, list, around, cx),
            WidgetKind::XyPad(pad) => self.draw_pad(id, widget, pad, around, cx),
            WidgetKind::AudioTriggers(triggers) => {
                self.draw_triggers(id, widget, triggers, around, cx)
            }
            WidgetKind::Matrix(matrix) => self.draw_animation(id, widget, matrix, around, cx),
            WidgetKind::Clock(clock) => self.draw_clock(id, widget, clock, around, cx),
        }
    }

    /// What all widgets have in common.
    pub(super) fn base(
        &self,
        id: WidgetId,
        widget: &Widget,
        own: &Around,
        cx: &App,
    ) -> Stateful<Div> {
        let foreground = widget.style.foreground.map(rgb);
        let element = place(widget.area, size_of(widget))
            .id(("widget", id.0 as usize))
            // What it covers must not get the click.
            .block_mouse_except_scroll()
            .overflow_hidden()
            .when(skin(cx) == Skin::Modern, |element| element.rounded(sizes(cx).radius_frame))
            .bg(own.background)
            .text_color(foreground.unwrap_or_else(|| readable_on(own.background)))
            .when(!own.enabled, |element| element.opacity(OFF))
            .children(self.picture(widget.style.picture.as_deref(), cx));
        with_font(element, own.font.as_deref())
    }

    /// Paths in a project are full, or relative to the folder that it was opened from.
    fn path_of(&self, picture: &str, cx: &App) -> PathBuf {
        match &self.session.read(cx).now().folder {
            Some(folder) => folder.join(picture),
            None => picture.into(),
        }
    }

    /// Like in QLC+, a large picture covers the widget, and a small one is in the middle.
    fn picture(&self, picture: Option<&str>, cx: &App) -> Option<Div> {
        let path = self.path_of(picture?, cx);
        let picture = img(path).max_w_full().max_h_full().object_fit(ObjectFit::Fill);
        Some(cover().flex().items_center().justify_center().child(picture))
    }

    fn draw_frame(
        &self,
        id: WidgetId,
        widget: &Widget,
        frame: &core::Frame,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.open_page(Some(id), cx);
        let enabled = match self.session.read(cx).now().desk.get(&id) {
            Some(&WidgetState::Frame { enabled, .. }) => enabled,
            _ => frame.enabled,
        };
        // The header stays readable, because it turns the frame on again.
        let own = around.inside(&widget.style, true);
        // Like in QLC+, a frame that is off only looks different where it matters.
        let inside = around.inside(&widget.style, enabled || !self.operating);
        // As in QLC+, a solo frame always shows that it is one.
        let border = match frame.solo {
            Some(_) => Some(
                cover()
                    .border_1()
                    .rounded(sizes(cx).radius_frame)
                    .border_color(colours(cx).console_override),
            ),
            None => rim(widget, &own),
        };
        if is_page(widget) {
            return cover()
                .bg(own.background)
                .children(self.picture(widget.style.picture.as_deref(), cx))
                .children(self.draw_inside(Some(id), page, &inside, cx))
                .into_any_element();
        }
        let children = match frame.collapsed {
            true => Vec::new(),
            false => self.draw_inside(Some(id), page, &inside, cx),
        };
        let header =
            frame.has_header().then(|| self.header(id, widget, frame, (enabled, page), &own, cx));
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .rounded(sizes(cx).radius_frame)
            .children(header)
            .children(children)
            // Above the widgets, so that they do not move by its width.
            .children(border)
            .into_any_element()
    }

    fn header(
        &self,
        id: WidgetId,
        widget: &Widget,
        frame: &core::Frame,
        (enabled, page): (bool, u16),
        own: &Around,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let key = |part: &'static str| (part, id.0 as usize);
        let (shade, foreground) = header_look(widget, frame, own, cx);
        let is_quiet = shade.is_none();
        let name = SharedString::from(widget.caption.clone());
        let runs_inside = frame.collapsed && self.runs_inside(id, &|_| true, cx);
        let label = h_flex()
            .id(key("frame-name"))
            .flex_1()
            .min_w_0()
            .h(HEADER_BUTTON)
            .overflow_hidden()
            .px(unit(3.0))
            .gap_1()
            .rounded(sizes(cx).radius_sm)
            .when_some(shade, |label, shade| label.bg(shade))
            .text_color(foreground)
            .font_weight(FontWeight::BOLD)
            .when(runs_inside, |label| label.child(play_sign(colours)))
            .child(with_font(div(), own.font.as_deref()).whitespace_nowrap().child(name.clone()))
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx));
        let collapse = match frame.collapsed {
            true => (QlcIcon::Expand, tr!("Expand")),
            false => (QlcIcon::Collapse, tr!("Collapse")),
        };
        let collapse = key_button(key("collapse"), colours.console_key, cx)
            .size(HEADER_BUTTON)
            .when(is_quiet, quiet)
            .child(collapse.0.image().size(HEADER_SIGN))
            .tooltip(collapse.1)
            .on_click(cx.listener(move |this, _, _, cx| this.collapse(id, cx)));
        let enable = frame.show_enable_button.then(|| {
            let behind = if enabled { colours.console_key_on } else { colours.console_key };
            key_button(key("enable"), behind, cx)
                .size(HEADER_BUTTON)
                .when(is_quiet, quiet)
                .child(QlcIcon::Check.of_tool(enabled, cx).size(HEADER_SIGN))
                .accessibility_label(if enabled { tr!("On") } else { tr!("Off") })
                .toggled(enabled)
                .tooltip(if enabled { tr!("Turn the frame off") } else { tr!("Turn the frame on") })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.operate(DeskAction::Enable(id, !enabled), cx);
                }))
        });
        h_flex()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(HEADER)
            .p_1()
            // As in QLC+, a narrow frame leaves all its room to the name.
            .pr(px(1.0))
            .gap(px(1.0))
            .child(collapse)
            .child(label)
            .children(enable)
            .children(
                frame.pages.as_ref().map(|pages| self.pages(id, pages, page, frame.collapsed, cx)),
            )
    }

    fn pages(
        &self,
        id: WidgetId,
        pages: &Pages,
        page: u16,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = |part: &'static str| (part, id.0 as usize);
        let step = |part: &'static str, icon, name: &'static str, to: Option<u16>| {
            let button = key_button(key(part), colours(cx).console_key, cx);
            button.size(HEADER_BUTTON).icon(icon).tooltip(name).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(page) = to {
                        this.operate(DeskAction::Turn(id, page), cx);
                    }
                },
            ))
        };
        let name = pages.pages.get(usize::from(page)).map_or(String::new(), |it| it.name.clone());
        // The open page shows itself what runs on it, unless the frame is collapsed.
        let runs = self.runs_inside(id, &|other| (other == page) == collapsed, cx);
        let tooltip = if collapsed { name.clone().into() } else { SharedString::from(tr!("Page")) };
        let names: Vec<_> = (0..)
            .zip(&pages.pages)
            .map(|(number, page)| (page.name.clone(), self.runs_inside(id, &|it| it == number, cx)))
            .collect();
        let this = cx.weak_entity();
        let list = Button::new(key("pages"))
            .outline()
            .h(HEADER_BUTTON)
            // The name of a collapsed frame needs all that is left.
            .map(|list| if collapsed { list.max_w(unit(84.0)) } else { list.w(unit(84.0)) })
            .px_1()
            .child(
                h_flex()
                    .gap_1()
                    .min_w_0()
                    .children(runs.then(|| {
                        div().id(key("page-runs")).test_support().child(play_sign(colours(cx)))
                    }))
                    .child(div().min_w_0().truncate().child(name)),
            )
            .tooltip(tooltip)
            .dropdown_menu(move |menu, _, _| {
                (0..).zip(&names).fold(menu, |menu, (number, (name, runs))| {
                    let this = this.clone();
                    let item = PopupMenuItem::new(name.clone()).checked(number == page);
                    let item = if *runs { item.icon(IconName::Play) } else { item };
                    menu.item(item.on_click(move |_, _, cx| {
                        // The console may be closed by now.
                        _ = this.update(cx, |this, cx| {
                            this.operate(DeskAction::Turn(id, number), cx);
                        });
                    }))
                })
            });
        let back = ("page-back", IconName::ChevronLeft, tr!("Previous page"), pages.before(page));
        let on = ("page-on", IconName::ChevronRight, tr!("Next page"), pages.after(page));
        // As in QLC+, a collapsed frame only has room for the list.
        let [back, on] = [back, on]
            .map(|(part, icon, name, to)| (!collapsed).then(|| step(part, icon, name, to)));
        h_flex().gap(unit(2.0)).flex_shrink_0().children(back).child(list).children(on)
    }

    /// Whether something runs that has a widget in the frame, on a page that `counts`.
    fn runs_inside(&self, frame: WidgetId, counts: &dyn Fn(u16) -> bool, cx: &App) -> bool {
        let now = self.session.read(cx).now();
        self.layers.inside(Some(frame)).iter().any(|id| {
            let Some(widget) = now.show.console.get(id) else { return false };
            let starts_function = widget.function().is_some();
            let runs = match now.desk.get(id) {
                Some(WidgetState::Button(state)) => *state != ButtonState::Off,
                Some(WidgetState::Slider { value, .. }) => starts_function && *value > 0,
                _ => widget.frame().is_some() && self.runs_inside(*id, &|_| true, cx),
            };
            counts(widget.page) && runs
        })
    }

    fn draw_button(
        &self,
        id: WidgetId,
        widget: &Widget,
        button: &core::Button,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = match self.session.read(cx).now().desk.get(&id) {
            Some(WidgetState::Button(state)) => *state,
            _ => ButtonState::Off,
        };
        let (drawn, mut own, edge) = button_look(widget, around, cx);
        let widget = drawn.as_ref();
        let is_bare = widget.style.background.is_none() && widget.style.picture.is_none();
        if skin(cx) == Skin::Modern && is_bare && state == ButtonState::On {
            own.background = colours(cx).live_soft;
        }
        let ink = readable_on(own.background);
        let picture = match (&button.action, &button.icon) {
            (ButtonAction::Blackout, _) => Some(QlcIcon::Blackout.image_in(ink).into_any_element()),
            (ButtonAction::StopAll { .. }, _) => {
                Some(QlcIcon::StopAll.image_in(ink).into_any_element())
            }
            (_, Some(icon)) => Some(
                img(self.path_of(icon, cx)).size(unit(ICON)).flex_shrink_0().into_any_element(),
            ),
            _ => None,
        };
        let has_led = settings(cx).buttons_have_led;
        // The caption stays below the light. A picture has room beside it.
        let above = match has_led && picture.is_none() {
            true => LED_PLACE + led_side(widget),
            false => 0.0,
        };
        let below = edge.map_or(0.0, |(_, height)| height);
        let beside = BORDER * 2.0 + above + below + if picture.is_some() { ICON } else { 0.0 };
        let is_flash = matches!(button.action, ButtonAction::Flash { .. });
        let name = widget.function().and_then(|id| self.name_of(id, cx));
        // The button may be too small for its own name.
        let name = name.map(|name| match name.as_ref() == widget.caption {
            true => name,
            false => format!("{}\n{name}", widget.caption).trim_start().to_owned().into(),
        });
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Button)
            .aria_label(widget.caption.clone())
            .aria_toggled((state != ButtonState::Off).into())
            .rounded(sizes(cx).radius_pad)
            .when_some(edge, |element, (colour, height)| {
                element.bg(colour).child(face_above(height, &own, cx)).pb(unit(height))
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .pt(unit(above))
            .children(picture)
            .child(caption_within(widget, &own, beside).px(unit(BORDER)))
            .when(is_flash, |element| {
                let sign = QlcIcon::Flash.image_in(ink).absolute().top(unit(2.0)).right(unit(2.0));
                let is_small = skin(cx) == Skin::Modern && widget.area.width < SMALL;
                element.child(if is_small { sign.size_3() } else { sign.size_4() })
            })
            .map(|element| match has_led {
                false => {
                    let has_room = widget.area.width >= 96 && widget.area.height >= 56;
                    element.child(border_of(button, state, has_room && !is_flash, is_bare, cx))
                }
                true => element.child(led(id, widget, button, state, cx)),
            })
            // As in QLC+, over the edge of the border that shows the state.
            .when(widget.style.border != Border::None, |element| {
                let line = cover().rounded(sizes(cx).radius_pad).border_1();
                element.child(line.border_color(shade_of(own.background)))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| this.press(id, cx)))
            .when_some(name.filter(|_| around.has_tooltips), |element, name| {
                element.tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            })
            .into_any_element()
    }

    fn name_of(&self, id: FunctionId, cx: &App) -> Option<SharedString> {
        Some(self.session.read(cx).now().show.functions.get(&id)?.name.clone().into())
    }

    fn draw_slider(
        &self,
        id: WidgetId,
        widget: &Widget,
        slider: &core::Slider,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let (low, high) = slider.range();
        let now = self.session.read(cx).now();
        let (value, holds, colour) = match now.desk.get(&id) {
            Some(&WidgetState::Slider { value, holds, colour }) => (value, holds, colour),
            _ => (low, false, None),
        };
        let value = match &slider.drives {
            // As in QLC+, it only follows the channels in operate mode.
            SliderDrives::Level(Level { follows: Some(_), value: saved, .. })
                if !now.live.operating && !holds =>
            {
                *saved
            }
            _ => value,
        };
        // While it is dragged, it follows the hand and not the answers that are on their way.
        let value = self.dragged(id).unwrap_or(value);
        let part = f32::from(value.saturating_sub(low)) / f32::from((high - low).max(1));
        let shown = SharedString::from(match slider.percent {
            true => format!("{:03}%", (part * 100.0) as u8),
            false => format!("{value:03}"),
        });
        let control = match slider.knob {
            true => self.knob(part, slider.inverted, None, &own, cx).into_any_element(),
            false => self.fader(id, part, slider, &own, cx).into_any_element(),
        };
        let key = |name: &'static str| (name, id.0 as usize);
        let has_two = matches!(&slider.drives, SliderDrives::Level(level)
            if level.follows.is_some() && level.colour != core::ClickAndGo::Nothing);
        let low_below = if has_two { LOW + SECOND } else { LOW };
        let side = unit(if widget.area.height < low_below { SMALL_KEY } else { KEY });
        let sign = side * 0.75;
        let (go, below) = match &slider.drives {
            SliderDrives::Level(level) => {
                let works = self.operating && own.enabled;
                let go = self.click_and_go(id, level, value, colour, works, cx);
                let reset = level.follows.is_some().then(|| {
                    let look = colours(cx);
                    let behind = if holds { look.console_key_held } else { look.console_key };
                    key_button(key("let-go"), behind, cx)
                        .size(side)
                        .max_w_full()
                        .flex_shrink_0()
                        .child(QlcIcon::Close.image().size(sign))
                        .tooltip(tr!("Follow the channels again"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.use_widget(DeskAction::LetGo(id), cx);
                        }))
                        .into_any_element()
                });
                (go, reset)
            }
            SliderDrives::Function { flash: Some(_), .. } => {
                let button = div()
                    .id(key("flash"))
                    .test_support()
                    .flex_shrink_0()
                    .size(side)
                    .max_w_full()
                    .role(Role::Button)
                    .aria_label(tr!("Flash"))
                    .rounded(sizes(cx).radius_sm)
                    .border_1()
                    .border_color(colours(cx).edge)
                    .bg(colours(cx).console_key)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(QlcIcon::Flash.image().size(sign))
                    .tooltip(|window, cx| Tooltip::new(tr!("Flash")).build(window, cx))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.press(id, cx);
                        }),
                    );
                (None, Some(button.into_any_element()))
            }
            SliderDrives::Function { flash: None, .. }
            | SliderDrives::Submaster { .. }
            | SliderDrives::GrandMaster => (None, None),
        };
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Slider)
            .aria_label(widget.caption.clone())
            .aria_value(shown.clone())
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(f64::from(low))
            .aria_max_numeric_value(f64::from(high))
            .children(rim(widget, &own))
            .child(
                v_flex()
                    .size_full()
                    .p_1()
                    .gap_1()
                    .items_center()
                    .child(number(shown).flex_shrink_0())
                    .child(control)
                    .children(go)
                    .child(caption(widget).flex_shrink_0())
                    .children(below),
            )
            // In a frame that is off, it must not seem to follow the hand.
            .when(self.operating && own.enabled, |element| {
                element
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.hold(id, value, event.position.y, cx);
                        }),
                    )
                    .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                    .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                        if *hovered {
                            this.under = Some(id.into());
                        } else if this.under == Some(id.into()) {
                            this.under = None;
                        }
                    }))
                    .on_scroll(cx.listener(move |this, event, _, cx| {
                        if this.takes_wheel(id, event, cx) {
                            cx.stop_propagation();
                            this.wheel(id, value, event, cx);
                        }
                    }))
            })
            .into_any_element()
    }

    fn fader(
        &self,
        id: WidgetId,
        part: f32,
        slider: &core::Slider,
        own: &Around,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let sets = match slider.drives {
            SliderDrives::Submaster { .. } => Sets::Submaster,
            SliderDrives::GrandMaster => Sets::GrandMaster,
            SliderDrives::Level(_) | SliderDrives::Function { .. } => Sets::Level,
        };
        self.draw_track(id, part, slider.inverted, sets, own, cx)
    }

    /// A fader that goes up.
    pub(super) fn fader_track(
        &self,
        id: WidgetId,
        part: f32,
        own: &Around,
        cx: &App,
    ) -> impl IntoElement + use<> {
        self.draw_track(id, part, false, Sets::Level, own, cx)
    }

    fn draw_track(
        &self,
        id: WidgetId,
        part: f32,
        inverted: bool,
        sets: Sets,
        own: &Around,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let (back, filled) = match skin(cx) {
            Skin::Classic => (fader::back(cx), fader::fill(sets, cx)),
            Skin::Modern => {
                let [track, usual, edge] = own.track(cx);
                let usual = if own.is_coloured { usual } else { colours(cx).live_ink };
                let colour = match sets {
                    Sets::Submaster if !own.is_coloured => colours(cx).submaster_fill,
                    _ => usual,
                };
                let line = |colour| div().w(unit(6.0)).rounded_full().bg(colour);
                match own.is_coloured {
                    true => (line(track).border_1().border_color(edge), line(colour)),
                    false => (line(colours(cx).fader_back), line(colour)),
                }
            }
        };
        let up = if inverted { 1.0 - part } else { part };
        let lengths = self.lengths.clone();
        let filled = (part > 0.0).then(|| {
            let filled = centred(filled).h(relative(part));
            if inverted { filled.top_0() } else { filled.bottom_0() }
        });
        div().relative().w_full().flex_1().min_h_0().child(centred(back).top_0().bottom_0()).child(
            // Where the lower edge of the handle can be.
            div()
                .absolute()
                .top(sizes(cx).fader_cap)
                .bottom_0()
                .left_0()
                .right_0()
                .child(
                    canvas(
                        move |bounds, _, _| {
                            lengths.borrow_mut().insert(id, bounds.size.height);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .children(filled)
                .child(
                    fader::cap(sets, cx)
                        .absolute()
                        .bottom(relative(up))
                        .left(relative(0.5))
                        .ml(unit(-16.0))
                        .w(unit(32.0)),
                ),
        )
    }

    pub(super) fn knob(
        &self,
        part: f32,
        inverted: bool,
        fill: Option<Rgba>,
        own: &Around,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let [track, usual, _] = own.track(cx);
        let fill = fill.unwrap_or(usual);
        let part = if inverted { 1.0 - part } else { part };
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let width = px(4.0);
                let radius = (bounds.size.width.min(bounds.size.height) - width) / 2.0;
                if radius <= px(0.0) {
                    return;
                }
                let at = |part: f32, radius: Pixels| {
                    // It starts at the lower left and goes round over the top.
                    let angle = (135.0 + KNOB_TURN * part).to_radians();
                    bounds.center() + point(radius * angle.cos(), radius * angle.sin())
                };
                let mut arc = |to: f32, colour: Rgba| {
                    if to <= 0.0 {
                        return;
                    }
                    let mut path = PathBuilder::stroke(width);
                    path.move_to(at(0.0, radius));
                    let steps = (to * 60.0).ceil() as u8;
                    for step in 1..=steps {
                        path.line_to(at(to * f32::from(step) / f32::from(steps), radius));
                    }
                    // A path without an area is not worth an error.
                    if let Ok(path) = path.build() {
                        window.paint_path(path, colour);
                    }
                };
                arc(1.0, track);
                arc(part, fill);
                let mut hand = PathBuilder::stroke(width);
                hand.move_to(at(part, radius * 0.35));
                hand.line_to(at(part, radius * 0.8));
                if let Ok(hand) = hand.build() {
                    window.paint_path(hand, fill);
                }
            },
        )
        .w_full()
        .flex_1()
        .min_h_0()
    }

    pub(super) fn page_tabs(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pages = &self.layers.pages;
        let show = &self.session.read(cx).now().show;
        let names = pages.iter().filter_map(|id| show.console.get(id));
        let names: Vec<_> = names.map(|page| page.caption.clone()).collect();
        let open = pages.iter().position(|page| self.page == Some(*page)).unwrap_or(0);
        (pages.len() > 1).then(|| {
            TabBar::new("console-pages").selected_index(open).children(names).on_click(cx.listener(
                |this, index: &usize, _, cx| {
                    if let Some(page) = this.layers.pages.get(*index) {
                        this.open(*page, cx);
                    }
                },
            ))
        })
    }

    /// The open page, if it has the size of the console, as in QLC+ 5.
    pub(super) fn sized_page(&self, cx: &App) -> Option<WidgetId> {
        self.page.filter(|_| self.session.read(cx).now().is_qlc5)
    }

    /// The widgets that no frame contains. A page is none of them, but what is on the open one.
    pub(super) fn outermost<'a>(
        &'a self,
        show: &'a Show,
    ) -> impl Iterator<Item = (WidgetId, &'a Widget)> {
        let get = |id: &WidgetId| Some((*id, show.console.get(id)?));
        let top = self.layers.inside(None).iter().filter_map(get);
        top.flat_map(move |(id, widget)| match is_page(widget) {
            true if self.page != Some(id) => vec![],
            true => self.layers.inside(Some(id)).iter().filter_map(get).collect(),
            false => vec![(id, widget)],
        })
    }

    /// Everything on the screen, in pixels from the corner of the console.
    pub(super) fn extent(&self, cx: &App) -> (u32, u32) {
        let show = &self.session.read(cx).now().show;
        let ConsoleSize { width, height } = size_now(show, self.sized_page(cx));
        let least = match self.fits_by_itself(cx) && self.outermost(show).next().is_some() {
            // Empty room after the widgets would only make them smaller.
            true => (1, 1),
            false => (width, height),
        };
        self.outermost(show).fold(least, |(right, bottom), (id, widget)| {
            let (width, height) = size_of(&self.as_collapsed(id, widget));
            let end = |start: i32, length: u32| start.max(0).unsigned_abs().saturating_add(length);
            (right.max(end(widget.area.x, width)), bottom.max(end(widget.area.y, height)))
        })
    }
}

pub fn caption(widget: &Widget) -> Div {
    div().max_w_full().text_center().child(SharedString::from(widget.caption.clone()))
}

/// How high a line of text in the widget is, in pixels.
pub(super) fn line_height(own: &Around) -> u32 {
    let size = own.font.as_deref().and_then(QtFont::read).map_or(SMALL_TEXT, |font| font.size);
    (size * LINE_HEIGHT).ceil() as u32
}

/// The caption with as many lines as fit into the widget next to something else.
pub(super) fn caption_within(widget: &Widget, own: &Around, other: f32) -> Div {
    let size = own.font.as_deref().and_then(QtFont::read).map_or(SMALL_TEXT, |font| font.size);
    let room = widget.area.height as f32 - other;
    let lines = (room / (size * LINE_HEIGHT)).floor().max(1.0);
    caption(widget).line_clamp(lines as usize).text_ellipsis()
}

/// A button as it is drawn, what it is drawn on, and its colour if that is only an edge at the bottom, with the height
/// of it in pixels. Without one, the colour fills the button.
pub(super) fn button_look<'a>(
    widget: &'a Widget,
    around: &Around,
    cx: &App,
) -> (Cow<'a, Widget>, Around, Option<(Rgba, f32)>) {
    // It does not take over the colour of its frame.
    let look = colours(cx);
    let is_in_frame = around.background == look.surface;
    let plain = if is_in_frame { look.pad } else { look.pad_alone };
    let plain = Around { background: plain, ..around.clone() };
    let fills = skin(cx) == Skin::Classic || settings(cx).fills_buttons;
    let colour = widget.style.background.filter(|_| !fills && widget.style.picture.is_none());
    let Some(colour) = colour else {
        return (Cow::Borrowed(widget), plain.inside(&widget.style, true), None);
    };
    let mut drawn = widget.clone();
    drawn.style.background = None;
    // It was chosen to be read on the colour.
    let ink = legible(drawn.style.foreground.map(rgb), plain.background);
    drawn.style.foreground = drawn.style.foreground.filter(|_| ink.is_some());
    let own = plain.inside(&drawn.style, true);
    let height = (widget.area.height as f32 * EDGE).clamp(LEAST_EDGE, MOST_EDGE);
    (Cow::Owned(drawn), own, Some((rgb(colour), height)))
}

/// What is above the coloured edge of a button.
pub(super) fn face_above(edge: f32, own: &Around, cx: &App) -> Div {
    let face = div().absolute().top_0().left_0().w_full().bottom(unit(edge));
    // Without the line, a white edge cannot be told from a light button.
    let face = face.rounded(sizes(cx).radius_pad).bg(own.background);
    face.border_b_1().border_color(colours(cx).line)
}

/// The border that the user chose. As in QLC+, it is a little darker than the background, so that nobody sees
/// it on black. A raised one is thicker where its shadow would be.
pub(super) fn rim(widget: &Widget, own: &Around) -> Option<Div> {
    let line = cover().border_1().border_color(shade_of(own.background));
    match widget.style.border {
        Border::None => None,
        Border::Sunken => Some(line),
        Border::Raised => Some(line.border_b_2().border_r_2()),
    }
}

/// What the style of QLC+ draws around a widget with this background.
fn shade_of(background: Rgba) -> Rgba {
    const DARKER: f32 = 1.08 / 1.4;
    let Rgba { r, g, b, a } = background;
    Rgba { r: r * DARKER, g: g * DARKER, b: b * DARKER, a }
}

/// A small button in a widget. Its colour does not come from the theme, so it keeps it under the pointer.
fn key_button(key: impl Into<ElementId>, behind: Rgba, cx: &App) -> Button {
    let look = ButtonCustomVariant::new(cx)
        .color(behind.into())
        .foreground(colours(cx).on_console_key.into())
        .hover(behind.into())
        .active(colours(cx).edge.into());
    let button = Button::new(key).custom(look).px_0();
    button.bg(behind).border_1().border_color(colours(cx).control_line)
}

/// What is behind the name of a frame, and the colour of the name. `None` if the frame itself is behind it.
pub(super) fn header_look(
    widget: &Widget,
    frame: &core::Frame,
    own: &Around,
    cx: &App,
) -> (Option<Background>, Rgba) {
    let colours = colours(cx);
    let chosen = widget.style.foreground.map(rgb);
    let [top, bottom] = match frame.solo {
        Some(_) => [colours.solo_header, colours.solo_header_end],
        None if skin(cx) == Skin::Modern => {
            let chosen = legible(chosen, own.background);
            return (None, chosen.unwrap_or_else(|| readable_on(own.background)));
        }
        None => [colours.header, colours.header_end],
    };
    // The user chose the colour for the frame, and the label has another background.
    let chosen = [top, bottom].into_iter().fold(chosen, legible);
    let shade = linear_gradient(180.0, linear_color_stop(top, 0.0), linear_color_stop(bottom, 1.0));
    (Some(shade), chosen.unwrap_or(colours.on_header))
}

/// Without a box of its own.
fn quiet(button: Button) -> Button {
    button.bg(transparent_black()).border_color(transparent_black())
}

/// A button that is narrower has hardly room beside its caption.
const SMALL: u32 = 72;

/// How far the light of a button is from its corner, as in QLC+.
const LED_PLACE: f32 = 6.0;

fn led_side(widget: &Widget) -> f32 {
    (widget.area.width / 6).min(14) as f32
}

/// The state of a button as a small light in its corner, where QLC+ has it.
fn led(id: WidgetId, widget: &Widget, button: &core::Button, state: ButtonState, cx: &App) -> Div {
    let look = colours(cx);
    let side = led_side(widget);
    let light =
        div().absolute().left(unit(LED_PLACE)).top(unit(LED_PLACE)).size(unit(side)).rounded_full();
    let light = match colour_of(button, state, look) {
        Some(colour) => light.bg(colour).border_1().border_color(look.console_outline),
        None => light.bg(look.console_outline).border_1().border_color(look.console_off),
    };
    let light = light.id(("led", id.0 as usize)).test_support().role(Role::Status);
    let light = light.aria_toggled((state != ButtonState::Off).into());
    cover().rounded(sizes(cx).radius_pad).border_1().border_color(look.pad_line).child(light)
}

/// The state of a button. A dark line inside keeps it visible on any colour. The modern look adds a sign if
/// there is room for it.
fn border_of(
    button: &core::Button,
    state: ButtonState,
    has_room: bool,
    is_bare: bool,
    cx: &App,
) -> Div {
    let colours = colours(cx);
    let Some(colour) = colour_of(button, state, colours) else {
        return match skin(cx) {
            Skin::Classic => frame_line(colours.console_off, cx).border_2(),
            Skin::Modern => {
                cover().rounded(sizes(cx).radius_pad).border_1().border_color(colours.pad_line)
            }
        };
    };
    let inner = cover().border_1().border_color(colours.console_outline);
    // What has no colour of its own needs no help.
    let needs_line = skin(cx) == Skin::Classic || !is_bare;
    let line = frame_line(colour, cx).children(needs_line.then_some(inner));
    let sign = (has_room && skin(cx) == Skin::Modern).then(|| {
        let place = div().absolute().top_1().right_1().p(px(2.0)).rounded_full();
        let sign = Icon::new(IconName::Play).xsmall().text_color(colour);
        place.when(needs_line, |place| place.bg(colours.console_outline)).child(sign)
    });
    line.children(sign)
}

/// Nothing if the button is off.
fn colour_of(button: &core::Button, state: ButtonState, colours: &'static Colours) -> Option<Rgba> {
    let overrides = matches!(
        button.action,
        ButtonAction::Flash { force: true, .. } | ButtonAction::Flash { on_top: true, .. }
    );
    match state {
        ButtonState::Off => None,
        ButtonState::On if overrides => Some(colours.console_override),
        ButtonState::On => Some(colours.console_on),
        ButtonState::Elsewhere => Some(colours.console_elsewhere),
    }
}

fn frame_line(colour: Rgba, cx: &App) -> Div {
    cover().rounded(sizes(cx).radius_pad).border_color(colour).border_3()
}

#[cfg(test)]
mod tests {
    use gpui_kit::rgb;
    use qlcrs_core::Style;

    use super::{Around, READABLE, contrast, legible, readable_on};

    #[test]
    fn text_is_never_dark_on_dark() {
        let ground = Around {
            background: rgb(0x1a_1a1a),
            is_coloured: false,
            font: None,
            enabled: true,
            has_tooltips: true,
        };
        for background in [0x00_0000, 0x33_3333, 0x80_8080, 0x00_00ff, 0xff_0000, 0xff_ffff] {
            let own =
                ground.inside(&Style { background: Some(background), ..Style::default() }, true);
            let text = readable_on(own.background);
            assert!(contrast(text, own.background) >= READABLE, "{background:06x}");
        }
        // The text has the colour that was chosen, so the background gives way.
        let style = Style { foreground: Some(0x33_3333), ..Style::default() };
        let own = ground.inside(&style, true);
        assert!(contrast(rgb(0x33_3333), own.background) >= READABLE);
        assert_eq!(legible(Some(rgb(0x33_3333)), ground.background), None);
        assert_eq!(legible(Some(rgb(0xff_ff00)), ground.background), Some(rgb(0xff_ff00)));
    }
}
