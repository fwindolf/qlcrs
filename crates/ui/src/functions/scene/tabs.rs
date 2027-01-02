//! What the editor shows: a list, the faders of channel groups, and those of the fixtures, side by side
//! or with a tab for each.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, h_virtual_list};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::FixtureId;
use qlcrs_language::{count, tr};

use super::{SceneEditor, View, has_table};
use crate::icons::QlcIcon;
use crate::settings::{change, settings};
use crate::shared::parts::switch;
use crate::theme::{colours, sizes};

/// How wide the tab of a fixture can be, in rems.
const NARROWEST_TAB: f32 = 5.0;
const WIDEST_TAB: f32 = 20.0;
const TAB_PADDING: f32 = 0.75;

/// As wide as the name of the fixture, because many differ only at the end.
fn width_of(name: &str, window: &Window) -> Pixels {
    let (style, rem) = (window.text_style(), window.rem_size());
    let run = style.to_run(name.len());
    let size = style.font_size.to_pixels(rem);
    // A name of a file can have any characters, and a line has to stay one.
    let name = name.replace(['\n', '\r'], " ");
    let line = window.text_system().shape_line(name.into(), size, &[run], None);
    let width = line.width().ceil() + rems(2.0 * TAB_PADDING).to_pixels(rem) + px(1.0);
    width.clamp(rems(NARROWEST_TAB).to_pixels(rem), rems(WIDEST_TAB).to_pixels(rem))
}

impl SceneEditor {
    fn has_tabs(&self, cx: &App) -> bool {
        self.session.read(cx).scene_tools.has_tabs
    }

    /// The fixture whose tab is open.
    pub(super) fn tab(&self, cx: &App) -> Option<FixtureId> {
        if self.view != View::Fixtures || !self.has_tabs(cx) {
            return None;
        }
        let fixtures = self.fixtures(cx);
        self.session
            .read(cx)
            .scene_tools
            .open
            .filter(|id| fixtures.contains(id))
            .or(fixtures.first().copied())
    }

    /// The fixtures that the tools are for: that of the open tab, or else the selected ones.
    pub(super) fn chosen(&self, cx: &App) -> BTreeSet<FixtureId> {
        self.tab(cx).map_or_else(|| self.selected.clone(), |id| BTreeSet::from([id]))
    }

    /// As in QLC+, there is no tab for channel groups without any.
    pub(super) fn views(&self, cx: &App) -> Vec<(View, &'static str)> {
        let fixtures = if self.has_tabs(cx) { tr!("Fixtures") } else { tr!("All fixtures") };
        let groups =
            (!self.group_ids(cx).is_empty()).then_some((View::Groups, tr!("Channels Groups")));
        let (first, fixtures) = match has_table(cx) {
            true if self.has_tabs(cx) => (tr!("Table"), fixtures),
            true => (tr!("Table"), tr!("Faders")),
            false => (tr!("General"), fixtures),
        };
        let first = [(View::General, first)].into_iter();
        first.chain(groups).chain([(View::Fixtures, fixtures)]).collect()
    }

    pub(super) fn show_view(
        &mut self,
        view: View,
        fixture: Option<FixtureId>,
        cx: &mut Context<Self>,
    ) {
        self.take_typed(None, cx);
        let before = self.tab(cx);
        self.view = view;
        if has_table(cx) {
            self.session.update(cx, |session, _| {
                session.scene_tools.shows_faders = view == View::Fixtures;
            });
        }
        if fixture.is_some() {
            self.session.update(cx, |session, _| session.scene_tools.open = fixture);
        }
        if self.tab(cx) != before {
            self.scroll.set_offset(Point::default());
            // Nobody sees them any more, and copying would still take them.
            self.picked.clear();
        }
        let place = self.fixtures(cx).iter().position(|id| Some(*id) == self.tab(cx));
        if let Some(place) = place {
            self.tabs_scroll.scroll_to_item(place, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Opens the next tab. After the last one comes the first one, as in QLC+.
    pub fn turn_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        let mut all: Vec<_> = self.views(cx).into_iter().map(|(view, _)| (view, None)).collect();
        if self.has_tabs(cx) {
            let fixtures = self.fixtures(cx);
            if !fixtures.is_empty() {
                all.pop();
                all.extend(fixtures.into_iter().map(|id| (View::Fixtures, Some(id))));
            }
        }
        let now = (self.view, self.tab(cx));
        let at = all.iter().position(|tab| *tab == now).unwrap_or(0);
        let (view, fixture) = all[(at + if forward { 1 } else { all.len() - 1 }) % all.len()];
        self.show_view(view, fixture, cx);
    }

    pub(super) fn tabs_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let has_tabs = self.has_tabs(cx);
        let name = tr!("A tab for each fixture");
        let each = switch("fixture-tabs", QlcIcon::Tabs, name, true, has_tabs, cx);
        each.on_click(cx.listener(|this, _, _, cx| {
            this.session.update(cx, |session, _| {
                let has_tabs = &mut session.scene_tools.has_tabs;
                *has_tabs = !*has_tabs;
            });
            // Goes on with the fixture that somebody works on.
            let fixture = this.selected.first().copied();
            this.show_view(View::Fixtures, fixture, cx);
        }))
    }

    /// What lights heads stands at the far end, where no second click on a function of the tree can hit it.
    pub(super) fn tab_line(
        &self,
        title: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let views = self.views(cx);
        let index = views.iter().position(|(view, _)| *view == self.view).unwrap_or(0);
        let picked = self.picked.first().and_then(|(id, _)| self.show(cx).fixtures.get(id));
        let selected = match picked {
            Some(fixture) => {
                let channels = count!(self.picked.len(), "{count} channel", "{count} channels");
                Some(tr!("{channels} of {name} selected", channels, name = fixture.name))
            }
            None => (!self.selected.is_empty() && self.tab(cx).is_none()).then(|| {
                tr!(
                    "{fixtures} selected",
                    fixtures = count!(self.selected.len(), "{count} fixture", "{count} fixtures")
                )
            }),
        };
        // It takes only what is left and is always there, so that the faders stay where they are when somebody
        // selects something.
        let selected = selected.map(SharedString::from);
        let full = selected.clone();
        let selected = div()
            .id("selected")
            .flex_1()
            .min_w_0()
            .max_w(rems(16.0))
            .truncate()
            .children(selected)
            .when_some(full, |text, full| {
                text.tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
            });
        let selected = selected.text_sm().text_color(colours(cx).ink_muted);
        let names: Vec<_> = views.iter().map(|(_, name)| *name).collect();
        let bar = TabBar::new("scene-views").segmented().selected_index(index).children(names);
        let bar = bar.on_click(cx.listener(move |this, index: &usize, _, cx| {
            let view = views[*index].0;
            let fixture = this.selected.first().copied().filter(|_| this.view != view);
            this.show_view(view, fixture, cx);
        }));
        h_flex()
            .px_2()
            .pt_2()
            .gap_x_3()
            .gap_y_1()
            .flex_wrap()
            // The table has the same beside it, with the values.
            .children((!self.is_table(cx)).then(|| self.aspects(cx)))
            .child(bar)
            .child(h_flex().gap_1().children(self.group_buttons(cx)))
            .children(title.map(|title| div().flex_1().min_w(rems(14.0)).child(title)))
            .children((self.view == View::Fixtures).then(|| {
                Checkbox::new("hide-unused")
                    .label(tr!("Hide unused channels"))
                    .checked(settings(cx).hides_unused_channels)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.take_typed(None, cx);
                        this.kept.clear();
                        change(cx, |settings| settings.hides_unused_channels = *on);
                        cx.notify();
                    }))
            }))
            .child(selected)
            .child(h_flex().ml_auto().flex_shrink_0().children(self.light_tools(cx)))
    }

    pub(super) fn fixture_tabs(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let open = self.tab(cx)?;
        let fixtures = Rc::new(self.fixtures(cx));
        let show = self.show(cx).clone();
        let widths = fixtures.iter().map(|id| {
            let name = show.fixtures.get(id).map_or("", |fixture| &fixture.name);
            size(width_of(name, window), px(0.0))
        });
        let widths = Rc::new(widths.collect::<Vec<_>>());
        let list = h_virtual_list(cx.entity(), "tabs", widths, move |_, range, _, cx| {
            let tab = |id: &FixtureId| {
                let (id, on) = (*id, *id == open);
                let name = SharedString::from(show.fixtures.get(&id)?.name.clone());
                let (full, look) = (name.clone(), colours(cx));
                let tab = h_flex()
                    .id(("fixture-tab", id.0 as usize))
                    .role(Role::Tab)
                    .aria_label(name.clone())
                    .aria_selected(on)
                    .tab_index(0)
                    .test_support()
                    .size_full()
                    .px(rems(TAB_PADDING))
                    .justify_center()
                    .border_b_2()
                    .border_color(if on { look.edit_ink } else { look.line })
                    .when(on, |tab| tab.bg(look.edit_soft).text_color(look.edit_ink))
                    .when(!on, |tab| tab.hover(|style| style.bg(look.hover)))
                    .focus_visible(|style| style.border_2().border_color(look.edit_ink))
                    .child(div().min_w_0().truncate().child(name))
                    .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx));
                Some(tab.on_click(cx.listener(move |this, _, _, cx| {
                    this.show_view(View::Fixtures, Some(id), cx);
                })))
            };
            fixtures[range].iter().filter_map(tab).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.tabs_scroll).size_full();
        let list = div().h(sizes(cx).control).child(list);
        let across = self.tabs_scroll.clone();
        let has_more = across.max_offset().x > px(1.0);
        let all = div().id("fixture-tabs-across").relative().flex_shrink_0().px_2().pt_2();
        let all = all.child(list).on_scroll(move |event, window, cx| {
            let delta = event.delta.pixel_delta(window.line_height());
            if delta.x.is_zero() && !event.modifiers.shift {
                let offset = across.offset();
                let x = (offset.x + delta.y).max(-across.max_offset().x).min(px(0.0));
                across.set_offset(point(x, offset.y));
                window.refresh();
                cx.stop_propagation();
            }
        });
        // Leaves room for the scrollbar below.
        Some(all.when(has_more, |all| all.pb_4().horizontal_scrollbar(&self.tabs_scroll)))
    }
}
