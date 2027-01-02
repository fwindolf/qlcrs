//! The bar of the modern look: the project, the areas as tabs, and what stops the light. Everything else that belongs
//! to the whole window is in the menu of the project.

use super::*;
use gpui_kit::component::ElementExt as _;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::popover::Popover;

use crate::functions::inspector::has_inspector;
use crate::shared::parts::{menu_line, menu_row};
use crate::shared::spot::{Spot, Spotted as _};
use crate::theme::Colours;

/// Below this width, only the page that is open has a name.
const NAMED: Pixels = px(1240.0);
/// Of the name of the project, in a wide window and in others. A longer one is cut, and readable in the tooltip.
const WIDEST: [Rems; 2] = [rems(13.0), rems(8.0)];
/// A window with room for a long name.
const WIDE: Pixels = px(1600.0);

/// Of the open area, in the group of all.
const AROUND_AREAS: Rems = rems(0.1875);

/// How much of the areas the bar has room for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Names,
    /// Only the page that is open has its name.
    Icons,
    Menu,
}

impl App {
    pub(super) fn modern_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let roomy = window.viewport_size().width >= NAMED;
        let operating = self.session.read(cx).now().live.operating;
        let title = if operating { colours(cx).operate_bar.into() } else { cx.theme().title_bar };
        let (this, width) = (cx.weak_entity(), self.areas_width);
        let shown = self.shown_areas(window, cx);
        let [stop, fade, blackout] = self.emergency(window, cx);
        let Colours { bar_control, line, .. } = *colours(cx);
        let (height, radius) = (sizes(cx).bar_tool, cx.theme().radius);
        let group = move || h_flex().h(height).flex_shrink_0().rounded(radius).bg(bar_control);
        let between = || div().w(px(1.0)).h_4().flex_shrink_0().bg(line);
        let [undo, redo] = self.history_tools(cx);
        let file = group()
            .child(self.save_tool(cx))
            .child(between())
            .child(h_flex().child(undo).child(between()).child(redo).spot(Spot::History));
        // As wide as what is beside the work, and above it.
        let is_above = has_inspector(window, cx);
        let show = group()
            .when(is_above, |it| it.flex_1().min_w_0())
            .child(
                h_flex()
                    .when(is_above, |it| it.flex_1().min_w_0())
                    .child(
                        self.search_tool(roomy, !is_above, cx)
                            .when(is_above, |it| it.flex_1().min_w_0().px_2()),
                    )
                    .spot(Spot::Search),
            )
            .child(between())
            .child(h_flex().child(stop).child(fade).spot(Spot::Stop))
            .child(between())
            .child(div().child(blackout).spot(Spot::Blackout));
        h_flex()
            .h(sizes(cx).bar)
            .flex_shrink_0()
            .px(sizes(cx).page_gap)
            .gap(sizes(cx).page_gap)
            .bg(title)
            .child(
                group()
                    .on_key_down(cx.listener(Self::tour_key))
                    .child(self.project_menu(window, cx))
                    .spot(Spot::Project),
            )
            .child(file)
            .child(
                h_flex()
                    .id("areas")
                    .role(Role::TabList)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .on_prepaint(move |bounds, _, cx| {
                        if width != Some(bounds.size.width) {
                            let this = this.clone();
                            // Nobody is told of a change while the window is drawn.
                            cx.defer(move |cx| {
                                _ = this.update(cx, |this, cx| {
                                    this.areas_width = Some(bounds.size.width);
                                    cx.notify();
                                });
                            });
                        }
                    })
                    .map(|areas| match shown {
                        Shown::Menu => {
                            areas.child(div().child(self.areas_menu(cx)).spot(Spot::Areas))
                        }
                        _ => areas.child(
                            group()
                                .p(AROUND_AREAS)
                                .children(self.tabs(shown == Shown::Names, cx))
                                .spot(Spot::Areas),
                        ),
                    }),
            )
            .children(self.master(window, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap(sizes(cx).page_gap)
                    .when(is_above, |it| it.w(sizes(cx).inspector))
                    .child(show)
                    .child(
                        div()
                            .flex_shrink_0()
                            .child(self.mode_switch(cx).when(!operating, |button| button.primary()))
                            .spot(Spot::Mode),
                    ),
            )
    }

    fn shown_areas(&self, window: &Window, cx: &gpui_kit::App) -> Shown {
        let Some(room) = self.areas_width else { return Shown::Names };
        let rem = window.rem_size();
        let mut font = window.text_style();
        // The widest that a name gets.
        font.font_weight = FontWeight::MEDIUM;
        let measure = |text: &str| {
            let run = font.to_run(text.len());
            let text = SharedString::from(text.to_owned());
            window.text_system().shape_line(text, rem * 0.875, &[run], None).width
        };
        let live = self.session.read(cx).now();
        let count_held = live.simple_desk.values.len();
        // The signs behind the names.
        let mut signs = px(0.0);
        if problems(live) > 0 {
            signs += rem * 1.5;
        }
        if live.simple_desk.playbacks.values().any(|it| it.cue.is_some()) {
            signs += rem * 1.5;
        }
        let pages = || Page::ALL.into_iter().filter(|page| !self.is_detached(*page));
        let count = pages().count() as f32;
        let (mut names, mut widest) = (px(0.0), px(0.0));
        for page in pages() {
            let width = measure(translate(page.look().0));
            (names, widest) = (names + width, widest.max(width));
        }
        let held = |text: String| if count_held > 0 { measure(&text) + rem * 0.5 } else { px(0.0) };
        let around = AROUND_AREAS.to_pixels(rem) * 2.0 + signs;
        let all = names + held(tr!("{held} held", held = count_held)) + rem * 1.5 * count;
        // Each has its icon, and the open one both.
        let small = widest + held(count_held.to_string()) + rem * 2.25 * count;
        match room {
            room if all + around <= room => Shown::Names,
            room if small + around <= room => Shown::Icons,
            _ => Shown::Menu,
        }
    }

    /// All areas behind the name of the open one.
    fn areas_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let app = cx.entity();
        let pages: Vec<_> = Page::ALL.into_iter().filter(|page| !self.is_detached(*page)).collect();
        let now = self.page;
        let colours = colours(cx);
        let live = self.session.read(cx).now();
        let (waiting, held) = (problems(live), live.simple_desk.values.len());
        let plays = live.simple_desk.playbacks.values().any(|it| it.cue.is_some());
        let warning = || Icon::new(IconName::TriangleAlert).xsmall().text_color(colours.danger_ink);
        let waits = tr!("Needs attention: {waiting}", waiting);
        let warned = (waiting > 0).then(|| {
            let sign = div().id("needs-attention").test_support().child(warning());
            sign.tooltip(move |window, cx| Tooltip::new(waits.clone()).build(window, cx))
        });
        let count = (held > 0).then(|| {
            let sign = div().id("held").child(number(held.to_string()));
            sign.text_color(colours.edit_ink)
                .tooltip(move |window, cx| Tooltip::new(tr!("{held} held", held)).build(window, cx))
        });
        Button::new("areas-menu")
            .ghost()
            .label(translate(now.look().0))
            .children(warned)
            .children(plays.then(|| play_sign(colours)))
            .children(count)
            .child(Icon::new(IconName::ChevronDown).small())
            .dropdown_menu(move |menu, _, _| {
                pages.iter().fold(menu, |menu, &page| {
                    let app = app.clone();
                    let name = translate(page.look().0);
                    let name = match page {
                        Page::Desk if held > 0 => tr!("{name}, {held} held", name, held),
                        _ => name.into(),
                    };
                    let item = PopupMenuItem::new(name).checked(page == now);
                    let item = match page {
                        Page::Devices if waiting > 0 => item.icon(warning()),
                        Page::Desk if plays => item.icon(play_sign(colours)),
                        _ => item,
                    };
                    menu.item(item.on_click(move |_, window, cx| {
                        app.update(cx, |app, cx| app.show_page(page, window, cx));
                    }))
                })
            })
    }

    fn project_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (app, set) = (cx.entity(), cx.weak_entity());
        let name = self.name(cx);
        let unsaved = self.session.read(cx).has_unsaved();
        let colours = colours(cx);
        let button = Button::new("project")
            .ghost()
            .h(sizes(cx).bar_tool)
            .max_w(WIDEST[usize::from(window.viewport_size().width < WIDE)])
            .tooltip(name.clone())
            .child(div().min_w_0().truncate().font_semibold().child(name))
            .when(unsaved, |button| {
                let dot = div().id("unsaved").test_support().role(Role::Image);
                button.child(
                    dot.aria_label(tr!("Not saved"))
                        .flex_shrink_0()
                        .size_2()
                        .rounded_full()
                        .bg(cx.theme().primary)
                        .tooltip(|window, cx| Tooltip::new(tr!("Not saved")).build(window, cx)),
                )
            })
            .child(Icon::new(IconName::ChevronDown).small().text_color(colours.ink_muted));
        Popover::new("project-menu")
            .p_2()
            .trigger(button)
            .open(self.is_menu_open)
            .on_open_change(move |&open, _, cx| {
                _ = set.update(cx, |this, cx| {
                    this.is_menu_open = open;
                    cx.notify();
                });
            })
            .content(move |_, window, cx| app.update(cx, |this, cx| this.project_tools(window, cx)))
    }

    fn project_tools(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let [new, open] = self.open_tools(cx);
        let files = [
            menu_row(new, tr!("New")).into_any_element(),
            h_flex()
                .child(menu_row(open, tr!("Open")).flex_1().w_auto())
                .child(self.recent(cx))
                .into_any_element(),
            menu_row(self.save_as_tool(cx), translate(SAVE_AS)).into_any_element(),
        ];
        let [monitor, address, screen] = self.tools(cx);
        let [function, console] = self.live_edit(cx);
        let row = |tool, name| div().child(menu_row(tool, name));
        v_flex()
            .w(rems(20.0))
            .spot(Spot::Menu)
            .child(v_flex().children(files).spot(Spot::Files))
            .child(menu_line(cx))
            .child(row(monitor, translate(MONITOR)).spot(Spot::Monitor))
            .child(row(address, translate(ADDRESS_TOOL)).spot(Spot::AddressTool))
            .child(row(screen, translate(FULL_SCREEN)).spot(Spot::FullScreen))
            .child(menu_line(cx))
            .child(
                v_flex()
                    .child(menu_row(self.dump_tool(cx), translate(DUMP)))
                    .child(menu_row(function, translate(LIVE_EDIT)))
                    .child(menu_row(console, translate(LIVE_EDIT_CONSOLE)))
                    .spot(Spot::Live),
            )
            .child(menu_line(cx))
            .child(menu_row(self.tour_tool(cx), translate(TOUR)))
            .map(|menu| match has_inspector(window, cx) {
                true => menu
                    .child(menu_row(self.settings_tool(cx), tr!("Settings")))
                    .child(row(self.manual_tool(cx), tr!("Manual of QLC+")).spot(Spot::Manual)),
                false => menu.child(
                    h_flex()
                        .gap_1()
                        .child(theme_switch(cx))
                        .child(look_menu(cx))
                        .child(div().child(help_menu(cx)).spot(Spot::Manual)),
                ),
            })
    }

    fn settings_tool(&self, cx: &mut Context<Self>) -> Button {
        let chapter = match self.session.read(cx).now().live.operating {
            true => Chapter::Look,
            false => Chapter::Console,
        };
        tool("preferences-tool", QlcIcon::Maintenance, tr!("Settings"), true).on_click(
            cx.listener(move |this, _, window, cx| this.show_settings(chapter, window, cx)),
        )
    }

    fn manual_tool(&self, cx: &mut Context<Self>) -> Button {
        let keys = (&OpenManual as &dyn Action, CONTEXT);
        command("manual", QlcIcon::Help, tr!("Manual of QLC+"), keys, true).on_click(cx.listener(
            |this, _, _, cx| {
                this.close_menu(cx);
                this.open_manual(cx);
            },
        ))
    }

    fn search_tool(&self, roomy: bool, shows_key: bool, cx: &mut Context<Self>) -> Button {
        let tool = Button::new("find")
            .icon(IconName::Search)
            .tooltip(tr!("Search"))
            .accessibility_label(tr!("Search"))
            .h(sizes(cx).bar_tool)
            .ghost()
            .on_click(cx.listener(|this, _, window, cx| this.find(window, cx)));
        match roomy {
            true => {
                let key = Keystroke::parse(main_key!("k"))
                    .ok()
                    .filter(|_| shows_key && self.finds_by_key(cx));
                tool.label(tr!("Search")).children(key.map(Kbd::new))
            }
            false => tool,
        }
    }
}
