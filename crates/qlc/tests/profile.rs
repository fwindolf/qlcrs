//! Input profiles, written and read again.

use qlcrs_core::{ControlKind, InputProfile, InputProtocol, ProfileControl};
use qlcrs_qlc::{read_profile, write_profile};

#[test]
fn a_profile_survives_writing() {
    let kinds = [
        ControlKind::Slider,
        ControlKind::Knob,
        ControlKind::Encoder,
        ControlKind::Button,
        ControlKind::NextPage,
        ControlKind::PreviousPage,
        ControlKind::PageSet,
        ControlKind::Other,
    ];
    let controls = kinds.into_iter().zip(0..).map(|(kind, number)| {
        let name = format!("<{number}> & \"more\"");
        (number * 4096, ProfileControl { name, kind, ..ProfileControl::default() })
    });
    let mut profile = InputProfile {
        manufacturer: "Maker".into(),
        model: "Pads 2".into(),
        note_off: false,
        controls: controls.collect(),
        colours: [(0, ("Off".into(), 0)), (5, ("Red".into(), 0xff_0000))].into(),
        variants: [(0, "Dark".into()), (15, "Full".into())].into(),
        ..InputProfile::default()
    };
    let change = |profile: &mut InputProfile, number, change: fn(&mut ProfileControl)| {
        change(profile.controls.get_mut(&number).unwrap());
    };
    change(&mut profile, 0, |slider| (slider.relative, slider.sensitivity) = (true, 90));
    change(&mut profile, 2 * 4096, |encoder| encoder.sensitivity = 7);
    change(&mut profile, 3 * 4096, |pad| {
        (pad.extra_press, pad.off, pad.on, pad.variant) = (true, 3, 99, Some(0));
    });
    for protocol in [
        InputProtocol::Midi,
        InputProtocol::Os2l,
        InputProtocol::Osc,
        InputProtocol::Hid,
        InputProtocol::Dmx,
        InputProtocol::Enttec,
    ] {
        profile.protocol = protocol;
        assert_eq!(read_profile(&write_profile(&profile)).as_ref(), Ok(&profile));
    }
}

#[test]
fn a_name_keeps_its_spaces() {
    // QLC+ finds the profile of a project only by exactly the same name.
    let profile = InputProfile {
        manufacturer: " Maker".into(),
        model: "Pads ".into(),
        ..InputProfile::default()
    };
    let again = read_profile(&write_profile(&profile)).unwrap();
    assert_eq!(again.name(), " Maker Pads ");
}
