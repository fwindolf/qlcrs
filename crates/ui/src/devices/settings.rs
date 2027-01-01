//! The window with the settings of all connections of one kind, "Configure" in QLC+.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{Answer, Connection, Devices, LibraryItem, LibraryKey, Request};
use qlcrs_core::{Command, DeviceOption, DeviceRef, OptionKind, Show};
use qlcrs_language::{device_name, heard, tr, translate};

use super::lines::{self, name_of, options_of, patch_mut, patches, problem};
use super::role_name;
use crate::session::Session;
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::ask_when;
use crate::shared::parts::universe_name;
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 46.0;
const HEIGHT: f32 = 30.0;
const HEAD_AND_FOOT: f32 = 13.0;

/// The MIDI channel that stands for all of them.
const ALL_CHANNELS: u32 = 16;

/// The words of QLC+ for a setting.
fn label_of(option: &str) -> String {
    let known = match option {
        "outputIP" | "feedbackIP" | "ucastIP" => tr!("IP address"),
        "outputUni" | "inputUni" => tr!("Art-Net universe"),
        "transmitMode" => tr!("Transmission mode"),
        "multicast" => tr!("Multicast"),
        "mcastFullIP" => tr!("Multicast address"),
        "ucastPort" | "hostPort" => tr!("Port"),
        "universe" => tr!("E1.31 universe"),
        "priority" => tr!("Priority"),
        "inputPort" => tr!("Input port"),
        "outputPort" => tr!("Output port"),
        "feedbackPort" => tr!("Feedback port"),
        "midichannel" => tr!("MIDI channel"),
        "initmessage" => tr!("Init message"),
        "mode" => tr!("Mode"),
        "frequency" => tr!("Output frequency"),
        "channels" => tr!("Channels"),
        "merger" => tr!("Merger mode"),
        "port" => tr!("USB port"),
        other => match other.strip_prefix("pinUsage-") {
            Some(pin) => return tr!("GPIO {pin}", pin),
            None => other,
        },
    };
    known.into()
}

fn choice_name(value: &str) -> String {
    if value == "NotUsed" { tr!("Not used").into() } else { value.into() }
}

/// Whether a text is a value of the setting.
fn is_valid(kind: &OptionKind, text: &str) -> bool {
    match kind {
        OptionKind::Number { min, max } => {
            text.parse::<u32>().is_ok_and(|number| (*min..=*max).contains(&number))
        }
        // Without one, the device decides.
        OptionKind::Address => text.is_empty() || text.parse::<Ipv4Addr>().is_ok(),
        OptionKind::Switch | OptionKind::Choice(_) | OptionKind::MidiTemplate => true,
    }
}

/// The values to choose from, with their names. `None` is a field for text.
fn values_of(option: &DeviceOption, templates: &[String]) -> Option<Vec<(String, String)>> {
    match &option.kind {
        OptionKind::Number { .. } if option.name == "midichannel" => {
            let all = (0..=ALL_CHANNELS).map(|channel| {
                let name = match channel {
                    ALL_CHANNELS => "1-16".into(),
                    channel => (channel + 1).to_string(),
                };
                (channel.to_string(), name)
            });
            Some(all.collect())
        }
        OptionKind::Choice(all) => {
            let all = all.iter().map(|value| (value.clone(), choice_name(value)));
            Some(all.collect())
        }
        OptionKind::MidiTemplate => {
            let none = [(String::new(), tr!("None").into())];
            let all = templates.iter().map(|name| (name.clone(), name.clone()));
            Some(none.into_iter().chain(all).collect())
        }
        OptionKind::Number { .. } | OptionKind::Address | OptionKind::Switch => None,
    }
}

/// A value that is set can be chosen, also if nobody knows it.
fn keep(value: &str, all: &mut Vec<(String, String)>) {
    if !value.is_empty() && !all.iter().any(|(known, _)| known == value) {
        all.push((value.into(), value.into()));
    }
}

enum Control {
    Text(Entity<InputState>),
    Choice(Entity<Choices<String>>),
    Switch,
}

struct Field {
    connection: Connection,
    option: DeviceOption,
    /// What the connection used when the window opened.
    before: String,
    now: String,
    control: Control,
}

/// The settings of one connection.
#[derive(Clone)]
struct Group {
    connection: Connection,
    name: String,
    /// What the settings were shown for. Another device may be connected meanwhile.
    device: DeviceRef,
    problem: Option<String>,
}

struct Form {
    session: Entity<Session>,
    opened: u64,
    groups: Vec<Group>,
    scroll: ScrollHandle,
    fields: Vec<Field>,
    /// The messages of the MIDI templates that were chosen here.
    messages: BTreeMap<String, Vec<u8>>,
    _chosen: Vec<Subscription>,
}

/// All connections of a kind, and their settings with what they are now.
fn found(show: &Show, devices: &Devices, kind: &str) -> Vec<(Group, Vec<(DeviceOption, String)>)> {
    let all = show.universes.iter().flat_map(|(&id, universe)| {
        patches(id, universe).map(move |(connection, role, patch)| (id, connection, role, patch))
    });
    let all = all.filter(|(.., patch)| patch.adapter == kind);
    let of = |(id, connection, role, patch)| {
        let options = options_of(devices, (connection, role, patch));
        let used = devices.settings.iter().find(|(other, _)| *other == connection);
        let value = |option: DeviceOption| {
            let value = patch.options.get(&option.name);
            let value = value.or_else(|| used?.1.get(&option.name));
            let value = value.cloned().unwrap_or_default();
            (option, value)
        };
        let name = format!(
            "{}, {}: {}",
            universe_name(show, id),
            translate(role_name(role)),
            device_name(&name_of(patch))
        );
        let (device, problem) = (patch.device.clone(), problem(devices, connection, patch));
        let group = Group { connection, name, device, problem };
        (group, options.into_iter().map(value).collect())
    };
    all.map(of).collect()
}

impl Form {
    fn new(
        session: Entity<Session>,
        kind: &str,
        universe: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let now = session.read(cx).now();
        let found = found(&now.show, &now.devices, kind);
        let templates: Vec<_> = now.show.midi_templates.keys().cloned().collect();
        let mut this = Self {
            opened: session.read(cx).opened,
            session,
            groups: Vec::new(),
            scroll: ScrollHandle::new(),
            fields: Vec::new(),
            messages: BTreeMap::new(),
            _chosen: Vec::new(),
        };
        let first =
            found.iter().position(|(group, _)| lines::universe_of(group.connection) == universe);
        this.scroll.scroll_to_top_of_item(first.unwrap_or_default());
        for (group, options) in found {
            let connection = group.connection;
            this.groups.push(group);
            for (option, value) in options {
                this.add(connection, option, value, &templates, window, cx);
            }
        }
        if this.fields.iter().any(|field| field.option.kind == OptionKind::MidiTemplate) {
            this.ask_for_templates(window, cx);
        }
        this
    }

    fn add(
        &mut self,
        connection: Connection,
        option: DeviceOption,
        value: String,
        templates: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.fields.len();
        let control = match (&option.kind, values_of(&option, templates)) {
            (OptionKind::Switch, _) => Control::Switch,
            (_, Some(mut all)) => {
                keep(&value, &mut all);
                let all = all.into_iter().map(|(value, name)| Choice { value, title: name.into() });
                let (field, chosen) =
                    choices(all.collect(), window, cx, move |this: &mut Self, value, _, cx| {
                        this.choose(at, value, cx);
                    });
                show(&field, &value, window, cx);
                self._chosen.push(chosen);
                Control::Choice(field)
            }
            (_, None) => {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
                self._chosen.push(cx.observe(&input, move |this, input, cx| {
                    this.fields[at].now = input.read(cx).value().trim().to_owned();
                    cx.notify();
                }));
                Control::Text(input)
            }
        };
        self.fields.push(Field { connection, option, before: value.clone(), now: value, control });
    }

    fn choose(&mut self, at: usize, value: String, cx: &mut Context<Self>) {
        self.fields[at].now.clone_from(&value);
        cx.notify();
        if self.fields[at].option.kind != OptionKind::MidiTemplate || value.is_empty() {
            return;
        }
        let request = Request::LibraryItem(LibraryKey::MidiTemplate(value.clone()));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn(async move |this, cx| {
            if let Ok(Answer::LibraryItem(LibraryItem::MidiTemplate(message))) = answer.await {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| {
                    this.messages.insert(value, message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn ask_for_templates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = self.session.update(cx, |session, cx| session.question(Request::Library, cx));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Answer::Library(library)) = answer.await else { return };
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| {
                let show_now = this.session.read(cx).now().show.clone();
                let mut names = library.midi_templates.clone();
                names.extend(show_now.midi_templates.keys().cloned());
                names.sort();
                names.dedup();
                for field in &this.fields {
                    if let (OptionKind::MidiTemplate, Control::Choice(choice)) =
                        (&field.option.kind, &field.control)
                    {
                        let mut all = values_of(&field.option, &names).unwrap_or_default();
                        keep(&field.now, &mut all);
                        let all: Vec<_> = all
                            .into_iter()
                            .map(|(value, name)| Choice { value, title: name.into() })
                            .collect();
                        choice.update(cx, |choice, cx| {
                            choice.set_items(all, window, cx);
                            choice.set_selected_value(&field.now, window, cx);
                        });
                    }
                }
            });
        })
        .detach();
    }

    /// Waits for what is not a value, and for a template that is still on its way.
    fn is_ready(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        let has_message = |name: &String| {
            name.is_empty()
                || self.messages.contains_key(name)
                || session.now().show.midi_templates.contains_key(name)
        };
        session.opened == self.opened
            && self.fields.iter().filter(|field| field.now != field.before).all(|field| {
                is_valid(&field.option.kind, &field.now)
                    && (field.option.kind != OptionKind::MidiTemplate || has_message(&field.now))
            })
    }

    /// Only what the user changed, in the universes as they are now. Also names the connections that are gone or
    /// have another device by now.
    fn commands(&self, show: &Show) -> (Vec<Command>, BTreeSet<&str>) {
        let mut lost = BTreeSet::new();
        let mut universes = BTreeMap::new();
        let mut templates = BTreeMap::new();
        for field in self.fields.iter().filter(|field| field.now != field.before) {
            let id = lines::universe_of(field.connection);
            let group = self.groups.iter().find(|group| group.connection == field.connection);
            let Some(group) = group else { continue };
            let mut universe =
                universes.get(&id).cloned().unwrap_or_else(|| lines::universe(show, id));
            let patch = patch_mut(&mut universe, field.connection);
            let Some(patch) = patch.filter(|patch| patch.device == group.device) else {
                lost.insert(group.name.as_str());
                continue;
            };
            let (name, value) = (field.option.name.clone(), field.now.clone());
            if let Some(message) = self.messages.get(&value)
                && field.option.kind == OptionKind::MidiTemplate
            {
                templates.insert(value.clone(), message.clone());
            }
            match value.is_empty() {
                true => patch.options.remove(&name),
                false => patch.options.insert(name, value),
            };
            universes.insert(id, universe);
        }
        // As with profiles, what the show has counts. Other connections may use it.
        let templates =
            templates.into_iter().filter(|(name, _)| !show.midi_templates.contains_key(name));
        let templates = templates.map(|(name, message)| Command::PutMidiTemplate(name, message));
        let universes = universes.into_iter();
        let universes = universes.map(|(id, it)| Command::PutUniverse(id, it));
        (templates.chain(universes).collect(), lost)
    }

    fn field(&self, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = &self.fields[at];
        let label = label_of(&field.option.name);
        let control = match &field.control {
            Control::Switch => Checkbox::new(("switch", at))
                .accessibility_label(label.clone())
                .checked(field.now == "1")
                .on_change(cx.listener(move |this, &on: &bool, _, cx| {
                    this.fields[at].now = u8::from(on).to_string();
                    cx.notify();
                }))
                .into_any_element(),
            Control::Choice(choice) => {
                Select::new(choice).accessibility_label(label.clone()).into_any_element()
            }
            Control::Text(input) => Input::new(input).aria_label(label.clone()).into_any_element(),
        };
        let wrong =
            (field.now != field.before && !is_valid(&field.option.kind, &field.now)).then(|| {
                match field.option.kind {
                    OptionKind::Number { min, max } => tr!("From {min} to {max}", min, max),
                    _ => tr!("Not an IP address").into(),
                }
            });
        let id = SharedString::from(format!("option {} {at}", field.option.name));
        v_flex()
            .w(relative(0.5))
            .pr_4()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .w(rems(8.0))
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(colours(cx).ink_muted)
                            .child(label),
                    )
                    .child(div().id(id).test_support().flex_1().min_w_0().child(control)),
            )
            .children(wrong.map(|text| {
                div().pl(rems(8.5)).text_sm().text_color(colours(cx).danger_ink).child(text)
            }))
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let (muted, danger) = (colours(cx).ink_muted, colours(cx).danger_ink);
        let groups = self.groups.clone().into_iter().map(|group| {
            let fields = (0..self.fields.len())
                .filter(|&at| self.fields[at].connection == group.connection)
                .collect::<Vec<_>>();
            let nothing = fields.is_empty().then(|| {
                let text = tr!("Its settings are only known while it is plugged in.");
                div().text_sm().text_color(muted).child(text)
            });
            let fields: Vec<_> =
                fields.into_iter().map(|at| self.field(at, cx).into_any_element()).collect();
            v_flex()
                .flex_shrink_0()
                .gap_2()
                .child(div().font_semibold().child(group.name))
                .children(
                    group
                        .problem
                        .map(|text| div().text_sm().text_color(danger).child(heard(&text))),
                )
                .children(nothing)
                .child(h_flex().flex_wrap().gap_y_2().items_start().children(fields))
        });
        let groups: Vec<_> = groups.collect();
        let list = v_flex()
            .id("device-settings")
            .max_h(room.min(rems(HEIGHT).to_pixels(rem)))
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .gap_4()
            .children(groups);
        div().relative().child(list).vertical_scrollbar(&self.scroll)
    }
}

/// Starts at the connections of this universe.
pub fn ask_for_settings(
    session: Entity<Session>,
    kind: &str,
    universe: u16,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| Form::new(session, kind, universe, window, cx));
    let (asked, filled) = (form.clone(), form.clone());
    let fields = form.read(cx).fields.iter();
    let first =
        fields.filter(|field| lines::universe_of(field.connection) == universe).find_map(|field| {
            match &field.control {
                Control::Text(input) => Some(input.clone()),
                _ => None,
            }
        });
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let title = tr!("Configure {kind}", kind);
    let label = title.clone();
    ask_when(title, form, (tr!("OK"), ready), width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        if !form.is_ready(cx) {
            return false;
        }
        let session = form.session.clone();
        let (commands, lost) = form.commands(&session.read(cx).ahead());
        let lost = lost.into_iter().collect::<Vec<_>>().join("; ");
        session.update(cx, |session, cx| {
            if !commands.is_empty() {
                session.edit(label.clone(), commands, cx);
            }
            if !lost.is_empty() {
                session.tell(
                    tr!("Not changed, because the connection is another one now: {lost}", lost),
                    cx,
                );
            }
        });
        true
    });
    // What is typed must not go to a connection that is out of sight.
    if let Some(first) = first {
        first.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{DeviceOption, OptionKind};

    use super::{is_valid, label_of, values_of};

    #[test]
    fn only_values_of_a_setting_are_taken() {
        let port = OptionKind::Number { min: 1, max: 65535 };
        let taken = ["1", "65535", "0", "x", ""].map(|text| is_valid(&port, text));
        assert_eq!(taken, [true, true, false, false, false]);
        let taken = ["10.0.0.1", "10.0.0", "host"].map(|text| is_valid(&OptionKind::Address, text));
        assert_eq!(taken, [true, false, false]);
    }

    #[test]
    fn midi_channels_count_from_one() {
        let option = DeviceOption::new("midichannel", OptionKind::Number { min: 0, max: 16 });
        let all = values_of(&option, &[]).unwrap();
        assert_eq!(all[0], ("0".into(), "1".into()));
        assert_eq!(all[16], ("16".into(), "1-16".into()));
    }

    #[test]
    fn an_unknown_setting_keeps_its_name() {
        let labels = ["outputUni", "pinUsage-3", "other"].map(label_of);
        assert_eq!(labels, ["Art-Net universe", "GPIO 3", "other"]);
    }
}
