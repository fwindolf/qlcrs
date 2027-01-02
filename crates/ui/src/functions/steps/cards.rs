//! The steps as cards below the timeline of a show, in the modern look: what light each makes and how long.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _, h_flex,
    h_virtual_list, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::FOREVER;
use qlcrs_language::{count, tr, translate};

use super::rules::Part;
use super::shape::{Shape, places};
use super::table::Cell;
use super::{CARDS, CHOICES, Choice, StepsEditor};
use crate::icons::QlcIcon;
use crate::shared::duration;
use crate::shared::marking::Marked;
use crate::shared::order::Towards;
use crate::shared::parts::{divider, focus_ring, number};
use crate::theme::{colours, sizes};

/// In rems.
const LEAST: f32 = 6.5;
const HEIGHT: f32 = 5.5;
const PICTURE: f32 = 2.5;
const ADD: f32 = 3.5;
const GAP: f32 = 0.5;
/// Around the cards on each side.
const AROUND: f32 = 0.75;

impl StepsEditor {
    /// The name, the order and the tools, above the cards.
    pub(super) fn with_cards(
        &self,
        list: Div,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let icon = if self.values.is_some() { QlcIcon::Sequence } else { QlcIcon::Chaser };
        let steps = self.steps.list.len();
        let time = (0..steps).map(|step| self.steps.time(Some(step), Part::Duration).unwrap_or(0));
        let time = time.fold(0, duration::add);
        let steps = count!(steps, "{count} step", "{count} steps");
        let about = match time {
            0 | FOREVER => steps,
            time => tr!("{steps}, {time}", steps, time = duration::write_in(self.tempo(cx), time)),
        };
        let [_, copy, paste] = self.copy_tools(cx);
        let [remove, ..] = self.place_tools(cx);
        let (orders, times) = CHOICES.split_at(2);
        let times_menu =
            self.choice_menu("step-times", tr!("Times").into(), tr!("Times"), times, cx);
        let now = |choice: &Choice| self.chosen(choice).map_or("", |at| choice.options[at].0);
        let [order, direction] = [&orders[0], &orders[1]].map(now).map(translate);
        // The usual direction needs no word.
        let order = match self.steps.timing.backward {
            true => tr!("{order}, {direction}", order, direction),
            false => order.to_owned(),
        };
        let order_menu =
            self.choice_menu("step-order", order.into(), translate(orders[0].title), orders, cx);
        let head = h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .px_3()
            .py_2()
            .gap_1()
            .child(icon.image())
            .child(div().w(rems(11.0)).child(self.name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w(rems(6.0))
                    .px_1()
                    .truncate()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(about),
            )
            .children(self.test_tools(cx))
            .child(divider(cx))
            .children([copy, paste, remove])
            .children(self.order_tools(cx))
            .when(self.values.is_some(), |head| head.child(self.colour_tool(cx)))
            .child(self.more_menu(cx))
            .child(divider(cx))
            .child(order_menu)
            .child(times_menu);
        v_flex()
            .size_full()
            .child(head)
            .child(self.cards(window, cx))
            // The functions of a chaser have times of their own, which only the list shows.
            .when(self.values.is_none() && !self.steps.list.is_empty(), |all| {
                all.child(list.min_h_0())
            })
    }

    /// The cards are beside each other, so they move to the left and right.
    fn order_tools(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let selected = self.selected(cx);
        let last = self.steps.list.len().saturating_sub(1);
        let button = |id, icon, name: &'static str, end: usize, towards| {
            let can = !selected.is_empty() && !selected.contains(&end);
            let button = Button::new(id).ghost().icon(icon).tooltip(name).accessibility_label(name);
            button
                .disabled(!can)
                .on_click(cx.listener(move |this, _, window, cx| this.shift(towards, window, cx)))
        };
        [
            button("step-up", IconName::ArrowLeft, tr!("Move to the left"), 0, Towards::Start),
            button("step-down", IconName::ArrowRight, tr!("Move to the right"), last, Towards::End),
        ]
    }

    /// What is needed less often.
    fn more_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.selected(cx).len();
        let can_cut = selected > 0;
        let can_shuffle = selected != 1 && self.steps.list.len() > 1;
        let this = cx.entity();
        let name = tr!("More");
        let button = Button::new("more-steps").ghost().icon(IconName::Ellipsis).tooltip(name);
        button.accessibility_label(name).dropdown_menu(move |menu, _, _| {
            let (cut, shuffle) = (this.clone(), this.clone());
            menu.item(
                PopupMenuItem::new(tr!("Cut"))
                    .disabled(!can_cut)
                    .on_click(move |_, window, cx| cut.update(cx, |this, cx| this.cut(window, cx))),
            )
            .item(
                PopupMenuItem::new(tr!("Shuffle the steps")).disabled(!can_shuffle).on_click(
                    move |_, window, cx| shuffle.update(cx, |this, cx| this.shuffle(window, cx)),
                ),
            )
        })
    }

    fn choice_menu(
        &self,
        id: &'static str,
        name: SharedString,
        title: &'static str,
        choices: &'static [Choice],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen: Vec<_> = choices.iter().map(|choice| self.chosen(choice)).collect();
        let this = cx.entity();
        let button = Button::new(id).label(name).tooltip(title).dropdown_caret(true);
        button.dropdown_menu(move |menu, _, _| {
            choices.iter().zip(&chosen).fold(menu, |menu, (choice, chosen)| {
                let menu = menu.label(translate(choice.title));
                choice.options.iter().enumerate().fold(menu, |menu, (index, &(name, set))| {
                    let this = this.clone();
                    let item = PopupMenuItem::new(translate(name)).checked(*chosen == Some(index));
                    menu.item(item.on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.choose(choice.edit, set, cx));
                    }))
                })
            })
        })
    }

    fn cards(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.steps.list.len();
        let rem = window.rem_size();
        let sizes = sizes(cx);
        // The page, without what is beside it and around it.
        let beside = (sizes.inspector + sizes.page_gap * 3.0).to_pixels(rem);
        let around = rems(AROUND * 2.0 + ADD + GAP).to_pixels(rem);
        let room = (window.viewport_size().width - beside - around) / rem;
        let shapes: Vec<_> = (0..count).map(|step| Shape::of(&self.steps, step)).collect();
        let widths = places(&shapes, room.max(LEAST * count as f32), LEAST);
        let widths = widths.into_iter().map(|(_, width)| size(rems(width).to_pixels(rem), px(0.0)));
        let widths = Rc::new(widths.collect::<Vec<_>>());
        let all = widths.iter().fold(px(0.0), |all, width| all + width.width);
        let list = h_virtual_list(cx.entity(), "cards", widths, move |this, range, _, cx| {
            range.filter_map(|step| this.card(step, cx)).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.cards_scroll).size_full();
        let add = Button::new("add-steps")
            .icon(IconName::Plus)
            .w(rems(ADD))
            .h_full()
            .flex_shrink_0()
            .tooltip(self.adds())
            .accessibility_label(self.adds())
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        h_flex()
            .flex_shrink_0()
            .h(rems(HEIGHT))
            .mx(rems(AROUND))
            .mb_3()
            .items_stretch()
            .when(count > 0, |row| {
                row.child(
                    div()
                        .id("step-cards")
                        .test_support()
                        .key_context(CARDS)
                        .role(Role::ListBox)
                        .aria_label(tr!("Steps"))
                        .track_focus(&self.cards_focus)
                        .tab_index(0)
                        .w(all)
                        .min_w_0()
                        .rounded(cx.theme().radius)
                        .focus_visible(|style| style.shadow(focus_ring(cx)))
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            // While a name is typed, its field has the keys.
                            if this.cards_focus.is_focused(window)
                                && this.press_in_cards(&event.keystroke, window, cx)
                            {
                                cx.stop_propagation();
                            }
                        }))
                        .child(list),
                )
            })
            .child(add)
    }

    fn press_in_cards(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut key = key.clone();
        // They are beside each other.
        match &key.key[..] {
            "left" => key.key = "up".into(),
            "right" => key.key = "down".into(),
            "up" | "down" => return false,
            _ => {}
        }
        let rows: Vec<_> = (0..self.steps.list.len()).collect();
        let mut selected = self.selected(cx);
        let mut marked = Marked { selected: &mut selected, anchor: &mut self.anchor };
        let Some(shown) = marked.press(&key, &rows, cx) else { return false };
        self.take_cards(selected, shown, window, cx);
        true
    }

    fn take_cards(
        &mut self,
        selected: BTreeSet<usize>,
        shown: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        self.select(selected, cx);
        if let Some(step) = shown {
            self.cards_scroll.scroll_to_item(step, ScrollStrategy::Nearest);
        }
        self.follow_selection(window, cx);
    }

    fn card(&self, step: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rows = self.list.read(cx).delegate();
        let (name, lights) = rows.look(step)?;
        let note = self.steps.list.get(step)?.note.clone();
        let name = if note.is_empty() { name } else { note.into() };
        let is_current = rows.current() == Some(step);
        let is_selected = self.selected(cx).contains(&step);
        let (look, radius) = (*colours(cx), cx.theme().radius);
        let mut parts: Vec<_> = lights.iter().map(|&[r, g, b]| Rgba { r, g, b, a: 1.0 }).collect();
        if parts.is_empty() {
            parts.push(look.line);
        }
        let end = parts.len() - 1;
        let parts = parts.into_iter().enumerate().map(|(at, colour)| {
            let part = div().h_full().flex_1().bg(colour);
            part.when(at == 0, |part| part.rounded_tl(radius))
                .when(at == end, |part| part.rounded_tr(radius))
        });
        let shape = Shape::of(&self.steps, step);
        let back = if is_current { look.live_soft } else { look.pad };
        let rise = canvas(
            |_, _, _| {},
            move |area, _: (), window, _| {
                shape.paint_rise(area, radius, back, window);
            },
        );
        let picture = h_flex()
            .relative()
            .h(rems(PICTURE))
            .w_full()
            .flex_shrink_0()
            .children(parts)
            .child(rise.absolute().inset_0());
        let time = |part| self.steps.time(Some(step), part).filter(|time| *time > 0);
        let tempo = self.tempo(cx);
        let times = [Part::FadeIn, Part::Hold].into_iter().filter_map(time);
        let times: Vec<_> = times.map(|time| duration::write_in(tempo, time)).collect();
        let is_typed = self.typing.as_ref().is_some_and(|(row, cell, _)| {
            self.values.is_some() && (*row, *cell) == (step, Cell::Note)
        });
        let title = tr!("Step {number}", number = step + 1);
        let title = if name.is_empty() { title } else { format!("{title}, {name}") };
        let name = match is_typed {
            true => div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&self.input).aria_label(tr!("Note")))
                .into_any_element(),
            false => div().min_w_0().truncate().font_medium().child(name).into_any_element(),
        };
        let card = v_flex()
            .id(("step-card", step))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(title)
            .aria_selected(is_selected)
            .relative()
            .size_full()
            .rounded(radius)
            .bg(back)
            .cursor_pointer()
            .child(picture)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .justify_center()
                    .text_sm()
                    .child(
                        h_flex()
                            .gap_2()
                            .children(is_current.then(|| {
                                Icon::new(IconName::Play).small().text_color(look.live_ink)
                            }))
                            .child(number((step + 1).to_string()))
                            .child(name),
                    )
                    .when(!is_typed, |text| {
                        let times = number(times.join(" + ")).text_xs().truncate();
                        text.child(times.text_color(look.ink_muted))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_color(match (is_selected, is_current) {
                        (true, _) => look.edit_ink,
                        (false, true) => look.live_ink,
                        (false, false) => look.line,
                    })
                    .map(|frame| match is_selected || is_current {
                        true => frame.border_2(),
                        false => frame.border_1(),
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() > 1 && this.values.is_some() {
                    return this.begin_typing(step, Cell::Note, window, cx);
                }
                let rows: Vec<_> = (0..this.steps.list.len()).collect();
                let mut selected = this.selected(cx);
                let mut marked = Marked { selected: &mut selected, anchor: &mut this.anchor };
                marked.click(step, event.modifiers(), &rows, cx);
                this.take_cards(selected, None, window, cx);
                window.focus(&this.cards_focus, cx);
            }));
        Some(div().size_full().pr(rems(GAP)).child(card).into_any_element())
    }

    /// What the page has beside the timeline while this is open: the times of the selected steps and their light.
    pub fn about_steps(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let times = div().p_3().child(self.times(cx)).into_any_element();
        // The times are for all selected steps, the light only for one of them.
        let title = self.values.as_ref().filter(|_| self.selected(cx).len() > 1);
        let title = title.map(|values| div().px_3().pt_2().child(values.read(cx).title(cx)));
        let light = self
            .values
            .as_ref()
            .map(|values| values.update(cx, |values, cx| values.inspector_parts(window, cx)));
        let line = colours(cx).line;
        let mut light = light.unwrap_or_default().into_iter();
        // Only the parts below it have a line of their own.
        let head = light.next().map(|head| {
            div().border_t_1().border_color(line).children(title).child(head).into_any_element()
        });
        [times].into_iter().chain(head).chain(light).collect()
    }
}
