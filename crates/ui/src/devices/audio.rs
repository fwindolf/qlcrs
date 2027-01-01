//! The sound devices of this computer. They are no part of the show, so undo does not know them.

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{AdapterState, Devices, Request};
use qlcrs_core::{DeviceRef, Role, SoundDevices};

use super::lines::SOUND;
use super::role_name;
use crate::session::Session;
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
    is_missing: bool,
}

fn chosen(devices: &SoundDevices, role: Role) -> Option<&DeviceRef> {
    match role {
        Role::Input => devices.input.as_ref(),
        _ => devices.output.as_ref(),
    }
}

/// The ID decides, and without one the name.
fn is_same(chosen: &DeviceRef, device: &DeviceRef, name: &str) -> bool {
    match &chosen.id {
        Some(_) => chosen.id == device.id,
        None => chosen.name.as_deref() == Some(name),
    }
}

fn lines(devices: &Devices) -> Vec<Line> {
    let known = devices.known.get(SOUND).map_or(&[][..], Vec::as_slice);
    let choices = ROLES.map(|role| chosen(&devices.sound_devices, role));
    let mut all = vec![Line {
        device: None,
        name: "Default device".into(),
        place: None,
        ticks: choices.map(|choice| Some(choice.is_none())),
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
            is_missing: false,
        });
    }
    for (at, choice) in choices.into_iter().enumerate() {
        let Some(choice) = choice.filter(|_| !found[at]) else { continue };
        let tick = |line: &mut Line| line.ticks[at] = Some(true);
        if let Some(line) =
            all.iter_mut().find(|line| line.is_missing && line.device.as_ref() == Some(choice))
        {
            tick(line);
            continue;
        }
        let name = choice.name.clone().or_else(|| choice.id.clone()).unwrap_or_default();
        let mut line = Line {
            device: Some(choice.clone()),
            name,
            place: None,
            ticks: [None; 2],
            is_missing: true,
        };
        tick(&mut line);
        all.push(line);
    }
    all
}

pub struct Audio {
    session: Entity<Session>,
    scroll: ScrollHandle,
}

impl Audio {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        Self { session, scroll: ScrollHandle::new() }
    }

    /// Without a tick it is the default device again, as in QLC+.
    fn choose(&self, device: Option<DeviceRef>, role: Role, on: bool, cx: &mut Context<Self>) {
        let mut devices = self.session.read(cx).now().devices.sound_devices.clone();
        let device = device.filter(|_| on);
        match role {
            Role::Input => devices.input = device,
            _ => devices.output = device,
        }
        self.session.update(cx, |session, cx| {
            _ = session.ask(Request::SetSoundDevices(devices), cx);
        });
    }

    fn row(&self, number: usize, line: Line, cx: &Context<Self>) -> impl IntoElement + use<> {
        let look = colours(cx);
        let ticks = ROLES.iter().zip(line.ticks).map(|(&role, tick)| {
            let cell = h_flex().w(rems(TICK)).flex_shrink_0();
            let Some(is_chosen) = tick else { return cell };
            let device = line.device.clone();
            let id =
                SharedString::from(format!("audio-{}-{number}", role_name(role).to_lowercase()));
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
            div().flex_shrink_0().text_sm().text_color(look.danger_ink).child("Not found")
        });
        h_flex()
            .h(sizes().row)
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .child(
                h_flex()
                    .id(("audio-device", number))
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
        let rows: Vec<_> = lines(devices)
            .into_iter()
            .enumerate()
            .map(|(number, line)| self.row(number, line, cx))
            .collect();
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
            named("Card", Some("card-1"), [None, Some(false)], false),
            named("Card", Some("card-2"), [None, Some(true)], false),
            named("Microphone", None, [Some(false), None], false),
            named("Headset", None, [Some(true), None], true),
        ];
        assert_eq!(facts(&devices), all);

        // For both it is still one device.
        devices.sound_devices.output = Some(gone);
        let last = facts(&devices).pop();
        assert_eq!(last, Some(named("Headset", None, [Some(true), Some(true)], true)));
        assert_eq!(facts(&devices).len(), 5);
    }
}
