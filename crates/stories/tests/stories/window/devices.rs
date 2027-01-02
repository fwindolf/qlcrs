//! Universes, and the devices that are connected with them. The devices are only simulated,
//! except in `adapters`.

mod adapters;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use qlcrs_api::{AdapterState, ConnectionState, Devices};
use qlcrs_core::{
    ControlKind, DeviceOption, DeviceRef, InputProfile, KnownDevice, OptionKind, Passthrough,
    Patch, ProfileControl, Role, SoundDevices, Universe,
};
use qlcrs_qlc::{read_profile, write_profile};
use qlcrs_ui::session::{ControlUsed, SoundLevel};
use qlcrs_ui::settings::Skin;
use qlcrs_ui::testing::own_library;
use qlcrs_ui::theme::{change_skin, skin};

use adapters::{artnet_input, artnet_nodes, device_replug, loopback, midi_clock, os2l, osc, sacn};

use super::*;

pub fn tests() -> Vec<Test> {
    tests![
        universe_add,
        universe_delete,
        universe_rename,
        universe_output,
        universe_input,
        universe_feedback,
        universe_passthrough,
        universe_disconnect,
        audio_input,
        audio_output,
        input_activity,
        device_list,
        device_replug,
        device_missing,
        device_same_model,
        midi_options,
        artnet_output,
        artnet_nodes,
        artnet_input,
        sacn,
        osc,
        midi_clock,
        os2l,
        loopback,
        profile_choose,
        profile_own,
        profile_edit,
        profile_detect,
        profile_control_kind,
        profile_relative,
        profile_extra_press,
        profile_feedback_defaults,
        profile_colours,
        controller_picture,
        profile_delete,
    ]
}

/// The last universe of the project, which has only an output.
const OLD: u16 = 2;

/// Two equal pads and a network card.
fn known() -> BTreeMap<String, Vec<KnownDevice>> {
    let pad = |port: &str| {
        let device = DeviceRef { id: Some(port.into()), name: Some("Pads".into()), line: None };
        let channel = DeviceOption::new("midichannel", OptionKind::Number { min: 0, max: 16 });
        let template = DeviceOption::new("initmessage", OptionKind::MidiTemplate);
        let roles = [Role::Input, Role::Output, Role::Feedback];
        let roles = roles.map(|role| (role, vec![channel.clone(), template.clone()])).into();
        KnownDevice { device, name: "Pads".into(), roles, output_line: None }
    };
    let options = vec![
        DeviceOption::new("outputIP", OptionKind::Address),
        DeviceOption::new("outputUni", OptionKind::Number { min: 0, max: 32767 }),
        DeviceOption::new("multicast", OptionKind::Switch),
    ];
    let card = KnownDevice {
        device: DeviceRef { id: Some("192.0.2.7".into()), ..DeviceRef::default() },
        name: "192.0.2.7".into(),
        roles: [(Role::Output, options)].into(),
        output_line: None,
    };
    let sound = |name: &str, roles: &[Role]| {
        let device = DeviceRef { id: Some(name.into()), name: Some(name.into()), line: None };
        let roles = roles.iter().map(|role| (*role, Vec::new())).collect();
        KnownDevice { device, name: name.into(), roles, output_line: None }
    };
    let sounds = vec![sound("Hall", &[Role::Output]), sound("Desk", &[Role::Input, Role::Output])];
    [
        ("Audio".into(), sounds),
        ("ArtNet".into(), vec![card]),
        ("MIDI".into(), vec![pad("usb-1"), pad("usb-2")]),
    ]
    .into()
}

/// The engine of a test has no programs for devices, so it forgets them with each connection.
fn plug_in(screen: &Screen, cx: &mut TestAppContext) {
    screen.settle(cx);
    let known = known();
    let now = screen.session.read_with(cx, |session, _| session.now().devices.clone());
    let connections = now.connections.iter().map(|&(it, _)| (it, ConnectionState::Connected));
    let adapters = known.keys().map(|name| (name.clone(), AdapterState::Running)).collect();
    let connections = connections.collect();
    screen.plug_in(Devices { adapters, connections, known, ..now }, cx);
}

fn in_devices(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
        screen.click("Inputs/Outputs", cx);
        plug_in(screen, cx);
        story(screen, cx);
    });
}

fn universe(session: &Session, id: u16) -> Universe {
    session.now().show.universes.get(&id).cloned().unwrap_or_default()
}

fn select(screen: &Screen, id: u16, cx: &mut TestAppContext) {
    screen.click(("universe", usize::from(id)), cx);
}

fn open_tab(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("device-tabs").click(tab, cx);
    })
    .unwrap();
}

/// Ticks a device, by its kind and port.
fn tick(screen: &Screen, role: &str, device: &str, cx: &mut TestAppContext) {
    screen.click(SharedString::from(format!("{role}-{device}")), cx);
    plug_in(screen, cx);
}

fn id_of(patch: Option<&Patch>) -> Option<&str> {
    patch?.device.id.as_deref()
}

fn universe_add() {
    in_devices("story-universe-add", |screen, cx| {
        screen.click("add-universe", cx);
        screen.wait(cx, |session| session.now().show.universe_range() == (0..4));
        // It is selected.
        type_into(screen, "universe-name", "New", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| universe(session, 3).name == "New");
    });
}

fn universe_delete() {
    in_devices("story-universe-delete", |screen, cx| {
        // Only the last one can be deleted.
        screen.click("delete-universe", cx);
        screen.settle(cx);
        let range = |session: &Session| session.now().show.universe_range();
        assert_eq!(screen.session.read_with(cx, |session, _| range(session)), 0..3);
        select(screen, OLD, cx);
        screen.click("delete-universe", cx);
        screen.wait(cx, |session| range(session) == (0..2));
        screen.click("undo", cx);
        screen.wait(cx, |session| universe(session, OLD).name == "Old");
        // A name that is still typed does not bring it back.
        select(screen, OLD, cx);
        type_into(screen, "universe-name", "Typed", cx);
        screen.click("delete-universe", cx);
        screen.wait(cx, |session| range(session) == (0..2));
        screen.settle(cx);
        assert_eq!(screen.session.read_with(cx, |session, _| range(session)), 0..2);
        screen.click("undo", cx);
        screen.wait(cx, |session| range(session) == (0..3));

        let told = |session: &Session| session.notice.clone().unwrap_or_default();
        screen.session.update(cx, |session, cx| {
            let show = session.ahead();
            let (&id, fixture) = show.fixtures.first_key_value().unwrap();
            let moved = Fixture { universe: OLD, ..fixture.clone() };
            session.edit("Move".into(), vec![Command::PutFixture(id, moved)], cx);
        });
        screen.settle(cx);
        select(screen, OLD, cx);
        screen.click("delete-universe", cx);
        let text = "is deleted. 1 fixture still has an address there.";
        screen.wait(cx, |session| range(session) == (0..2) && told(session).ends_with(text));
        // It is not true anymore.
        screen.click("undo", cx);
        screen.wait(cx, |session| range(session) == (0..3) && told(session).is_empty());

        // The lights would go out in the middle of a show.
        screen.session.update(cx, |session, cx| session.act(LiveAction::Operate(true), cx));
        screen.wait(cx, |session| session.now().live.operating);
        screen.click("delete-universe", cx);
        screen.settle(cx);
        assert_eq!(screen.session.read_with(cx, |session, _| range(session)), 0..3);
    });
}

fn universe_rename() {
    in_devices("story-universe-rename", |screen, cx| {
        select(screen, 1, cx);
        type_into(screen, "universe-name", "Front", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| universe(session, 1).name == "Front");
        // A name that is still typed belongs to the universe that it was typed for.
        type_into(screen, "universe-name", "Back", cx);
        select(screen, OLD, cx);
        screen.wait(cx, |session| universe(session, 1).name == "Back");
        let other = screen.session.read_with(cx, |session, _| universe(session, OLD).name);
        assert_eq!(other, "Old");
    });
}

fn universe_output() {
    in_devices("story-universe-output", |screen, cx| {
        select(screen, 0, cx);
        for (device, id) in [("ArtNet-192.0.2.7", "192.0.2.7"), ("MIDI-usb-2", "usb-2")] {
            tick(screen, "Output", device, cx);
            // The second one takes the place of the first.
            screen.wait(cx, |session| {
                let outputs = universe(session, 0).outputs;
                outputs.len() == 1 && id_of(outputs.first()) == Some(id)
            });
        }
        // The same device cannot be for feedback, too.
        tick(screen, "Feedback", "MIDI-usb-2", cx);
        let feedback = screen.session.read_with(cx, |session, _| universe(session, 0).feedback);
        assert_eq!(feedback, None);
    });
}

fn universe_input() {
    in_devices("story-universe-input", |screen, cx| {
        select(screen, 0, cx);
        tick(screen, "Input", "MIDI-usb-1", cx);
        screen.wait(cx, |session| id_of(universe(session, 0).input.as_ref()) == Some("usb-1"));
    });
}

fn universe_feedback() {
    in_devices("story-universe-feedback", |screen, cx| {
        select(screen, 0, cx);
        tick(screen, "Input", "MIDI-usb-1", cx);
        tick(screen, "Feedback", "MIDI-usb-1", cx);
        screen.wait(cx, |session| {
            let universe = universe(session, 0);
            id_of(universe.input.as_ref()) == Some("usb-1") && universe.feedback == universe.input
        });
    });
}

fn universe_passthrough() {
    in_devices("story-universe-passthrough", |screen, cx| {
        let passes = |mode| move |session: &Session| universe(session, 1).passthrough == mode;
        for mode in [Some(Passthrough::Highest), None] {
            select(screen, 1, cx);
            screen.click("passthrough", cx);
            screen.wait(cx, passes(mode));
            screen.session.read_with(cx, |session, _| {
                assert_eq!(universe(session, 0).passthrough, None);
            });
            select(screen, 0, cx);
        }

        // QLC+ 5 has more kinds.
        let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../qlc/tests/show.qxw");
        let project = std::fs::read_to_string(project).unwrap();
        let project = project.replace("<Version>4.14.3<", "<Version>5.4.0<");
        let path = std::env::temp_dir().join(format!("qlcrs-pass-{}.qxw", std::process::id()));
        std::fs::write(&path, project).unwrap();
        let chosen = path.clone();
        screen.session.update(cx, |session, cx| session.open(chosen, cx));
        screen.wait(cx, |session| session.now().is_qlc5);
        plug_in(screen, cx);
        select(screen, 1, cx);
        screen.click("passthrough", cx);
        choose(screen, 2, cx);
        screen.wait(cx, passes(Some(Passthrough::Latest)));
        std::fs::remove_file(path).unwrap();
    });
}

/// Ticks a device for sound and takes the tick away again.
fn choose_sound(name: &str, tick: &str, device: &str, role: Role) {
    in_devices(&format!("story-{name}"), |screen, cx| {
        open_tab(screen, 2, cx);
        let button = SharedString::from(format!("audio-{tick}"));
        for wanted in [Some(device), None] {
            screen.click(button.clone(), cx);
            screen.wait(cx, |session| {
                let SoundDevices { input, output } = &session.now().devices.sound_devices;
                let (chosen, other) = match role {
                    Role::Input => (input, output),
                    _ => (output, input),
                };
                other.is_none() && chosen.as_ref().and_then(|it| it.name.as_deref()) == wanted
            });
            plug_in(screen, cx);
        }
    });
}

fn audio_input() {
    choose_sound("audio-input", "Input-Desk", "Desk", Role::Input);
    in_devices("story-audio-level", |screen, cx| {
        open_tab(screen, 2, cx);
        let level = |cx: &mut TestAppContext| {
            screen.session.update(cx, |_, cx| cx.emit(SoundLevel(0.5)));
            cx.run_until_parked();
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                let bar = window.find("sound-level-now").bounds().size.width;
                bar / window.find("sound-level").bounds().size.width
            })
            .unwrap()
        };
        assert_eq!(level(cx), 0.0);
        screen.click("monitor-level", cx);
        assert!((level(cx) - 0.5).abs() < 0.01);
        screen.click("monitor-level", cx);
        assert_eq!(level(cx), 0.0);
    });
}

fn audio_output() {
    choose_sound("audio-output", "Output-Hall", "Hall", Role::Output);
}

fn universe_disconnect() {
    in_devices("story-universe-disconnect", |screen, cx| {
        select(screen, 0, cx);
        for role in ["Input", "Output"] {
            tick(screen, role, "MIDI-usb-1", cx);
        }
        let used = |session: &Session| {
            let universe = universe(session, 0);
            (universe.input.is_some(), universe.outputs.len())
        };
        screen.wait(cx, |session| used(session) == (true, 1));
        screen.session.update(cx, |session, cx| {
            let commands =
                session.ahead().change_universe(0, |it| it.profile = Some("Pads".into()));
            session.edit("Choose".into(), commands, cx);
        });
        screen.wait(cx, |session| universe(session, 0).profile.is_some());
        plug_in(screen, cx);
        tick(screen, "Input", "MIDI-usb-1", cx);
        screen.wait(cx, |session| used(session) == (false, 1));
        // The profile was for that device.
        assert_eq!(screen.session.read_with(cx, |it, _| universe(it, 0).profile), None);
        tick(screen, "Output", "MIDI-usb-1", cx);
        screen.wait(cx, |session| used(session) == (false, 0));

        // A project of QLC+ 5 can have several outputs. A second click on the same tick is not for the next one.
        screen.session.update(cx, |session, cx| {
            let outputs = ["usb-1", "usb-2"].map(|port| Patch {
                adapter: "MIDI".into(),
                device: DeviceRef { id: Some(port.into()), ..DeviceRef::default() },
                options: BTreeMap::new(),
            });
            let patched = Universe { outputs: outputs.into(), ..universe(session, 0) };
            session.edit("Connect".into(), vec![Command::PutUniverse(0, patched)], cx);
        });
        screen.wait(cx, |session| used(session) == (false, 2));
        plug_in(screen, cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            for _ in 0..2 {
                window.click("Output-MIDI-usb-1", cx);
            }
        })
        .unwrap();
        screen.settle(cx);
        let left = screen.session.read_with(cx, |session, _| universe(session, 0).outputs);
        assert_eq!(left.iter().map(|it| id_of(Some(it))).collect::<Vec<_>>(), [Some("usb-2")]);
        plug_in(screen, cx);
        // Ticked again, it does not take the place of the other one.
        tick(screen, "Output", "MIDI-usb-1", cx);
        screen.wait(cx, |session| used(session) == (false, 2));
    });
}

fn input_activity() {
    in_devices("story-input-activity", |screen, cx| {
        let sign =
            |universe: usize, cx: &mut TestAppContext| is_there(screen, ("signal", universe), cx);
        assert!(!sign(1, cx));
        let used = ControlUsed { universe: 1, channel: 7, value: 99, name: None };
        screen.session.update(cx, |_, cx| cx.emit(used));
        assert!(sign(1, cx));
        assert!(!sign(2, cx), "only the universe that it came from");
        cx.executor().advance_clock(Duration::from_millis(200));
        assert!(sign(1, cx));
        cx.executor().advance_clock(Duration::from_millis(200));
        assert!(!sign(1, cx));
    });
}

fn device_list() {
    in_devices("story-device-list", |screen, cx| {
        for device in ["device-ArtNet-192.0.2.7", "device-MIDI-usb-1", "device-MIDI-usb-2"] {
            assert!(sees(screen, device, cx), "{device}");
        }
        assert!(!sees(screen, "Input-ArtNet-192.0.2.7", cx), "it has no input");
    });
}

fn device_missing() {
    in_devices("story-device-missing", |screen, cx| {
        // "Pad" of the project is not there, and the two that are there have another name.
        select(screen, 1, cx);
        assert!(sees(screen, "device-MIDI-Pad", cx));
        type_into(screen, "universe-name", "Front", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| universe(session, 1).name == "Front");
        let patch = screen.session.read_with(cx, |session, _| universe(session, 1).input);
        assert_eq!(id_of(patch.as_ref()), Some("Pad"), "it is kept");
    });
}

fn device_same_model() {
    in_devices("story-device-same-model", |screen, cx| {
        for (universe, device) in [(0, "MIDI-usb-1"), (OLD, "MIDI-usb-2")] {
            select(screen, universe, cx);
            tick(screen, "Input", device, cx);
        }
        // The first one belongs to another universe.
        tick(screen, "Input", "MIDI-usb-1", cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            let inputs = [0, OLD].map(|id| universe(session, id).input.unwrap().device.id.unwrap());
            assert_eq!(inputs, ["usb-1", "usb-2"]);
        });
    });
}

/// The settings of the output of the first universe.
fn settings(session: &Session) -> BTreeMap<String, String> {
    universe(session, 0).outputs.first().map(|patch| patch.options.clone()).unwrap_or_default()
}

/// Connects a device and opens the settings of its kind.
fn configure(screen: &Screen, device: &str, button: &'static str, cx: &mut TestAppContext) {
    select(screen, 0, cx);
    tick(screen, "Output", device, cx);
    screen.click(button, cx);
    screen.settle(cx);
}

fn midi_options() {
    in_devices("story-midi-options", |screen, cx| {
        configure(screen, "MIDI-usb-1", "configure-MIDI", cx);
        screen.click("option midichannel 0", cx);
        choose(screen, 3, cx);
        screen.click("option initmessage 1", cx);
        // It starts at "None".
        choose(screen, 1, cx);
        screen.settle(cx);
        screen.click("take", cx);
        let message =
            |session: &Session| session.now().show.midi_templates.get("Session mode").cloned();
        screen.wait(cx, |session| message(session) == Some(vec![0xf0, 1, 0xf7]));
        let options = screen.session.read_with(cx, |session, _| settings(session));
        // Channels count from 0 in the file.
        assert_eq!((&*options["midichannel"], &*options["initmessage"]), ("2", "Session mode"));
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| settings(session).is_empty() && message(session).is_none());

        // If the show has one with that name, other devices may use it, and it stays as it is.
        let own = vec![0xf0, 9, 0xf7];
        screen.session.update(cx, |session, cx| {
            let put = Command::PutMidiTemplate("Session mode".into(), own.clone());
            session.edit("Add".into(), vec![put], cx);
        });
        screen.wait(cx, |session| message(session).as_ref() == Some(&own));
        plug_in(screen, cx);
        screen.click("configure-MIDI", cx);
        screen.settle(cx);
        screen.click("option initmessage 1", cx);
        choose(screen, 1, cx);
        screen.settle(cx);
        screen.click("take", cx);
        screen.wait(cx, |session| settings(session).contains_key("initmessage"));
        assert_eq!(screen.session.read_with(cx, |session, _| message(session)), Some(own));
    });
    adapters::midi_options_arrive();
}

fn artnet_output() {
    in_devices("story-artnet-output", |screen, cx| {
        screen.click("configure-ArtNet", cx);
        // The first connection is that of "Stage".
        type_into(screen, "option outputIP 0", "192.0.2", cx);
        type_into(screen, "option outputUni 1", "5", cx);
        // Not with half of an address.
        screen.click("take", cx);
        screen.settle(cx);
        let output = |session: &Session| universe(session, 1).outputs.remove(0).options;
        assert_eq!(screen.session.read_with(cx, |it, _| output(it))["outputUni"], "3");
        type_into(screen, "option outputIP 0", "192.0.2.44", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| output(session)["outputIP"] == "192.0.2.44");
        let options = screen.session.read_with(cx, |session, _| output(session));
        assert_eq!((&*options["outputUni"], &*options["transmitMode"]), ("5", "Partial"));
        assert!(sees(screen, "device-ArtNet-192.0.2.7", cx), "the list stays open");
        for on in ["1", "0"] {
            screen.click("configure-ArtNet", cx);
            screen.click(("switch", 2_usize), cx);
            screen.click("take", cx);
            screen.wait(cx, |it| output(it).get("multicast").is_some_and(|value| value == on));
        }
        // It starts at the universe that is selected.
        select(screen, OLD, cx);
        screen.click("configure-ArtNet", cx);
        screen.write("192.0.2.50", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let options = &universe(session, OLD).outputs[0].options;
            options.get("outputIP").is_some_and(|address| address == "192.0.2.50")
        });
        // Somebody else deletes the universe meanwhile. It does not come back.
        screen.click("configure-ArtNet", cx);
        screen.write("192.0.2.60", cx);
        screen.session.update(cx, |session, cx| {
            let commands = session.ahead().delete_last_universe().unwrap();
            session.edit("Delete".into(), commands, cx);
        });
        screen.wait(cx, |session| session.now().show.universe_range() == (0..2));
        screen.click("take", cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.universe_range(), 0..2);
            assert!(session.notice.as_ref().unwrap().starts_with("Not changed"));
        });
    });
    adapters::artnet_packets_arrive();
}

fn profile_choose() {
    in_devices("story-profile-choose", |screen, cx| {
        open_tab(screen, 1, cx);
        // Without an input, there is nothing to name.
        select(screen, 0, cx);
        click(screen, "profile Maker Pads", cx);
        screen.settle(cx);
        let profile = |session: &Session, id| universe(session, id).profile;
        assert_eq!(screen.session.read_with(cx, |session, _| profile(session, 0)), None);
        select(screen, 1, cx);
        // Who only wants to edit one does not choose it.
        click(screen, "profile-row Maker Pads", cx);
        screen.settle(cx);
        let before = screen.session.read_with(cx, |session, _| profile(session, 1));
        assert_eq!(before.as_deref(), Some("Test Pad"));
        click(screen, "profile Maker Pads", cx);
        screen.wait(cx, |session| profile(session, 1).as_deref() == Some("Maker Pads"));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(session.now().show.profiles["Maker Pads"].controls[&7].name, "Pad 8");
        });
        click(screen, "profile None", cx);
        screen.wait(cx, |session| profile(session, 1).is_none());
        // The same with keys, from the chosen one on.
        screen.press(&["down"], cx);
        // A change by somebody else does not move the selection.
        screen.session.update(cx, |session, cx| {
            let commands =
                session.ahead().change_universe(0, |universe| universe.name = "X".into());
            session.edit("Rename".into(), commands, cx);
        });
        screen.wait(cx, |session| universe(session, 0).name == "X");
        screen.press(&["space"], cx);
        screen.wait(cx, |session| profile(session, 1).is_some());
    });
}

/// Turns to a tab of the editor of profiles.
fn profile_tab(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.within("profile-tabs").click(tab, cx);
    })
    .unwrap();
}

/// Opens "Maker Pads", which has only control 8, in the editor.
fn edit_pads(screen: &Screen, cx: &mut TestAppContext) {
    open_tab(screen, 1, cx);
    select(screen, 1, cx);
    until_there(screen, SharedString::from("profile Maker Pads"), cx);
    click(screen, "profile Maker Pads", cx);
    screen.wait(cx, |session| {
        let is_known = session.now().show.profiles.contains_key("Maker Pads");
        universe(session, 1).profile.is_some() && is_known
    });
    screen.click("edit-profile", cx);
    until_there(screen, ("profile-channel", 7_usize), cx);
}

fn pads(session: &Session) -> &InputProfile {
    &session.now().show.profiles["Maker Pads"]
}

/// What the files of the user hold.
fn own_profiles(folder: &Path) -> Vec<InputProfile> {
    // Its name differs by system, and some systems find it under both.
    let mut folders = ["inputprofiles", "InputProfiles"].into_iter();
    let files = folders.find_map(|name| std::fs::read_dir(folder.join(name)).ok());
    files
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| read_profile(&std::fs::read_to_string(file.path()).unwrap()).unwrap())
        .collect()
}

fn own_folder(story: &str) -> PathBuf {
    own_library(&format!("qlcrs-ui-{story}-{}", std::process::id()))
}

fn profile_own() {
    let profile = |model: &str| {
        let name = ProfileControl { name: "First".into(), ..ProfileControl::default() };
        let (manufacturer, controls) = ("Own".into(), [(7, name)].into());
        let model = model.into();
        InputProfile { manufacturer, model, controls, ..InputProfile::default() }
    };
    let folder = own_folder("story-profile-own");
    // Windows and macOS also find it like this.
    let own = folder.join("inputprofiles");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("Any.qxi"), write_profile(&profile("Knobs"))).unwrap();
    let shows = folder.join("shows");
    std::fs::create_dir_all(&shows).unwrap();
    std::fs::write(shows.join("Other.qxi"), write_profile(&profile("Faders"))).unwrap();
    std::fs::write(shows.join("Broken.qxi"), "nothing").unwrap();
    in_devices("story-profile-own", |screen, cx| {
        open_tab(screen, 1, cx);
        select(screen, 1, cx);
        until_there(screen, SharedString::from("profile Own Knobs"), cx);
        click(screen, "profile Own Knobs", cx);
        let has = |session: &Session, name: &str| {
            let profiles = &session.now().show.profiles;
            universe(session, 1).profile.as_deref() == Some(name)
                && profiles.get(name).is_some_and(|it| it.controls[&7].name == "First")
        };
        screen.wait(cx, |session| has(session, "Own Knobs"));

        // The one beside a project can be chosen, too.
        let project = std::fs::read_to_string(project()).unwrap();
        let path = shows.join("Show.qxw");
        std::fs::write(&path, project.replace("Profile=\"Test Pad\"", "")).unwrap();
        // The first show has unsaved changes, which nobody asks about here.
        screen.session.update(cx, |session, cx| session.open(path, cx));
        until_there(screen, SharedString::from("profile Own Faders"), cx);
        select(screen, 1, cx);
        click(screen, "profile Own Faders", cx);
        screen.wait(cx, |session| has(session, "Own Faders"));
    });
    std::fs::remove_dir_all(folder).unwrap();
}

fn profile_edit() {
    let folder = own_folder("story-profile-edit");
    in_devices("story-profile-edit", |screen, cx| {
        open_tab(screen, 1, cx);
        screen.click("add-profile", cx);
        // Without a name there is nothing to save.
        screen.click("take", cx);
        assert!(is_there(screen, "manufacturer", cx));
        type_into(screen, "manufacturer", "Own", cx);
        type_into(screen, "model", "Keys", cx);
        profile_tab(screen, 1, cx);
        screen.click("add-channel", cx);
        screen.write("Key C4", cx);
        // The note 60 has number 189.
        type_into(screen, "Number", "189", cx);
        screen.press(&["enter"], cx);
        until_there(screen, ("profile-channel", 188_usize), cx);
        // The same number again is refused.
        screen.click("add-channel", cx);
        type_into(screen, "Number", "189", cx);
        assert!(is_there(screen, "channel-taken", cx));
        type_into(screen, "Number", "190", cx);
        assert!(!is_there(screen, "channel-taken", cx));
        screen.press(&["enter"], cx);
        until_there(screen, ("profile-channel", 189_usize), cx);
        screen.click("remove-channel", cx);
        assert!(!is_there(screen, ("profile-channel", 189_usize), cx));
        screen.click("take", cx);
        until_there(screen, SharedString::from("profile Own Keys"), cx);
        let [saved] = &own_profiles(&folder)[..] else { panic!("one file") };
        let control = ProfileControl { name: "Key C4".into(), ..ProfileControl::default() };
        assert_eq!(saved.controls, [(188, control)].into());

        // A change of one that is in use reaches its universes at once.
        edit_pads(screen, cx);
        screen.click("edit-channel", cx);
        type_into(screen, "channel-name", "First pad", cx);
        type_into(screen, "Number", "9", cx);
        screen.press(&["enter"], cx);
        until_there(screen, ("profile-channel", 8_usize), cx);
        // The list has the keys again.
        screen.press(&["enter"], cx);
        assert!(is_there(screen, "channel-name", cx));
        screen.press(&["escape"], cx);
        // Nothing that was entered is lost by a slip.
        screen.press(&["escape"], cx);
        click(screen, "Keep editing", cx);
        assert!(is_there(screen, ("profile-channel", 8_usize), cx));
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let controls = &pads(session).controls;
            controls.len() == 1 && controls.get(&8).is_some_and(|it| it.name == "First pad")
        });
        assert_eq!(own_profiles(&folder).len(), 2);
        // Undo is for the show.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| pads(session).controls.contains_key(&7));
    });
    std::fs::remove_dir_all(folder).unwrap();
}

fn profile_detect() {
    let folder = own_folder("story-profile-detect");
    in_devices("story-profile-detect", |screen, cx| {
        edit_pads(screen, cx);
        let send = |channel, value, cx: &mut TestAppContext| {
            let used = ControlUsed { universe: 1, channel, value, name: None };
            screen.session.update(cx, |_, cx| cx.emit(used));
            cx.run_until_parked();
        };
        // Until it is asked for, a control is only shown.
        send(20, 255, cx);
        assert!(!is_there(screen, ("profile-channel", 20_usize), cx));
        send(7, 255, cx);
        assert!(is_there(screen, ("used", 7_usize), cx));
        screen.click("detect", cx);
        for (channel, values) in [(20, &[255, 0, 255][..]), (21, &[3, 4, 5]), (7, &[255, 0])] {
            values.iter().for_each(|&value| send(channel, value, cx));
        }
        // Escape only ends the detection.
        screen.press(&["escape"], cx);
        send(22, 255, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| pads(session).controls.len() == 3);
        let found = screen.session.read_with(cx, |session, _| {
            let controls = pads(session).controls.iter();
            controls.map(|(id, it)| (*id, it.name.clone(), it.kind)).collect::<Vec<_>>()
        });
        // Without a change it closes at once, and with one after a question.
        screen.click("edit-profile", cx);
        until_there(screen, "edit-channel", cx);
        screen.press(&["escape"], cx);
        assert!(!is_there(screen, "edit-channel", cx));
        screen.click("edit-profile", cx);
        until_there(screen, "edit-channel", cx);
        screen.click("extra-press", cx);
        screen.press(&["escape"], cx);
        click(screen, "Discard", cx);
        screen.settle(cx);
        assert!(!is_there(screen, "edit-channel", cx));
        let found: Vec<_> = found.iter().map(|(id, name, kind)| (*id, &**name, *kind)).collect();
        let (button, slider) = (ControlKind::Button, ControlKind::Slider);
        let wanted = [(7, "Pad 8", button), (20, "Button 21", button), (21, "Slider 22", slider)];
        assert_eq!(found, wanted);
    });
    std::fs::remove_dir_all(folder).unwrap();
}

/// Changes the only control of "Maker Pads" in the editor, saves that and gives what the show has then.
/// What a control does with it is tested with the engine.
fn change_pad(
    story: &str,
    change: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
    expected: impl Fn(&InputProfile, &ProfileControl) -> bool + RefUnwindSafe,
) {
    let folder = own_folder(story);
    in_devices(story, |screen, cx| {
        edit_pads(screen, cx);
        change(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| {
            let profile = pads(session);
            expected(profile, &profile.controls[&7])
        });
    });
    std::fs::remove_dir_all(folder).unwrap();
}

/// Takes the first kind of the list, which is the slider.
fn make_slider(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("edit-channel", cx);
    screen.click("channel-kind", cx);
    screen.press(&["up", "up", "up", "enter"], cx);
    screen.click("channel-name", cx);
    screen.press(&["enter"], cx);
    until_there(screen, "movement", cx);
}

fn profile_control_kind() {
    change_pad("story-profile-kind", make_slider, |_, pad| pad.kind == ControlKind::Slider);
}

fn profile_relative() {
    let change = |screen: &Screen, cx: &mut TestAppContext| {
        make_slider(screen, cx);
        screen.click("movement", cx);
        choose(screen, 1, cx);
        // What is still being typed counts.
        type_into(screen, "sensitivity", "55", cx);
    };
    change_pad("story-profile-relative", change, |_, pad| pad.relative && pad.sensitivity == 55);
}

fn profile_extra_press() {
    let change = |screen: &Screen, cx: &mut TestAppContext| screen.click("extra-press", cx);
    change_pad("story-profile-press", change, |_, pad| pad.extra_press);
}

fn profile_feedback_defaults() {
    let change = |screen: &Screen, cx: &mut TestAppContext| {
        type_into(screen, "lower-value", "3", cx);
        type_into(screen, "upper-value", "99", cx);
    };
    change_pad("story-profile-feedback", change, |_, pad| (pad.off, pad.on) == (3, 99));
}

fn profile_colours() {
    let change = |screen: &Screen, cx: &mut TestAppContext| {
        profile_tab(screen, 2, cx);
        screen.click("add-colour", cx);
        type_into(screen, "Value", "5", cx);
        type_into(screen, "entry-label", "White", cx);
        screen.press(&["enter"], cx);
        until_there(screen, ("profile-colour", 5_usize), cx);
        profile_tab(screen, 3, cx);
        screen.click("add-midi-channel", cx);
        type_into(screen, "MIDI channel", "7", cx);
        type_into(screen, "entry-label", "Full", cx);
        screen.press(&["enter"], cx);
        until_there(screen, ("profile-midi-channel", 6_usize), cx);
        // A button can use it at once.
        profile_tab(screen, 1, cx);
        screen.click("button-midi-channel", cx);
        choose(screen, 1, cx);
    };
    change_pad("story-profile-colours", change, |profile, pad| {
        profile.colours == [(5, ("White".into(), 0xff_ffff))].into()
            && profile.variants == [(6, "Full".into())].into()
            && pad.variant == Some(6)
    });
}

fn controller_picture() {
    in_devices("story-controller-picture", |screen, cx| {
        let pad = SharedString::from("controller 7");
        open_tab(screen, 1, cx);
        select(screen, 1, cx);
        // The one in the show has no layout.
        screen.settle(cx);
        assert!(!is_there(screen, "controller", cx));
        // To look at it, nobody has to choose it.
        click(screen, "profile-row Maker Pads", cx);
        screen.settle(cx);
        assert_eq!(is_there(screen, "controller", cx), cx.update(|cx| skin(cx)) == Skin::Modern);
        cx.update(|cx| change_skin(Skin::Modern, cx));
        until_there(screen, pad.clone(), cx);
        screen.session.read_with(cx, |session, _| assert!(session.now().show.layouts.is_empty()));
        click(screen, "profile Maker Pads", cx);
        // The show takes it along.
        screen.wait(cx, |session| session.now().show.layouts.contains_key("Maker Pads"));
        until_there(screen, pad.clone(), cx);
        let used = ControlUsed { universe: 1, channel: 7, value: 255, name: None };
        screen.session.update(cx, |_, cx| cx.emit(used));
        until_there(screen, SharedString::from("controller used 7"), cx);
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        screen.settle(cx);
        assert!(!is_there(screen, SharedString::from("controller used 7"), cx));
        click(screen, "profile-row None", cx);
        screen.settle(cx);
        assert!(!is_there(screen, "controller", cx));
    });
}

fn profile_delete() {
    let folder = own_folder("story-profile-delete");
    in_devices("story-profile-delete", |screen, cx| {
        // The one of QLC+ stays.
        edit_pads(screen, cx);
        screen.click("take", cx);
        screen.settle(cx);
        assert_eq!(own_profiles(&folder).len(), 1);
        for answer in ["Cancel", "Delete"] {
            screen.click("delete-profile", cx);
            click(screen, answer, cx);
            screen.settle(cx);
            assert_eq!(own_profiles(&folder).len(), usize::from(answer == "Cancel"));
        }
        screen.wait(cx, |session| universe(session, 1).profile.is_none());
        assert!(sees(screen, "profile Maker Pads", cx), "the one of QLC+ counts again");
        screen.click("delete-profile", cx);
        assert!(!sees(screen, "Delete", cx));
    });
    std::fs::remove_dir_all(folder).unwrap();
}
