use qlcrs_core::{DeviceRef, Role};

use crate::ask::Answers;
use crate::cable::Cable;
use crate::widget::{Port, Protocol, Widget};

/// A cable that is plugged in and known well enough to be used.
#[derive(Clone, Debug)]
pub struct Known {
    pub cable: Cable,
    pub answers: Answers,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The path of the cable, and its port.
    Port(String, Port),
    Missing,
    /// Several fit equally well.
    Ambiguous(Vec<String>),
}

/// Finds the cable of a patch by its serial number, or by its name if it has none. `path` is where the
/// cable was when its position led to it, for cables that nothing else tells apart.
pub fn find(wanted: &DeviceRef, path: Option<&str>, role: Role, known: &[Known]) -> Found {
    let widgets = known.iter().map(|it| (it, Widget::new(&it.cable, &it.answers, None)));
    let Some(text) = wanted.id.as_deref().or(wanted.name.as_deref()) else {
        return wanted.line.map_or(Found::Missing, |line| at(line, role, widgets));
    };
    if let Some(serial) = serial(text) {
        let port = text.rsplit_once(" - (S/N: ").and_then(|(before, _)| before.rsplit_once(" - "));
        let number = port.and_then(|(_, port)| port.rsplit_once(' ')?.1.parse().ok());
        // In any language, an output for DMX has a number and one for MIDI has none.
        let is_midi = port.is_some_and(|(_, port)| port.contains("MIDI"))
            || role == Role::Output && port.is_some() && number.is_none();
        // The port may need a mode that only the patch tells, so any number is fine.
        let port = if is_midi { Port::Midi } else { Port::Dmx(number.unwrap_or(1)) };
        let same: Vec<_> = known.iter().filter(|known| has_serial(known, serial)).collect();
        let there = same.iter().find(|known| path == Some(&known.cable.path));
        return match (there, &same[..]) {
            (Some(known), _) | (None, [known]) => Found::Port(known.cable.path.clone(), port),
            (None, []) => Found::Missing,
            _ => Found::Ambiguous(vec![text.to_owned()]),
        };
    }
    let mut same = Vec::new();
    let is_there = |known: &Known| path.is_none_or(|path| path == known.cable.path);
    for (known, widget) in widgets.filter(|(known, _)| is_there(known)) {
        if widget.port_id(Port::Midi, role == Role::Input).as_deref() == Some(text) {
            same.push((known.cable.path.clone(), Port::Midi));
        } else if role == Role::Input {
            let can_receive = widget.has_input || widget.protocol == Protocol::Open;
            let is_same = can_receive && widget.input_id() == text;
            same.extend(is_same.then(|| (known.cable.path.clone(), Port::Dmx(1))));
        } else {
            let outputs = widget.outputs.iter().filter(|output| widget.output_id(output) == text);
            same.extend(outputs.map(|output| (known.cable.path.clone(), Port::Dmx(output.number))));
        }
    }
    match &same[..] {
        [] => Found::Missing,
        [(path, port)] => Found::Port(path.clone(), *port),
        _ => Found::Ambiguous(vec![text.to_owned(); same.len()]),
    }
}

/// For old projects, which know nothing but a position.
fn at<'a>(line: u32, role: Role, widgets: impl Iterator<Item = (&'a Known, Widget)>) -> Found {
    let mut first = 0;
    for (known, widget) in widgets {
        let (inputs, outputs) = widget.places();
        let places = if role == Role::Input { inputs } else { outputs };
        if line < first + places {
            let place = (line - first) as usize;
            let number = match role {
                Role::Input => (widget.has_input && place == 0).then_some(1),
                _ => widget.outputs.get(place).map(|output| output.number),
            };
            return Found::Port(known.cable.path.clone(), number.map_or(Port::Midi, Port::Dmx));
        }
        first += places;
    }
    Found::Missing
}

/// The part after "S/N". The words before it depend on the language of QLC+.
fn serial(text: &str) -> Option<&str> {
    let (_, rest) = text.rsplit_once("(S/N: ")?;
    rest.strip_suffix(')').filter(|serial| !serial.is_empty())
}

fn has_serial(known: &Known, wanted: &str) -> bool {
    known.answers.serial.as_deref() == Some(wanted) || known.cable.serial == wanted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(path: &str, name: &str, serial: &str, own: Option<&str>) -> Known {
        Known {
            cable: Cable {
                path: path.into(),
                vendor: 0x0403,
                product: 0x6001,
                name: Some(name.into()),
                serial: serial.into(),
            },
            answers: Answers { serial: own.map(String::from), ..Answers::default() },
        }
    }

    fn port(path: &str, number: usize) -> Found {
        Found::Port(path.into(), Port::Dmx(number))
    }

    fn midi_port(path: &str) -> Found {
        Found::Port(path.into(), Port::Midi)
    }

    #[test]
    fn a_cable_is_known_by_its_serial_number() {
        let known = [
            known("open", "FT232R USB UART", "A1", None),
            known("other", "FT232R USB UART", "A2", None),
            known("pro", "DMX USB PRO Mk2", "EN1", Some("2087654")),
        ];
        let find = |text: &str, role| {
            find(
                &DeviceRef { id: Some(text.into()), name: None, line: Some(0) },
                None,
                role,
                &known,
            )
        };
        assert_eq!(find("FT232R USB UART (S/N: A2)", Role::Output), port("other", 1));
        assert_eq!(find("FT232R USB UART (S/N: A2)", Role::Input), port("other", 1));
        // Another one may be at the same position now.
        assert_eq!(find("FT232R USB UART (S/N: A9)", Role::Output), Found::Missing);
        let german = "DMX USB PRO Mk2 - DMX Ausgang 2 - (S/N: 2087654)";
        assert_eq!(find(german, Role::Output), port("pro", 2));
        let midi = "DMX USB PRO Mk2 - MIDI Output - (S/N: 2087654)";
        assert_eq!(find(midi, Role::Output), midi_port("pro"));
        assert_eq!(find(&midi.replace("Output", "Input"), Role::Input), midi_port("pro"));
        assert_eq!(find(&midi.replace("MIDI Output", "Sortie"), Role::Output), midi_port("pro"));
        assert_eq!(
            find("DMX USB PRO Mk2 - DMX Input - (S/N: 2087654)", Role::Input),
            port("pro", 1)
        );
    }

    #[test]
    fn a_cable_without_a_serial_number_must_be_the_only_one_of_its_name() {
        let nano = |path| {
            let mut nano = known(path, "NanoDMX Interface", "", None);
            (nano.cable.vendor, nano.cable.product) = (0x03eb, 0x2018);
            nano
        };
        let wanted = DeviceRef { id: Some("NanoDMX Interface".into()), ..DeviceRef::default() };
        assert_eq!(find(&wanted, None, Role::Output, &[nano("a")]), port("a", 1));
        assert!(matches!(
            find(&wanted, None, Role::Output, &[nano("a"), nano("b")]),
            Found::Ambiguous(_)
        ));
        assert_eq!(find(&wanted, None, Role::Output, &[]), Found::Missing);
        // Its position has led to the first one before.
        let find = |known: &[Known]| find(&wanted, Some("a"), Role::Output, known);
        assert_eq!(find(&[nano("a"), nano("b")]), port("a", 1));
        assert_eq!(find(&[nano("b")]), Found::Missing);
    }

    /// The places are those of `DMXUSBWidget::widgets` in QLC+.
    #[test]
    fn an_old_project_knows_only_the_position() {
        let known = [
            known("open", "FT232R USB UART", "A1", None),
            known("mk2", "DMX USB PRO MK2", "", Some("1")),
            known("pro", "DMX USB PRO", "", Some("2")),
        ];
        let outputs =
            [port("open", 1), port("mk2", 1), port("mk2", 2), midi_port("mk2"), port("pro", 1)];
        let inputs = [port("mk2", 1), midi_port("mk2"), port("pro", 1)];
        for (role, places) in [(Role::Output, &outputs[..]), (Role::Input, &inputs)] {
            let expected = places.iter().chain([&Found::Missing]);
            for (line, expected) in (0..).zip(expected) {
                let wanted = DeviceRef { line: Some(line), ..DeviceRef::default() };
                assert_eq!(find(&wanted, None, role, &known), *expected, "{role:?} {line}");
            }
        }
    }
}
