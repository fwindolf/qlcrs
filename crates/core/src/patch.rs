use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

/// The devices of a universe. A universe exists without this too, it just goes nowhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Universe {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub outputs: Vec<Patch>,
    /// A controller whose faders and buttons belong to this universe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Patch>,
    /// The input profile, which names the faders and buttons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Where the lights of the controller are, usually the controller itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Patch>,
    /// What comes in goes out instead of to the console.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passthrough: Option<Passthrough>,
}

/// Who wins where a universe passes on what it receives. QLC+ 4 only knows [`Self::Highest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Passthrough {
    Highest,
    /// The input or the show, whichever has changed the channel last.
    Latest,
    /// The input, and the show is not seen at all.
    Input,
}

/// A connection to a device.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Patch {
    /// The kind of device, by the name QLC+ uses, such as `ArtNet`.
    pub adapter: String,
    pub device: DeviceRef,
    /// Settings that only the adapter understands, such as `outputIP`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

/// What a project knows about a device. The adapter decides which connected device that is.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceRef {
    /// Stays the same when the device is connected again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The position in the device list of QLC+. It changes when devices come and go, so it only
    /// counts if there is nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// The sound devices of this computer for everything that names none of its own. `None` is the one that the
/// system uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundDevices {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<DeviceRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<DeviceRef>,
}

/// What a connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    /// DMX values go to the device.
    Output,
    /// Faders and buttons come from the device.
    Input,
    /// The lights of a controller.
    Feedback,
}

/// A device that can be used right now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    /// What a patch for it contains.
    pub device: DeviceRef,
    /// For people. Several devices can have the same one.
    pub name: String,
    /// What it can be used for, and the settings that a patch can have for that.
    pub roles: BTreeMap<Role, Vec<DeviceOption>>,
    /// Its position among the outputs, if that is not the one in `device`. A device that is an input as well has
    /// that of the inputs there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_line: Option<u32>,
}

/// Another device in the network that answered a search, such as a converter to DMX.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub address: Ipv4Addr,
    /// What is sent there reaches it, too. `None` if it is in no network of this computer.
    pub broadcast: Option<Ipv4Addr>,
    /// As it calls itself.
    pub name: String,
    pub description: String,
    /// The universes that it takes from the network, in the numbers of its protocol.
    pub universes: Vec<u16>,
    /// It answered before, and no longer does.
    pub is_silent: bool,
}

/// One of the [`Patch::options`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceOption {
    pub name: String,
    pub kind: OptionKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptionKind {
    /// `1` or `0`.
    Switch,
    /// Both limits are possible values.
    Number {
        min: u32,
        max: u32,
    },
    /// An IPv4 address.
    Address,
    Choice(Vec<String>),
    /// The name of a MIDI template.
    MidiTemplate,
}

impl DeviceOption {
    pub fn new(name: &str, kind: OptionKind) -> Self {
        Self { name: name.into(), kind }
    }
}
