//! The sound devices of this computer. They are no part of the show, so undo does not know them.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{AdapterState, Request, SOUND_ROLES, SoundLine, sound_lines};
use qlcrs_core::{DeviceRef, Role, SoundDevices};

use super::role_name;
use crate::icons::QlcIcon;
use crate::session::{Session, SoundLevel};
use crate::shared::parts::switch;
use crate::theme::{colours, sizes};
use qlcrs_api::lines::{SOUND, key_of};
use qlcrs_language::{device_name, heard, tr, translate};

/// The widths of the columns behind the name of a device, in rems, as in the other list.
const TICK: f32 = 5.5;

pub struct Audio {
    session: Entity<Session>,
    scroll: ScrollHandle,
    /// The last choice, until the engine has answered.
    asked: Option<SoundDevices>,
    /// How loud the input is, while somebody wants to see it.
    level: Option<f32>,
}

impl Audio {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&session, |this, _, &SoundLevel(now), cx| {
            if let Some(level) = &mut this.level {
                *level = now;
                cx.notify();
            }
        })
        .detach();
        Self { session, scroll: ScrollHandle::new(), asked: None, level: None }
    }

    pub fn monitor(&mut self, on: bool, cx: &mut Context<Self>) {
        self.level = on.then_some(0.0);
        self.session.update(cx, |session, cx| session.watch_sound(on, cx));
        cx.notify();
    }

    /// Without a tick it is the default device again, as in QLC+.
    fn choose(&mut self, device: Option<DeviceRef>, role: Role, on: bool, cx: &mut Context<Self>) {
        let now = &self.session.read(cx).now().devices.sound_devices;
        let mut devices = self.asked.as_ref().unwrap_or(now).clone();
        let device = device.filter(|_| on);
        match role {
            Role::Input => devices.input = device,
            _ => devices.output = device,
        }
        self.asked = Some(devices.clone());
        let request = Request::SetSoundDevices(devices.clone());
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn(async move |this, cx| {
            // A failure is told by the session.
            _ = answer.await;
            // The window may be closed by now.
            _ = this.update(cx, |this, _| _ = this.asked.take_if(|asked| *asked == devices));
        })
        .detach();
    }

    fn level_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let is_on = self.level.is_some();
        let level = self.level.unwrap_or_default().clamp(0.0, 1.0);
        let bar = div()
            .id("sound-level-now")
            .test_support()
            .h_full()
            .w(relative(level))
            .bg(look.live)
            .when(level > 0.0, |bar| bar.border_r_1().border_color(look.live_ink));
        h_flex()
            .flex_shrink_0()
            .gap_3()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(look.line)
            .text_sm()
            .child(div().flex_shrink_0().child(tr!("Level monitor")))
            .child(
                div()
                    .id("sound-level")
                    .test_support()
                    .flex_1()
                    .h_3()
                    .rounded_sm()
                    .overflow_hidden()
                    .bg(look.well)
                    .child(bar),
            )
            .child(
                switch("monitor-level", QlcIcon::AudioInput, tr!("Level monitor"), true, is_on, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.monitor(this.level.is_none(), cx))),
            )
    }

    fn row(&self, line: SoundLine, cx: &Context<Self>) -> impl IntoElement + use<> {
        let name = device_name(&line.name);
        let look = colours(cx);
        // Another device can have the ID of one that is gone.
        let key = match &line.device {
            Some(device) if line.is_gone => format!("gone-{}", key_of(device)),
            Some(device) => key_of(device),
            None => "default".into(),
        };
        let ticks = SOUND_ROLES.iter().zip(line.ticks).map(|(&role, tick)| {
            let cell = h_flex().w(rems(TICK)).flex_shrink_0();
            let Some(is_chosen) = tick else { return cell };
            let device = line.device.clone();
            let id = SharedString::from(format!("audio-{}-{key}", role_name(role)));
            cell.child(
                Checkbox::new(id)
                    .checked(is_chosen)
                    .accessibility_label(format!("{}, {}", translate(role_name(role)), name))
                    .on_change(cx.listener(move |this, &on: &bool, _, cx| {
                        this.choose(device.clone(), role, on, cx);
                    })),
            )
        });
        let muted = |text: String| div().min_w_0().truncate().text_sm().child(text);
        let whole = match &line.place {
            Some(place) => format!("{name}, {place}"),
            None => name.clone(),
        };
        let missing = line.is_missing.then(|| {
            h_flex()
                .flex_shrink_0()
                .gap_1()
                .text_sm()
                .text_color(look.danger_ink)
                .child(Icon::new(IconName::Unplug).small())
                .child(tr!("Not plugged in"))
        });
        h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .child(
                h_flex()
                    .id(SharedString::from(format!("audio-device-{key}")))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .children(line.place.clone().map(|it| muted(it).text_color(look.ink_muted)))
                    .children(missing)
                    .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx)),
            )
            .children(ticks.collect::<Vec<_>>())
    }
}

impl Render for Audio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let devices = &self.session.read(cx).now().devices;
        let bad = match devices.adapters.get(SOUND) {
            Some(AdapterState::Restarting { reason }) => {
                Some(tr!("Restarts: {reason}", reason = heard(reason)))
            }
            Some(AdapterState::Unsupported) => Some(tr!("QLCrs cannot play sound here").into()),
            _ => None,
        };
        let problems: Vec<_> =
            bad.into_iter().chain(devices.settings_problem.as_deref().map(heard)).collect();
        let rows: Vec<_> =
            sound_lines(devices).into_iter().map(|line| self.row(line, cx)).collect();
        let titles = h_flex()
            .h(sizes(cx).row_sm)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(look.line)
            .text_sm()
            .text_color(look.ink_muted)
            .child(div().flex_1().min_w_0().child(tr!("Device")))
            .children(SOUND_ROLES.map(|role| {
                h_flex().w(rems(TICK)).flex_shrink_0().child(translate(role_name(role)))
            }));
        v_flex()
            .size_full()
            .child(titles)
            .child(
                v_flex()
                    .id("audio-devices")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .children(problems.into_iter().map(|text| {
                div()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(look.danger_ink)
                    .child(text)
            }))
            .child(self.level_view(cx))
    }
}
