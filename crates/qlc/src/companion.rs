use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::{DefKey, FixtureDef, Show};
use serde::{Deserialize, Serialize};

use crate::{read_fixture, write_fixture};

/// Goes up with everything that is added, so that an older QLCrs does not overwrite what it does
/// not know.
const VERSION: u32 = 1;

/// What belongs to a project, but has no place in a file of QLC+. It is in a file beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Companion {
    /// The fixture types as they were when the show was saved. The library may change later, and
    /// then the channels could mean something else.
    pub definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    /// The definitions as `.qxf` files.
    #[serde(default)]
    fixtures: Vec<String>,
}

impl Companion {
    pub fn new(show: &Show) -> Self {
        let used = show.fixtures.values().map(|fixture| &fixture.def);
        let definitions = used.filter_map(|key| Some((key, show.definitions.get(key)?)));
        let definitions = definitions.filter(|(_, def)| !is_made_up(def));
        Self { definitions: definitions.map(|(key, def)| (key.clone(), def.clone())).collect() }
    }

    /// Where the companion of a project is.
    pub fn path(project: &Path) -> PathBuf {
        let mut path = OsString::from(project);
        path.push(".qlcrs");
        path.into()
    }

    pub fn read(file: &str) -> Result<Self, String> {
        // A newer file can have any content after its version.
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let Version { version } = serde_json::from_str(file).map_err(damaged)?;
        if version > VERSION {
            return Err("it needs a newer QLCrs".into());
        }
        let file: File = serde_json::from_str(file).map_err(damaged)?;
        let mut companion = Self::default();
        for fixture in &file.fixtures {
            let def = read_fixture(fixture).map_err(|error| format!("it is damaged: {error}"))?;
            companion.definitions.insert(DefKey::of(&def), Arc::new(def));
        }
        Ok(companion)
    }

    pub fn write(&self) -> String {
        let fixtures = self.definitions.values().map(|def| write_fixture(def)).collect();
        let file = File { version: VERSION, fixtures };
        serde_json::to_string_pretty(&file).expect("text and numbers can always be written")
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
}

fn damaged(error: serde_json::Error) -> String {
    format!("it is damaged: {error}")
}

/// The reader makes these to fit the fixture, so there is no file for them.
fn is_made_up(def: &FixtureDef) -> bool {
    def.manufacturer == "Unknown"
        || def.manufacturer == "Generic" && matches!(def.model.as_str(), "Generic" | "RGBPanel")
}
