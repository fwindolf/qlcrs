//! How a scene is arranged in the modern look if there is room: the fixtures, the faders for the selected ones
//! below, and their colour and position on the right.

use gpui_kit::assets::IconName;
use gpui_kit::component::tab::TabBar;

use super::*;
use crate::functions::inspector::has_inspector;
use crate::shared::panel::panel;
use crate::shared::spot::{Spot, Spotted as _};

/// The faders, and the most that they take of a low window.
const BAND: Rems = rems(18.0);
const MOST: f32 = 0.45;

type Act = fn(&mut SceneEditor, &mut Context<SceneEditor>);

impl SceneEditor {
    /// Something else is on the same page, so there is no room for panels of its own.
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The editor of the steps arranges their values.
        if !matches!(self.edited, Edited::Scene(_)) {
            return;
        }
        let has_room = has_inspector(window, cx);
        self.is_wide = has_room && !self.stands_beside;
        self.has_inspector_elsewhere = has_room && self.stands_beside;
        let shows_label = !has_room;
        self.name.update(cx, |name, cx| name.show_label(shows_label, cx));
        cx.notify();
    }

    /// Whether it consists of panels already.
    pub fn is_wide(&self) -> bool {
        self.is_wide
    }

    pub(super) fn wide(
        &self,
        content: AnyElement,
        shows_fades: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_overview = self.is_overview(cx);
        let work = v_flex()
            .size_full()
            .child(self.head(cx))
            .when(shows_fades, |all| all.child(self.speeds.clone()))
            .children(self.sets_bar(cx))
            .children((!is_overview).then(|| self.fader_tools(cx)))
            .children(self.fixture_tabs(window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .child(self.follow_drag(cx));
        if !is_overview || self.fixtures(cx).is_empty() {
            return panel(work, cx).into_any_element();
        }
        let most = window.viewport_size().height * MOST;
        let band = BAND.to_pixels(window.rem_size()).min(most);
        let band = panel(self.band(window, cx), cx).h(band).flex_shrink_0();
        let about = self.inspector(window, cx).into_any_element();
        let left = v_flex()
            .size_full()
            .gap(sizes(cx).page_gap)
            .child(panel(work, cx).flex_1().min_h_0().spot(Spot::SceneFixtures))
            .child(band);
        div()
            .flex()
            .size_full()
            .gap(sizes(cx).page_gap)
            .child(div().flex_1().min_w_0().child(left))
            .child(panel(about, cx).w(sizes(cx).inspector).flex_shrink_0())
            .into_any_element()
    }

    fn head(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .p_2()
            .gap_x_2()
            .gap_y_1()
            .child(div().flex_1().min_w(rems(10.0)).child(self.name.clone()))
            .child(div().child(self.view_tabs(cx)).spot(Spot::SceneViews))
            .child(h_flex().gap_1().children(self.group_buttons(cx)).spot(Spot::SelectionGroups))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_1()
                    .children(self.light_tools(cx))
                    .children(self.speeds_tool(cx))
                    .child(self.blind_tool(cx))
                    .children(self.chaser_tool(cx))
                    .child(div().child(self.more_menu(cx)).spot(Spot::SceneMore)),
            )
    }

    /// What only the faders of all fixtures need.
    fn fader_tools(&self, cx: &mut Context<Self>) -> Div {
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .px_2()
            .gap_1()
            .child(self.aspects(cx))
            .child(self.colour_tool(cx))
            .children(self.central_tool(cx))
            .child(self.position_tool(cx))
            .child(self.tabs_tool(cx))
            .children((self.view == View::Fixtures).then(|| self.unused_tick(cx)))
            .child(div().ml_2().flex_1().min_w_0().child(self.selected_text(cx)))
    }

    /// What is needed less often.
    fn more_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_copy = self.to_copy(cx).is_some_and(|channels| !channels.is_empty());
        let can_paste = self.copied(cx).is_some() && !self.chosen(cx).is_empty();
        let can_tick = !self.scope(cx).is_empty();
        let entries: [(&'static str, bool, Act); 5] = [
            (tr!("Copy the values of the selected fixture"), can_copy, |this, cx| this.copy(cx)),
            (tr!("Paste values to the selected fixtures"), can_paste, |this, cx| this.paste(cx)),
            (tr!("Copy the values to all fixtures"), can_copy, |this, cx| this.copy_to_all(cx)),
            (tr!("Enable all channels"), can_tick, |this, cx| this.tick_all(true, cx)),
            (tr!("Disable all channels"), can_tick, |this, cx| this.tick_all(false, cx)),
        ];
        let (this, name) = (cx.entity(), tr!("More"));
        let button = Button::new("more-scene").ghost().icon(IconName::Ellipsis).tooltip(name);
        button.accessibility_label(name).dropdown_menu(move |menu, _, _| {
            entries.into_iter().fold(menu, |menu, (name, can, act)| {
                let this = this.clone();
                menu.item(
                    PopupMenuItem::new(name)
                        .disabled(!can)
                        .on_click(move |_, _, cx| this.update(cx, act)),
                )
            })
        })
    }

    pub(super) fn view_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let views = self.views(cx);
        let index = views.iter().position(|(view, _)| *view == self.view).unwrap_or(0);
        let names: Vec<_> = views.iter().map(|(_, name)| *name).collect();
        let bar = TabBar::new("scene-views").segmented().selected_index(index).children(names);
        bar.on_click(cx.listener(move |this, index: &usize, _, cx| {
            let view = views[*index].0;
            let fixture = this.selected.first().copied().filter(|_| this.view != view);
            this.show_view(view, fixture, cx);
        }))
    }
}
