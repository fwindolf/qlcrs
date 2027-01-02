//! The fixtures of a scene as tiles of the modern look, each with its light and how bright it is.

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{FixtureId, Show, Shows};
use qlcrs_language::tr;

use super::channels::{self, Aspect};
use super::table::{Type, types};
use super::{Fader, SceneEditor};
use crate::icons::QlcIcon;
use crate::shared::parts::{empty, number};
use crate::theme::{colours, sizes};

const FIELD: Rems = rems(3.75);
/// The second one is for names that don't say the same at their start.
const WIDTHS: [Rems; 2] = [rems(6.0), rems(9.0)];

/// How many bytes at the start of the names say the same, in whole words. 0 if a name would have nothing left.
pub(super) fn shared_start(names: &[&str]) -> usize {
    let [first, others @ ..] = names else { return 0 };
    if others.is_empty() {
        return 0;
    }
    let same = others.iter().fold(first.len(), |same, other| {
        let pairs = first[..same].char_indices().zip(other.chars());
        let differs = pairs.clone().find(|((_, one), other)| one != other).map(|((at, _), _)| at);
        differs.unwrap_or_else(|| pairs.map(|((_, one), _)| one.len_utf8()).sum())
    });
    let end = first[..same].rfind(' ').unwrap_or(0);
    match names.iter().all(|name| !name[end..].trim().is_empty()) {
        true => end,
        false => 0,
    }
}

impl SceneEditor {
    pub(super) fn tiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let fixtures = self.fixtures(cx);
        if fixtures.is_empty() {
            return empty(tr!("No fixtures"), None, cx).into_any_element();
        }
        let show = self.show(cx).clone();
        let look = colours(cx);
        let types: Vec<_> =
            types(&show, fixtures).into_iter().map(|it| self.type_tiles(&show, it, cx)).collect();
        div()
            .id("scene-fixtures")
            .test_support()
            .role(Role::ListBox)
            .aria_label(tr!("Fixtures"))
            .track_focus(&self.list)
            .tab_index(0)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let mut key = event.keystroke.clone();
                key.key = match &key.key[..] {
                    "left" => "up".into(),
                    "right" => "down".into(),
                    _ => key.key,
                };
                if this.press_in_list(&key, cx) {
                    cx.stop_propagation();
                }
            }))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(|list| list.border_color(look.edit_ink))
            .rounded(cx.theme().radius_lg)
            .mx_1()
            .mb_1()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.tiles_scroll)
            .px_1()
            .pt_1()
            .pb_4()
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .gap_x_8()
            .gap_y_4()
            .children(types)
            .into_any_element()
    }

    /// A click on the name selects all of them.
    fn type_tiles(&self, show: &Show, all: Type, cx: &mut Context<Self>) -> AnyElement {
        let Type { key, name, fixtures } = all;
        let named = |id: &FixtureId| show.fixtures.get(id).map_or("", |it| it.name.as_str());
        let names: Vec<_> = fixtures.iter().map(named).collect();
        let start = shared_start(&names);
        let title = match start {
            0 => name,
            _ => SharedString::from(names[0][..start].to_owned()),
        };
        let look = colours(cx);
        let tiles: Vec<_> = fixtures
            .iter()
            .zip(&names)
            .map(|(id, name)| {
                let short = SharedString::from(name[start..].trim().to_owned());
                self.tile(show, *id, short, WIDTHS[usize::from(start == 0)], cx)
            })
            .collect();
        v_flex()
            .max_w_full()
            .gap_2()
            .child(
                h_flex()
                    .id(key)
                    .test_support()
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .text_sm()
                    .font_semibold()
                    .hover(|title| title.text_color(look.edit_ink))
                    .child(div().truncate().child(title))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_all_of(&fixtures, cx))),
            )
            .child(h_flex().flex_wrap().gap_2().children(tiles))
            .into_any_element()
    }

    /// The colours that the scene gives to the fixture, as its lamps are. `None` if it leaves them alone.
    fn light_of(&self, show: &Show, id: FixtureId, cx: &App) -> Option<Vec<Rgba>> {
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let set = self.set_of(channels::of_aspect(show, Aspect::Colour, [id]), cx);
        let mut found = Vec::new();
        for &channel in &set {
            let Some(def) = show.channel(id, channel.1) else { continue };
            let now = value(channel);
            let range = def.capabilities.iter().find(|it| (it.min..=it.max).contains(&now));
            if let Some(Shows::Colour(first, second)) = range.and_then(|it| it.shows.as_ref()) {
                found.extend([Some(*first), *second].into_iter().flatten());
            }
        }
        if !set.is_empty()
            && let Some(mixed) = channels::colour_of(show, id, value)
        {
            let more = channels::more_light(show, &set, value);
            // A wheel stands in the way of what is mixed only if it is not open.
            let is_dark = mixed == 0 && !(more.is_empty() && found.is_empty());
            found = (!is_dark).then_some(mixed).into_iter().chain(more).collect();
        }
        (!found.is_empty()).then(|| found.into_iter().map(rgb).collect())
    }

    fn tile(
        &self,
        show: &Show,
        id: FixtureId,
        short: SharedString,
        width: Rems,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(fixture) = show.fixtures.get(&id) else { return Empty.into_any_element() };
        let (look, on, radius) = (colours(cx), self.selected.contains(&id), sizes(cx).radius_sm);
        let light = self.light_of(show, id, cx);
        let dimmers = channels::of_aspect(show, Aspect::Dimmer, [id]);
        let has_dimmer = !dimmers.is_empty();
        let level = self.set_of(dimmers, cx).first().copied();
        let level = level.map(|channel| self.value_of(Fader::Channel(channel), cx));
        let field = div().flex_1().h_full().rounded(radius).border_1().border_color(look.line);
        let field = match light {
            Some(light) => {
                let end = light.len() - 1;
                field.flex().children(light.into_iter().enumerate().map(|(at, colour)| {
                    let part = div().flex_1().h_full().bg(colour);
                    part.when(at == 0, |part| part.rounded_l(radius))
                        .when(at == end, |part| part.rounded_r(radius))
                }))
            }
            None => field
                .bg(look.surface)
                .flex()
                .items_center()
                .justify_center()
                .child(div().opacity(0.6).child(QlcIcon::Intensity.image())),
        };
        let bar = has_dimmer.then(|| {
            let full = level.filter(|&level| level > 0).map(|level| {
                let part = relative(f32::from(level) / 255.0);
                div().absolute().bottom_0().w_full().h(part).rounded_full().bg(look.ink)
            });
            let bar = div().relative().w(rems(0.5)).h_full().rounded_full().bg(look.surface);
            bar.when(level.is_none(), |bar| bar.border_1().border_color(look.edge)).children(full)
        });
        let value = match (has_dimmer, level) {
            (true, Some(level)) => Some(level.to_string()),
            (true, None) => Some("–".into()),
            (false, _) => None,
        };
        let ring = if on { look.edit_ink.into() } else { transparent_black() };
        let shows_itself = (self.tile_to_show.get() == Some(id)).then(|| {
            let (wanted, scroll) = (self.tile_to_show.clone(), self.tiles_scroll.clone());
            let all = cx.entity_id();
            let scrolls = move |tile: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
                wanted.set(None);
                let room = scroll.bounds();
                let above = (room.top() - tile.top()).max(px(0.0));
                let below = (tile.bottom() - room.bottom()).max(px(0.0));
                if above > px(0.0) || below > px(0.0) {
                    scroll.set_offset(scroll.offset() + point(px(0.0), above - below));
                    cx.defer(move |cx| cx.notify(all));
                }
            };
            canvas(scrolls, |_, _, _, _| {}).absolute().inset_0()
        });
        v_flex()
            .id(("scene-fixture", id.0 as usize))
            .test_support()
            .relative()
            .children(shows_itself)
            .role(Role::ListBoxOption)
            .aria_label(fixture.name.clone())
            .aria_selected(on)
            .w(width)
            .p_1p5()
            .gap_1()
            .rounded(cx.theme().radius_lg)
            .border_2()
            .border_color(ring)
            .bg(if on { look.edit_soft } else { look.hover })
            .when(!on, |tile| tile.hover(|tile| tile.border_color(look.line)))
            .child(h_flex().h(FIELD).gap_1p5().child(field).children(bar))
            .child(
                h_flex()
                    .gap_1()
                    .text_sm()
                    .child(div().flex_1().min_w_0().truncate().font_semibold().child(short))
                    .children(self.light_mark(id, cx))
                    .children(self.central_mark(id, cx))
                    .children(value.map(|value| number(value).text_color(look.ink_muted))),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.select(id, event.modifiers(), cx);
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::shared_start;

    #[test]
    fn names_are_cut_after_the_words_that_they_share() {
        let cut = |names: &[&str]| names[0][..shared_start(names)].to_owned();
        assert_eq!(cut(&["MAC Aura #1", "MAC Aura #2"]), "MAC Aura");
        assert_eq!(cut(&["Light 1", "Light 12"]), "Light");
        assert_eq!(cut(&["Spot1", "Spot2"]), "");
        assert_eq!(cut(&["Front left", "Back left"]), "");
        assert_eq!(cut(&["Bühne links", "Bühne rechts"]), "Bühne");
        // Nothing would be left of the second one, or to compare with.
        assert_eq!(cut(&["Spot left", "Spot"]), "");
        assert_eq!(cut(&["Only one"]), "");
    }
}
