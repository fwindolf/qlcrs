//! The editor of a sound or a video in the modern look: how loud the sound is from its start to its
//! end, or the screens, and everything else beside it.

use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{Function, Video};
use qlcrs_language::{text, tr, translate};

use super::{Found, MediaEditor, Medium, place_of};
use crate::functions::form::label;
use crate::functions::inspector::{has_inspector, inspector, segments};
use crate::shared::duration;
use crate::shared::panel::beside;
use crate::shared::parts::{focus_ring, number, test_switch, toolbar};
use crate::shared::wave::{
    Heard, MARKED, PICTURES, Place, SoundPicture, change_choices, heat_colour, marked_changes,
    picture_choices, shown_picture,
};
use crate::theme::colours;

/// Of the picture of a sound, in rems.
const HEIGHT: f32 = 16.0;
/// A time stands under the picture after each of these, in seconds.
const STEPS: [u32; 13] = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1200, 1800, 3600];
const MOST_TIMES: u32 = 10;
/// Of a screen, in rems.
const SCREEN: f32 = 12.0;

/// The times under a sound that is this long.
fn times(length: u32) -> Vec<u32> {
    let fits = |step: &&u32| length / (**step * 1000) < MOST_TIMES;
    let step = STEPS.iter().find(fits).unwrap_or(&STEPS[STEPS.len() - 1]) * 1000;
    (0..length).step_by(step as usize).take(MOST_TIMES as usize).collect()
}

impl MediaEditor {
    pub fn stand_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stands_beside = true;
        self.arrange(window, cx);
    }

    pub(super) fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.has_inspector = has_inspector(window, cx) && !self.stands_beside;
        self.listen(cx);
        cx.notify();
    }

    /// Asks how loud the sound is, once it is known that it can be played.
    pub(super) fn listen(&mut self, cx: &mut Context<Self>) {
        let is_sound = matches!(self.found, Some(Ok(Found::Sound(_))));
        if !self.has_inspector || !is_sound || self.wave.is_some() || self.listening.is_some() {
            return;
        }
        let source = self.source.clone();
        let request = Request::Waveform(place_of(&self.session, &source, cx));
        let answer =
            self.session.update(cx, |session, cx| session.question_from_window(request, cx));
        self.listening = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            // Why it failed is told where the file is.
            let heard = match answer {
                Ok(Answer::Waveform(wave)) => {
                    Some(cx.background_spawn(async { Arc::new(Heard::new(wave)) }).await)
                }
                _ => None,
            };
            // The editor may be closed by now, or show another file.
            _ = this.update(cx, |this, cx| {
                if this.source == source {
                    this.wave = heard;
                    this.listening = None;
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn modern(
        &self,
        function: &Function,
        problems: Vec<AnyElement>,
        loops: bool,
        video: Option<&Video>,
        cx: &mut Context<Self>,
    ) -> Div {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let bar = toolbar(cx).child(div().flex_1().min_w_0().child(self.name.clone())).child(
            test_switch(can_test, runs, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.test(runs, cx))),
        );
        let picture = match video {
            Some(video) => self.screen_tiles(video, cx),
            None => self.sound_picture(function, cx),
        };
        let work = v_flex().flex_1().min_w_0().child(bar).children(problems).child(picture.p_3());
        beside(work, self.beside(function, loops, video, cx), cx)
    }

    fn sound_picture(&self, function: &Function, cx: &App) -> Div {
        let look = *colours(cx);
        let length = match &self.found {
            Some(Ok(found)) => found.duration(),
            _ => 0,
        };
        let picture = shown_picture(cx);
        let marked = marked_changes(cx);
        // The fades have to be seen on it, too.
        let ink = match picture {
            SoundPicture::Spectrogram if self.wave.is_some() => heat_colour(1.0),
            _ => look.ink,
        };
        let is_listening = self.listening.is_some() && self.wave.is_none();
        let (wave, speed) = (self.wave.clone(), function.speed);
        let positions = &self.session.read(cx).now().positions;
        let at = positions.iter().find(|position| position.function == self.id);
        let at = at.map(|position| position.position_ms);
        let paint = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if length == 0 {
                return;
            }
            let width = area.size.width.as_f32();
            let ms = |x: f32| (x / width * length as f32) as u32;
            let x =
                |ms: u32| area.left() + area.size.width * (ms.min(length) as f32 / length as f32);
            if let Some(heard) = &wave {
                let place = Place {
                    area,
                    picture: area,
                    ms: &ms,
                    x: &x,
                    ink: look.ink,
                    colour: look.edit_ink,
                    has_blocks: true,
                    ground: look.surface,
                    is_off: false,
                    unit: window.rem_size() / 16.0,
                };
                heard.draw(picture, marked, &place, window);
            }
            let mut line = |from: (u32, Pixels), to: (u32, Pixels)| {
                let mut path = PathBuilder::stroke(px(2.0));
                path.move_to(point(x(from.0), from.1));
                path.line_to(point(x(to.0), to.1));
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            };
            let (top, bottom) = (area.top(), area.bottom());
            if speed.fade_in > 0 {
                line((0, bottom), (speed.fade_in, top));
            }
            if speed.fade_out > 0 {
                line((length.saturating_sub(speed.fade_out), top), (length, bottom));
            }
            if let Some(at) = at {
                let now = Bounds::new(point(x(at), top), size(px(2.0), area.size.height));
                window.paint_quad(fill(now, look.ok_ink));
            }
        };
        let time = |at: u32| {
            number(duration::write(at)).absolute().left(relative(at as f32 / length.max(1) as f32))
        };
        let times = times(length).into_iter().map(time);
        v_flex()
            .gap_1()
            .child(
                div()
                    .id("sound-picture")
                    .test_support()
                    .h(rems(HEIGHT))
                    .rounded(cx.theme().radius)
                    .bg(look.surface)
                    .relative()
                    .child(canvas(|_, _, _| (), paint).size_full())
                    .children(is_listening.then(|| {
                        h_flex()
                            .absolute()
                            .inset_0()
                            .justify_center()
                            .text_color(look.ink_muted)
                            .child(tr!("Listening…"))
                    })),
            )
            .child(
                div()
                    .relative()
                    .h_5()
                    .text_xs()
                    .text_color(look.ink_muted)
                    .overflow_hidden()
                    .children(times),
            )
    }

    /// The screens of this computer, as they are shaped.
    fn screen_tiles(&self, video: &Video, cx: &mut Context<Self>) -> Div {
        let look = *colours(cx);
        let shapes: Vec<_> = cx.displays().iter().map(|screen| screen.bounds().size).collect();
        let ring = focus_ring(cx);
        let screen = |(screen, name): &(u32, String)| {
            let (screen, name) = (*screen, SharedString::from(name.clone()));
            let is_chosen = video.view.screen == screen;
            let shape = shapes.get(screen as usize).filter(|shape| shape.width > px(0.0));
            let ratio = shape.map_or(9.0 / 16.0, |shape| shape.height / shape.width);
            let (back, edge, ink) = match is_chosen {
                true => (look.edit_soft, look.edit_ink, look.edit_ink),
                false => (look.surface, look.edge, look.ink),
            };
            div()
                .id(("screen-of", screen as usize))
                .test_support()
                .role(Role::RadioButton)
                .aria_label(name.clone())
                .aria_selected(is_chosen)
                .tab_index(0)
                .focus_visible(|tile| tile.shadow(ring.clone()))
                .flex()
                .items_center()
                .justify_center()
                .w(rems(SCREEN))
                .h(rems(SCREEN * ratio.clamp(0.3, 2.0)))
                .rounded(cx.theme().radius)
                .border_2()
                .border_color(edge)
                .bg(back)
                .text_color(ink)
                .when(!is_chosen, |tile| tile.hover(|tile| tile.bg(look.hover)))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_video(tr!("Change the screen"), cx, |video| {
                        video.view.screen = screen;
                    });
                }))
        };
        let screens: Vec<_> = self.offered_screens.iter().map(screen).collect();
        v_flex()
            .gap_3()
            .child(div().font_semibold().child(tr!("Output screen")))
            .child(h_flex().flex_wrap().items_end().gap_3().children(screens))
    }

    fn beside(
        &self,
        function: &Function,
        loops: bool,
        video: Option<&Video>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let named = |names: [&'static str; 2]| names.map(|name| (SharedString::from(name), name));
        let file = v_flex()
            .gap_2()
            .child(div().font_semibold().child(tr!("File")))
            .child(self.file(cx))
            .children(self.facts(function, cx));
        let mode = segments(
            "playback-mode",
            tr!("Playback mode"),
            named([text!("Single Shot"), text!("Loop")]),
            Some(usize::from(loops)),
            cx,
            |this, index, cx| this.set_loops(index == 1, cx),
        );
        let mut parts = vec![file.into_any_element()];
        if self.medium == Medium::Sound {
            parts.push(self.of_sound(cx).into_any_element());
            parts.push(sound_choices(cx).into_any_element());
        }
        if let Some(video) = video {
            let output = segments(
                "video-output",
                tr!("Video output"),
                named([text!("Windowed"), text!("Fullscreen")]),
                Some(usize::from(video.view.full_screen)),
                cx,
                |this, index, cx| this.set_full_screen(index == 1, cx),
            );
            parts.push(output.into_any_element());
        }
        parts.push(mode.into_any_element());
        inspector(parts, cx)
    }
}

/// Both choices as buttons that open a menu.
fn sound_choices(cx: &App) -> impl IntoElement + use<> {
    let (picture, marked) = (shown_picture(cx), marked_changes(cx));
    let name_of_picture = PICTURES.iter().find(|(_, it)| *it == picture).map_or("", |it| it.0);
    let name_of_marked = MARKED.iter().find(|(_, it)| *it == marked).map_or("", |it| it.0);
    let button = |id: &'static str, title: &'static str, chosen: &'static str| {
        Button::new(id)
            .outline()
            .small()
            .dropdown_caret(true)
            .label(translate(chosen))
            .accessibility_label(title)
    };
    let pictures = button("sound-picture-choice", tr!("Waveform of all sounds"), name_of_picture)
        .dropdown_menu(move |menu, _, cx| picture_choices(menu, cx));
    let changes = button("sound-changes-choice", tr!("Changes of loudness"), name_of_marked)
        .dropdown_menu(move |menu, _, cx| change_choices(menu, cx));
    v_flex()
        .gap_1()
        .child(label(tr!("Waveform of all sounds"), cx))
        .child(h_flex().child(pictures))
        .child(label(tr!("Changes of loudness"), cx))
        .child(h_flex().child(changes))
}

#[cfg(test)]
mod tests {
    use super::times;

    #[test]
    fn a_sound_of_any_length_has_a_few_times() {
        assert!(times(0).is_empty());
        assert_eq!(times(2500), [0, 1000, 2000]);
        assert_eq!(times(200_000).len(), 7);
        assert!(times(u32::MAX).len() <= 10);
    }
}
