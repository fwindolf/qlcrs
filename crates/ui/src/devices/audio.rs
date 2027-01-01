//! The sound devices of this computer. They are no part of the show, so undo does not know them.

use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{AdapterState, Devices, Request};
use qlcrs_core::{DeviceRef, Role, SoundDevices};

use super::lines::{SOUND, key_of};
use super::role_name;
use crate::icons::QlcIcon;
use crate::session::{Session, SoundLevel};
use crate::shared::parts::switch;
use crate::theme::{colours, sizes};

/// The widths of the columns behind the name of a device, in rems, as in the other list.
const TICK: f32 = 5.5;
const ROLES: [Role; 2] = [Role::Input, Role::Output];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    /// `None` is the device that the system uses.
    device: Option<DeviceRef>,
    name: String,
    /// Tells it from another one with the same name.
    place: Option<String>,
    /// Whether it is chosen, for each of [`ROLES`] that it can have.
    ticks: [Option<bool>; 2],
    /// No program has told about it.
    is_gone: bool,
    /// Somebody has looked for it.
    is_missing: bool,
}

fn chosen(devices: &SoundDevices, role: Role) -> Option<&DeviceRef> {
    match role {
        Role::Input => devices.input.as_ref(),
        _ => devices.output.as_ref(),
    }
}

/// What the program for sound takes for the chosen device. On Linux another card can have the ID after the next
/// start, so the name has to fit as well.
fn is_same(chosen: &DeviceRef, device: &DeviceRef, name: &str) -> bool {
    chosen.id.as_ref().is_none_or(|id| device.id.as_ref() == Some(id))
        && chosen.name.as_deref().is_none_or(|chosen| chosen == name)
}

fn lines(devices: &Devices) -> Vec<Line> {
    // Nobody has looked for them yet without an entry, so none is missing.
    let has_looked = devices.known.contains_key(SOUND);
    let known = devices.known.get(SOUND).map_or(&[][..], Vec::as_slice);
    let choices = ROLES.map(|role| chosen(&devices.sound_devices, role));
    let mut all = vec![Line {
        device: None,
        name: "Default device".into(),
        place: None,
        ticks: choices.map(|choice| Some(choice.is_none())),
        is_gone: false,
        is_missing: false,
    }];
    let mut found = [false; 2];
    for device in known {
        let is_twin = known.iter().filter(|other| other.name == device.name).count() > 1;
        let ticks = [0, 1].map(|at| {
            device.roles.contains_key(&ROLES[at]).then(|| {
                let choice = choices[at].filter(|_| !found[at]);
                let is_chosen = choice.is_some_and(|it| is_same(it, &device.device, &device.name));
                found[at] |= is_chosen;
                is_chosen
            })
        });
        all.push(Line {
            device: Some(device.device.clone()),
            name: device.name.clone(),
            place: device.device.id.clone().filter(|_| is_twin),
            ticks,
            is_gone: false,
            is_missing: false,
        });
    }
    for (at, choice) in choices.into_iter().enumerate() {
        let Some(choice) = choice.filter(|_| !found[at]) else { continue };
        let tick = |line: &mut Line| line.ticks[at] = Some(true);
        // They stand on top, so that nobody has to look for them.
        let first =
            all.get_mut(1).filter(|line| line.is_gone && line.device.as_ref() == Some(choice));
        if let Some(line) = first {
            tick(line);
            continue;
        }
        let name = choice.name.clone().or_else(|| choice.id.clone()).unwrap_or_default();
        let mut line = Line {
            device: Some(choice.clone()),
            name,
            place: None,
            ticks: [None; 2],
            is_gone: true,
            is_missing: has_looked,
        };
        tick(&mut line);
        all.insert(1, line);
    }
    all
}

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
            .child(div().flex_shrink_0().child("Level monitor"))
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
                switch("monitor-level", QlcIcon::AudioInput, "Level monitor", true, is_on, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.monitor(this.level.is_none(), cx))),
            )
    }

    fn row(&self, line: Line, cx: &Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        // Another device can have the ID of one that is gone.
        let key = match &line.device {
            Some(device) if line.is_gone => format!("gone-{}", key_of(device)),
            Some(device) => key_of(device),
            None => "default".into(),
        };
        let ticks = ROLES.iter().zip(line.ticks).map(|(&role, tick)| {
            let cell = h_flex().w(rems(TICK)).flex_shrink_0();
            let Some(is_chosen) = tick else { return cell };
            let device = line.device.clone();
            let id = SharedString::from(format!("audio-{}-{key}", role_name(role)));
            cell.child(
                Checkbox::new(id)
                    .checked(is_chosen)
                    .accessibility_label(format!("{}, {}", role_name(role), line.name))
                    .on_change(cx.listener(move |this, &on: &bool, _, cx| {
                        this.choose(device.clone(), role, on, cx);
                    })),
            )
        });
        let muted = |text: String| div().min_w_0().truncate().text_sm().child(text);
        let whole = match &line.place {
            Some(place) => format!("{}, {place}", line.name),
            None => line.name.clone(),
        };
        let missing = line.is_missing.then(|| {
            h_flex()
                .flex_shrink_0()
                .gap_1()
                .text_sm()
                .text_color(look.danger_ink)
                .child(Icon::new(IconName::Unplug).small())
                .child("Not plugged in")
        });
        h_flex()
            .h(sizes().row_sm)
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
                    .child(div().min_w_0().truncate().child(line.name.clone()))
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
            Some(AdapterState::Restarting { reason }) => Some(format!("Restarts: {reason}")),
            Some(AdapterState::Unsupported) => Some("QLCrs cannot play sound here".into()),
            _ => None,
        };
        let problems: Vec<_> = bad.into_iter().chain(devices.settings_problem.clone()).collect();
        let rows: Vec<_> = lines(devices).into_iter().map(|line| self.row(line, cx)).collect();
        let titles = h_flex()
            .h(sizes().row_sm)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .border_b_1()
            .border_color(look.line)
            .text_sm()
            .text_color(look.ink_muted)
            .child(div().flex_1().min_w_0().child("Device"))
            .children(
                ROLES.map(|role| h_flex().w(rems(TICK)).flex_shrink_0().child(role_name(role))),
            );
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

#[cfg(test)]
mod tests {
    use qlcrs_core::KnownDevice;

    use super::{DeviceRef, Devices, Role, SOUND, SoundDevices, lines};

    fn device(id: &str, name: &str, roles: &[Role]) -> KnownDevice {
        let device = DeviceRef { id: Some(id.into()), name: Some(name.into()), line: None };
        let roles = roles.iter().map(|role| (*role, Vec::new())).collect();
        KnownDevice { device, name: name.into(), roles }
    }

    #[test]
    fn a_missing_device_stays_visible_as_the_choice() {
        let card = |id| device(id, "Card", &[Role::Output]);
        let known =
            vec![card("card-1"), card("card-2"), device("mic", "Microphone", &[Role::Input])];
        let gone = device("gone", "Headset", &[]).device;
        let sound_devices =
            SoundDevices { input: Some(gone.clone()), output: Some(card("card-2").device) };
        let known = [(SOUND.to_owned(), known)].into();
        let mut devices = Devices { known, sound_devices, ..Devices::default() };
        let facts = |devices: &Devices| -> Vec<_> {
            let all = lines(devices).into_iter();
            all.map(|it| (it.name, it.place, it.ticks, it.is_missing)).collect()
        };
        let named = |name: &str, place: Option<&str>, ticks, is_missing| {
            (name.to_owned(), place.map(str::to_owned), ticks, is_missing)
        };
        let all = [
            named("Default device", None, [Some(false), Some(false)], false),
            named("Headset", None, [Some(true), None], true),
            named("Card", Some("card-1"), [None, Some(false)], false),
            named("Card", Some("card-2"), [None, Some(true)], false),
            named("Microphone", None, [Some(false), None], false),
        ];
        assert_eq!(facts(&devices), all);

        // For both it is still one device.
        devices.sound_devices.output = Some(gone);
        assert_eq!(facts(&devices)[1], named("Headset", None, [Some(true), Some(true)], true));
        assert_eq!(facts(&devices).len(), 5);

        // Another card has its ID now.
        let mut known = devices.known.remove(SOUND).unwrap();
        known.push(device("gone", "Webcam", &[Role::Input]));
        devices.known.insert(SOUND.into(), known);
        let all = facts(&devices);
        assert_eq!(all[1], named("Headset", None, [Some(true), Some(true)], true));
        assert_eq!(all[5], named("Webcam", None, [Some(false), None], false));

        // Nobody has looked yet.
        devices.known.clear();
        assert_eq!(facts(&devices)[1], named("Headset", None, [Some(true), Some(true)], false));
    }
}
