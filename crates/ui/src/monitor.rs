//! The window with what goes out to the fixtures, as values, as light on a plan of the stage or as beams. It stays open
//! beside the main window.

mod backdrop;
mod draw;
mod lamp;
mod places;
mod plan;
mod space;
mod stage;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    Icon, IconName, Sizable as _, StyledExt as _, Theme, VirtualListScrollHandle, h_flex, v_flex,
    v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{ChannelDef, Command, Fixture, FixtureId, Monitor as Options, Show};
use qlcrs_language::tr;

use crate::app::{Redo, Undo};
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::{Session, Status};
use crate::settings::Skin;
use crate::shared::channel_mark::channel_mark;
use crate::shared::choice::{Choice, Choices, choices, show as show_choice};
use crate::shared::fader;
use crate::shared::font::{QtFont, in_font};
use crate::shared::font_dialog::pick_font;
use crate::shared::panel::{has_panels, in_window};
use crate::shared::parts::{address_of, divider, empty, number, tool, toolbar, universe_name};
use crate::theme::{colours, sizes, skin};
use space::Space;
use stage::Stage;

const CONTEXT: &str = "Monitor";
const SIZE: Size<Pixels> = size(px(1000.0), px(640.0));
const SMALLEST: Size<Pixels> = size(px(640.0), px(400.0));
/// Around everything, and between the fixtures.
const GAP: Rems = rems(0.5);
const SYMBOL: Rems = rems(1.25);
/// For values that may not be true any more.
const OLD: f32 = 0.45;

/// For the symbols of channels at 0.
const DARK: f32 = 0.35;

/// Each in a unit of the size of the font.
const COLUMN: f32 = 2.75;
const LINE: f32 = 1.4;
/// A fixture with few channels still has room for its name and address.
const NARROWEST: f32 = 12.0;

pub fn bindings() -> Vec<KeyBinding> {
    let mut all = stage::bindings();
    all.push(KeyBinding::new(main_key!("z"), Undo, Some(CONTEXT)));
    all.push(KeyBinding::new(main_key!("shift-z"), Redo, Some(CONTEXT)));
    all
}

/// Where nobody chose one, as in QLC+.
fn usual_font() -> QtFont {
    QtFont::new("Arial", 12)
}

/// Rounded up, as the monitor of QLC+ does.
fn percent(value: u8) -> u32 {
    (u32::from(value) * 100).div_ceil(255)
}

/// What does not change with the light.
struct Strip {
    id: FixtureId,
    name: SharedString,
    /// With the universe.
    place: SharedString,
    universe: usize,
    address: usize,
    channels: Vec<ChannelDef>,
}

impl Strip {
    fn new(show: &Show, id: FixtureId, fixture: &Fixture) -> Self {
        let channels = show.channels(fixture).unwrap_or_default();
        Self {
            id,
            name: fixture.name.clone().into(),
            place: address_of(fixture).into(),
            universe: fixture.universe.into(),
            address: fixture.address.into(),
            channels: channels.into_iter().cloned().collect(),
        }
    }
}

/// In pixels, because where fixtures go has to be known before they are drawn.
#[derive(Clone, Copy)]
struct Measures {
    gap: f32,
    narrowest: f32,
    column: f32,
    line: f32,
    symbol: f32,
}

impl Measures {
    fn new(font: f32, rem: Pixels) -> Self {
        let pixels = |rems: Rems| f32::from(rems.to_pixels(rem));
        Self {
            gap: pixels(GAP),
            narrowest: font * NARROWEST,
            column: (font * COLUMN).max(pixels(SYMBOL)),
            line: font * LINE,
            symbol: pixels(SYMBOL),
        }
    }

    /// The channels beside each other, and the size of the fixture with its frame.
    fn fixture(&self, channels: usize, room: f32) -> (usize, [f32; 2]) {
        let inside = room - 2.0 * self.gap;
        let columns = ((inside / self.column) as usize).clamp(1, channels.max(1));
        let width = (columns as f32 * self.column).max(self.narrowest.min(inside));
        let rows = channels.div_ceil(columns) as f32;
        let channel = self.symbol + 2.0 * self.line + self.gap;
        (columns, [width + 2.0 * self.gap, self.line + rows * channel + 2.0 * self.gap])
    }
}

/// Puts things of these widths into rows, and gives how many are in each.
fn in_rows(widths: impl Iterator<Item = f32>, gap: f32, room: f32) -> Vec<usize> {
    let mut rows: Vec<usize> = Vec::new();
    let mut used = f32::INFINITY;
    for width in widths {
        match rows.last_mut() {
            Some(row) if used + gap + width <= room => {
                *row += 1;
                used += gap + width;
            }
            _ => {
                rows.push(1);
                used = width;
            }
        }
    }
    rows
}

pub struct Monitor {
    session: Entity<Session>,
    stage: Entity<Stage>,
    space: Entity<Space>,
    /// QLC+ 4 does not know this view, so the project does not say that it is open.
    shows_space: bool,
    go_back: GoBack,
    /// Nothing is all of them. QLC+ does not save it either.
    universe: Option<u16>,
    universes: Entity<Choices<Option<u16>>>,
    /// The one that `strips` belongs to.
    show: Arc<Show>,
    /// By universe and address.
    strips: Rc<Vec<Strip>>,
    scroll: VirtualListScrollHandle,
    focus: FocusHandle,
    _subscriptions: [Subscription; 5],
}

/// Undoes or does again what the main window does with the same keys.
pub type GoBack = Rc<dyn Fn(Request, &mut App)>;

/// Opens it. The caller keeps the window, to show it again instead of a second one.
pub fn open(
    session: Entity<Session>,
    go_back: GoBack,
    cx: &mut App,
) -> Task<Result<AnyWindowHandle>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, SIZE, cx)),
        window_min_size: Some(SMALLEST),
        titlebar: Some(TitlebarOptions {
            title: Some(tr!("Fixture Monitor").into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        window.observe_window_appearance(|_, cx| crate::theme::apply(cx)).detach();
        cx.new(|cx| Monitor::new(session, go_back, window, cx))
    });
    cx.spawn(async move |_| Ok(opened.await?.0))
}

/// Changes how it shows things, which belongs to the project.
fn change(session: &Entity<Session>, cx: &mut App, set: impl FnOnce(&mut Options)) {
    session.update(cx, |session, cx| {
        let mut options = session.ahead().monitor.clone();
        set(&mut options);
        session.edit(tr!("Change the monitor").into(), vec![Command::SetMonitor(options)], cx);
    });
}

/// Otherwise, nothing here says why all lights are out.
fn dimmed_sign(session: &Entity<Session>, cx: &App) -> Option<impl IntoElement + use<>> {
    let live = &session.read(cx).now().live;
    let master = live.grand_master;
    let text = match live.blackout {
        true => tr!("Blackout is on").to_owned(),
        false if master < u8::MAX => {
            tr!("Grand master {percent}", percent = fader::percent(master))
        }
        false => return None,
    };
    let ink = if live.blackout { colours(cx).danger_ink } else { colours(cx).ink };
    let sign = div().id("monitor-dimmed").test_support().text_sm().font_semibold().text_color(ink);
    Some(sign.child(text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Dmx,
    Plan,
    Space,
}

/// Classic stays as QLC+ 4, which has no such view.
fn offers_space(cx: &App) -> bool {
    skin(cx) != Skin::Classic
}

/// Goes to the other views.
fn view_switches(
    shown: View,
    cx: &App,
    go: impl Fn(&View, &mut Window, &mut App) + 'static,
) -> Div {
    let offers_space = offers_space(cx);
    let go = Rc::new(go);
    let all = [
        (View::Dmx, "monitor-dmx", tr!("DMX View")),
        (View::Plan, "monitor-plan", tr!("2D View")),
        (View::Space, "monitor-space", tr!("3D View")),
    ];
    let all = all.into_iter().filter(move |(view, ..)| *view != View::Space || offers_space);
    if has_panels(cx) {
        let all: Vec<_> = all.collect();
        let tabs = all.iter().map(|(_, id, name)| {
            Tab::new().aria_label(*name).child(div().id(*id).test_support().child(*name))
        });
        let index = all.iter().position(|(view, ..)| *view == shown).unwrap_or_default();
        let bar = TabBar::new("monitor-views").segmented().selected_index(index).children(tabs);
        // The next view has tabs of its own, so a tab that took the focus would lose it.
        let keeps_focus = div().capture_any_mouse_down(|_, window, _| window.prevent_default());
        return keeps_focus.flex_shrink_0().child(bar.on_click(move |at, window, cx| {
            if let Some((view, ..)) = all.get(*at).filter(|(view, ..)| *view != shown) {
                go(view, window, cx);
            }
        }));
    }
    let others = all.filter(move |(view, ..)| *view != shown);
    h_flex().gap_1().children(others.map(|(view, id, name)| {
        let go = go.clone();
        Button::new(id).label(name).small().on_click(move |_, window, cx| go(&view, window, cx))
    }))
}

impl Monitor {
    fn new(
        session: Entity<Session>,
        go_back: GoBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (universes, chosen) =
            choices(Vec::new(), window, cx, |this: &mut Self, universe, _, cx| {
                this.universe = universe;
                this.fill(cx);
            });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        session.update(cx, |session, cx| session.watch_for_monitor(true, cx));
        cx.on_release(|this, cx| {
            this.session.update(cx, |session, cx| session.watch_for_monitor(false, cx));
        })
        .detach();
        let followed = cx.observe_in(&session, window, |this, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        });
        let stage = cx.new(|cx| Stage::new(session.clone(), window, cx));
        let space = cx.new(|cx| Space::new(session.clone(), window, cx));
        let left = cx.subscribe(&stage, |this, _, view, cx| this.go(*view, cx));
        let left_space = cx.subscribe(&space, |this, _, view, cx| this.go(*view, cx));
        let looks = cx.observe_global::<Theme>(|this, cx| this.follow_look(cx));
        let mut this = Self {
            stage,
            space,
            shows_space: false,
            session,
            go_back,
            universe: None,
            universes,
            show: Arc::default(),
            strips: Rc::default(),
            scroll: VirtualListScrollHandle::new(),
            focus,
            _subscriptions: [chosen, followed, left, left_space, looks],
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = &session.now().show;
        // An empty list also is the one before the first show.
        let is_first = self.universes.read(cx).selected_value().is_none();
        if Arc::ptr_eq(show, &self.show) && !is_first {
            return;
        }
        self.show = show.clone();
        let mut all: Vec<u16> = self.show.universes.keys().copied().collect();
        all.extend(self.show.fixtures.values().map(|fixture| fixture.universe));
        all.sort_unstable();
        all.dedup();
        if self.universe.is_some_and(|universe| !all.contains(&universe)) {
            self.universe = None;
        }
        let named = all.into_iter().map(|universe| Choice {
            value: Some(universe),
            title: universe_name(&self.show, universe).into(),
        });
        let every = Choice { value: None, title: tr!("All universes").into() };
        let items: Vec<_> = std::iter::once(every).chain(named).collect();
        self.universes.update(cx, |field, cx| field.set_items(items, window, cx));
        show_choice(&self.universes, &self.universe, window, cx);
        self.fill(cx);
    }

    fn fill(&mut self, cx: &mut Context<Self>) {
        let is_shown =
            |fixture: &Fixture| self.universe.is_none_or(|universe| fixture.universe == universe);
        let fixtures = self.show.fixtures.iter().filter(|(_, fixture)| is_shown(fixture));
        let mut fixtures: Vec<(&FixtureId, &Fixture)> = fixtures.collect();
        fixtures.sort_by_key(|(_, fixture)| (fixture.universe, fixture.address));
        let strips = fixtures.into_iter().map(|(id, fixture)| Strip::new(&self.show, *id, fixture));
        self.strips = Rc::new(strips.collect());
        cx.notify();
    }

    /// What is chosen, also before the engine has answered.
    fn options(&self, cx: &App) -> Options {
        self.session.read(cx).ahead().monitor.clone()
    }

    fn set(&mut self, set: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        change(&self.session, cx, set);
    }

    fn go(&mut self, view: View, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.shows_space = view == View::Space;
        self.space.update(cx, |space, cx| space.show(view == View::Space, cx));
        let shows_stage = view == View::Plan;
        if view != View::Space && self.options(cx).shows_stage != shows_stage {
            self.set(|options| options.shows_stage = shows_stage, cx);
        }
        cx.notify();
    }

    /// The look may not have the view that is open.
    fn follow_look(&mut self, cx: &mut Context<Self>) {
        if self.shows_space && !offers_space(cx) {
            self.go(self.view_of_project(cx), cx);
        }
    }

    fn view_of_project(&self, cx: &App) -> View {
        if self.options(cx).shows_stage { View::Plan } else { View::Dmx }
    }

    fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.stage.update(cx, |stage, cx| stage.finish_typing(cx));
        self.space.update(cx, |space, cx| space.finish_typing(cx));
    }

    fn undo(&mut self, request: Request, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let go_back = self.go_back.clone();
        // The main window may ask this one for something.
        cx.defer(move |cx| go_back(request, cx));
    }

    fn font(&self, cx: &App) -> QtFont {
        self.options(cx).font.as_deref().and_then(QtFont::read).unwrap_or_else(usual_font)
    }

    fn choose_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.font(cx);
        let this = cx.weak_entity();
        pick_font(tr!("Monitor font"), now.clone(), window, cx, move |font, cx| {
            if font == now {
                return;
            }
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.set(|options| options.font = Some(font.write()), cx);
            });
        });
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        type Set = fn(&mut Options, bool);
        let choice = |id: &'static str, names: [&'static str; 2], now: bool, set: Set| {
            let choose = cx.listener(move |this: &mut Self, index: &usize, _, cx| {
                this.set(|options| set(options, *index == 1), cx);
            });
            let radios = RadioGroup::horizontal(id)
                .children(names.map(|name| Radio::new(name).label(name)))
                .selected_index(Some(usize::from(now)))
                .on_change(choose);
            // Together, so that no line of a narrow window ends with the divider.
            h_flex().flex_shrink_0().gap_x_3().child(divider(cx)).child(radios)
        };
        let options = self.options(cx);
        toolbar(cx)
            .h_auto()
            .min_h(sizes(cx).row)
            .flex_wrap()
            .gap_x_3()
            .child(view_switches(
                View::Dmx,
                cx,
                cx.listener(|this, view: &View, _, cx| this.go(*view, cx)),
            ))
            .child(divider(cx))
            .child(
                tool("monitor-font", QlcIcon::Font, tr!("Font"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_font(window, cx))),
            )
            .child(choice(
                "monitor-numbers",
                [tr!("DMX Channels"), tr!("Relative Channels")],
                options.counts_in_fixture,
                |options, on| options.counts_in_fixture = on,
            ))
            .child(choice(
                "monitor-values",
                [tr!("DMX Values"), tr!("Percent Values")],
                options.is_in_percent,
                |options, on| options.is_in_percent = on,
            ))
            .child(div().flex_1())
            .children(dimmed_sign(&self.session, cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Universe")))
                    .child(div().id("monitor-universe").test_support().w(rems(13.0)).child(
                        Select::new(&self.universes).small().accessibility_label(tr!("Universe")),
                    )),
            )
    }

    fn channels(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.strips.is_empty() {
            let text = match self.show.fixtures.is_empty() {
                true => tr!("No fixtures"),
                false => tr!("No fixtures in this universe"),
            };
            return empty(text, None, cx).flex_1().into_any_element();
        }
        let rem = window.rem_size();
        let options = self.options(cx);
        let font = self.font(cx);
        let measures = Measures::new(font.size, rem);
        // The scroll bar needs some of it, too.
        let around = f32::from(crate::theme::sizes(cx).page_gap.to_pixels(rem)) * 2.0;
        let room = f32::from(window.viewport_size().width) - 4.0 * measures.gap - around;
        let sizes: Vec<_> =
            self.strips.iter().map(|it| measures.fixture(it.channels.len(), room)).collect();
        let rows = in_rows(sizes.iter().map(|(_, [width, _])| *width), measures.gap, room);
        let rows: Vec<_> = rows
            .into_iter()
            .scan(0, |end, count| {
                *end += count;
                Some(*end - count..*end)
            })
            .collect();
        let heights = rows.iter().map(|row| {
            let height = sizes[row.clone()].iter().fold(0.0, |most: f32, it| most.max(it.1[1]));
            size(px(0.0), px(height + measures.gap))
        });
        let heights = Rc::new(heights.collect::<Vec<_>>());
        let strips = self.strips.clone();
        let list = v_virtual_list(cx.entity(), "monitor", heights, move |this, range, _, cx| {
            let row = |row: &std::ops::Range<usize>| {
                let fixtures = row.clone().map(|it| {
                    this.strip(&strips[it], sizes[it], measures, &options, cx).into_any_element()
                });
                h_flex().items_start().px(px(measures.gap)).gap(px(measures.gap)).children(fixtures)
            };
            rows[range].iter().map(row).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.scroll).size_full().pt(px(measures.gap));
        let list = div().flex_1().min_h_0().relative().child(list).vertical_scrollbar(&self.scroll);
        in_font(list, &font, px(font.size)).into_any_element()
    }

    fn strip(
        &self,
        strip: &Strip,
        (columns, [width, height]): (usize, [f32; 2]),
        measures: Measures,
        options: &Options,
        cx: &App,
    ) -> Div {
        let frame = self.session.read(cx).latest_frames().get(strip.universe);
        let id = strip.id.0 as usize;
        let colours = colours(cx);
        let Measures { gap, column, line, symbol, .. } = measures;
        let channels = strip.channels.iter().enumerate().map(|(offset, channel)| {
            let address = strip.address + offset;
            let value = frame.and_then(|frame| frame.get(address)).copied();
            let shown = match value {
                // Nothing came yet.
                None => "–".into(),
                Some(value) if options.is_in_percent => percent(value).to_string(),
                Some(value) => value.to_string(),
            };
            let place = 1 + if options.counts_in_fixture { offset } else { address };
            let about: SharedString = channel.name.clone().into();
            let text = |text: String| number(text).h(px(line)).line_height(px(line));
            v_flex()
                .id(("monitor-channel", id * 512 + offset))
                .test_support()
                .role(Role::Label)
                .aria_label(tr!("{about}, channel {place}, value {shown}", about, place, shown))
                .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
                .w(px(column))
                .h(px(symbol + 2.0 * line + gap))
                .pt(px(gap))
                .items_center()
                .child(
                    div()
                        .h(px(symbol))
                        // So that what is lit is found at once.
                        .when(value == Some(0), |mark| mark.opacity(DARK))
                        .child(channel_mark(channel, cx)),
                )
                .child(text(place.to_string()).text_color(colours.ink_muted))
                .child(
                    text(shown)
                        .font_semibold()
                        .when(value == Some(0), |text| text.text_color(colours.ink_muted)),
                )
        });
        // Not wrapped by the layout, which would count pixels in another way than the height.
        let mut channels = channels.peekable();
        let mut lines = Vec::new();
        while channels.peek().is_some() {
            lines.push(h_flex().children(channels.by_ref().take(columns).collect::<Vec<_>>()));
        }
        let name = strip.name.clone();
        v_flex()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .p(px(gap))
            .rounded(sizes(cx).radius_sm)
            .bg(colours.raised)
            .child(
                h_flex()
                    .id(("monitor-fixture", id))
                    .test_support()
                    .h(px(line))
                    .line_height(px(line))
                    .gap(px(gap))
                    .child(div().flex_1().min_w_0().truncate().font_semibold().child(name.clone()))
                    .child(number(strip.place.clone()).text_color(colours.ink_muted))
                    .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx)),
            )
            .child(v_flex().children(lines))
    }
}

impl Render for Monitor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_connected = self.session.read(cx).status == Status::Connected;
        let view = if self.shows_space { View::Space } else { self.view_of_project(cx) };
        let colours = colours(cx);
        v_flex()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(Request::Undo, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.undo(Request::Redo, cx)))
            .relative()
            .size_full()
            .bg(colours.ground)
            .text_color(colours.ink)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .when(!is_connected, |channels| channels.opacity(OLD))
                    .child(match view {
                        View::Dmx => {
                            let (tools, channels) = (self.tools(cx), self.channels(window, cx));
                            in_window(tools, channels, None, cx).into_any_element()
                        }
                        View::Plan => self.stage.clone().into_any_element(),
                        View::Space => self.space.clone().into_any_element(),
                    }),
            )
            .children((!is_connected).then(|| {
                // Above the rest, which stays where it is.
                h_flex()
                    .absolute()
                    .bottom_0()
                    .w_full()
                    .p_2()
                    .gap_2()
                    .text_sm()
                    .bg(colours.danger_soft)
                    .text_color(colours.danger_ink)
                    .child(Icon::new(IconName::TriangleAlert).small())
                    .child(tr!("No connection to the engine. These are the last values."))
            }))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{Measures, in_rows, percent};

    #[test]
    fn fixtures_fill_the_rows_one_after_the_other() {
        assert_eq!(in_rows([40.0, 50.0, 10.0, 200.0, 5.0].into_iter(), 10.0, 100.0), [2, 1, 1, 1]);
        assert!(in_rows(std::iter::empty(), 10.0, 100.0).is_empty());
    }

    #[test]
    fn a_fixture_is_never_wider_than_the_window() {
        let measures = Measures::new(13.0, px(16.0));
        let (columns, [width, low]) = measures.fixture(4, 600.0);
        assert_eq!(columns, 4);
        let (columns, [wide, high]) = measures.fixture(40, 600.0);
        assert!(columns < 40 && wide <= 600.0 && high > low && width < wide);
        assert_eq!(measures.fixture(0, 600.0).0, 1);
    }

    /// 128 is 50.2, and every lit channel is above 0.
    #[test]
    fn percent_is_rounded_up() {
        assert_eq!([0, 1, 128, 254, 255].map(percent), [0, 1, 51, 100, 100]);
    }
}
