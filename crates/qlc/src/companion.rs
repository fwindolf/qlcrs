use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::{DefKey, Fixture, FixtureDef, FixtureId, Place, Show};
use serde::{Deserialize, Serialize};

use crate::write::PlaceId;
use crate::{read_fixture, write_fixture};

/// Goes up with everything that is added, so that an older QLCrs does not overwrite what it does
/// not know.
const VERSION: u32 = 2;

/// What belongs to a project, but has no place in a file of QLC+. It is in a file beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Companion {
    /// The fixture types as they were when the show was saved. The library may change later, and
    /// then the channels could mean something else.
    pub definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    /// What QLC+ 4 forgets about places when it saves, if there is anything.
    places: Vec<PlaceRest>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PlaceRest {
    /// The number in the project file.
    fixture: FixtureId,
    /// The number can belong to another fixture later. One of these two is still the same, because
    /// QLC+ turns fixtures into dimmers when it does not know their type.
    def: DefKey,
    name: String,
    head: u16,
    copy: u16,
    /// The third coordinate.
    z: f32,
    rotation_x: f32,
    rotation_z: f32,
    zoom: Option<u16>,
    is_locked: bool,
}

impl PlaceRest {
    fn new(id: FixtureId, fixture: &Fixture, place: &Place) -> Option<Self> {
        let Place { position: [_, _, z], rotation: [rotation_x, _, rotation_z], .. } = *place;
        let &Place { head, copy, zoom, is_locked, .. } = place;
        let is_needed = [z, rotation_x, rotation_z] != [0.0; 3] || zoom.is_some() || is_locked;
        is_needed.then(|| Self {
            fixture: id,
            def: fixture.def.clone(),
            name: fixture.name.clone(),
            head,
            copy,
            z,
            rotation_x,
            rotation_z,
            zoom,
            is_locked,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    /// The definitions as `.qxf` files.
    #[serde(default)]
    fixtures: Vec<String>,
    #[serde(default)]
    places: Vec<PlaceRest>,
}

impl Companion {
    pub(crate) fn new(show: &Show, id_in_file: impl Fn(FixtureId) -> FixtureId) -> Self {
        let used = show.fixtures.values().map(|fixture| &fixture.def);
        let definitions = used.filter_map(|key| Some((key, show.definitions.get(key)?)));
        let definitions = definitions.filter(|(_, def)| !is_made_up(def));
        let definitions = definitions.map(|(key, def)| (key.clone(), def.clone())).collect();
        let places = show.places.iter().filter_map(|(id, places)| {
            let fixture = show.fixtures.get(id)?;
            Some(places.iter().filter_map(|at| PlaceRest::new(id_in_file(*id), fixture, at)))
        });
        let places = places.flatten().collect();
        Self { definitions, places }
    }

    /// Gives places that QLC+ 4 saved the rest back. They may have been moved on the plan.
    pub(crate) fn complete(&self, show: &mut Show, from_qlc4: &BTreeSet<PlaceId>) {
        for rest in &self.places {
            let is_known = show
                .fixtures
                .get(&rest.fixture)
                .is_some_and(|fixture| fixture.def == rest.def || fixture.name == rest.name);
            if !is_known || !from_qlc4.contains(&(rest.fixture, rest.head, rest.copy)) {
                continue;
            }
            let places = show.places.get_mut(&rest.fixture).into_iter().flatten();
            for at in places.filter(|at| (at.head, at.copy) == (rest.head, rest.copy)) {
                at.position[2] = rest.z;
                (at.rotation[0], at.rotation[2]) = (rest.rotation_x, rest.rotation_z);
                (at.zoom, at.is_locked) = (rest.zoom.filter(|zoom| *zoom > 0), rest.is_locked);
            }
        }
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
        let mut companion = Self { places: file.places, ..Self::default() };
        for fixture in &file.fixtures {
            let def = read_fixture(fixture).map_err(|error| format!("it is damaged: {error}"))?;
            companion.definitions.insert(DefKey::of(&def), Arc::new(def));
        }
        Ok(companion)
    }

    pub fn write(&self) -> String {
        let fixtures = self.definitions.values().map(|def| write_fixture(def)).collect();
        let file = File { version: VERSION, fixtures, places: self.places.clone() };
        serde_json::to_string_pretty(&file).expect("text and numbers can always be written")
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty() && self.places.is_empty()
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
