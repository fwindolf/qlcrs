use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The devices of a universe. A universe exists without this too, it just goes nowhere.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Universe {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub outputs: Vec<Patch>,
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
