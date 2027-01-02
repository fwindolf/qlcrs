use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::{
    BeatSource, Beats, Bpm, CentralColour, CentralColourId, ControllerLayout, DefKey, Fixture,
    FixtureDef, FixtureId, FixtureLook, Followers, Function, FunctionId, FunctionKind,
    InputProfile, MOST_SURFACES, Modifier, Note, NoteTrack, Part, Place, RoomScan, Scope,
    SelectionGroup, Show, SpareConsole, Surface, TempoMap, Timeline,
};
use serde::{Deserialize, Serialize};

use crate::console::read_console;
use crate::layout::SHIPPED;
use crate::project::{Import, Skipped};
use crate::write::{Element, OriginalConsole, PlaceId, saved_tempo};
use crate::xml::{child, parse};
use crate::{Error, Library, read_fixture, read_profile, write_fixture, write_profile};

/// Goes up with everything that is added, so that an older QLCrs does not overwrite what it does
/// not know.
const VERSION: u32 = 16;

/// The name of the processing instruction that holds it in a project.
const INSIDE: &str = "qlcrs";

/// What belongs to a project, but has no place in a file of QLC+.
///
/// It stands in the project behind everything that QLC+ reads, so a copy of the project has it. QLC+
/// forgets it when it saves, so it is also in a file beside the project. If the project has it, no
/// other program has saved it since, so the file beside it does not count.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Companion {
    /// The fixture types as they were when the show was saved. The library may change later, and
    /// then the channels could mean something else.
    pub definitions: BTreeMap<DefKey, Arc<FixtureDef>>,
    /// The curves of channels, for the same reason, and because another computer may not have them.
    pub modifiers: Vec<Arc<Modifier>>,
    /// The input profiles, because another computer may not have them.
    pub profiles: Vec<Arc<InputProfile>>,
    /// Where the controls of their controllers are.
    layouts: Vec<Arc<ControllerLayout>>,
    /// What the fixtures look like in the 3D view.
    looks: Vec<Arc<FixtureLook>>,
    /// See [`Show::scan`].
    pub(crate) scan: Option<RoomScan>,
    /// See [`Show::surfaces`].
    surfaces: BTreeMap<String, Surface>,
    /// What QLC+ 4 forgets about places when it saves, if there is anything.
    places: Vec<PlaceRest>,
    /// The tempos of timelines that are more than a whole number of beats per minute.
    tempos: Vec<TempoRest>,
    /// The notes above timelines.
    notes: Vec<NotesRest>,
    /// The colours that the steps of sequences have on a timeline.
    step_colours: Vec<StepColoursRest>,
    /// Colours that scenes share, with who uses them.
    colours: Option<ColoursRest>,
    /// The beat of the show, if QLC+ would save another one.
    beats: Option<Beats>,
    /// The console that is not in use, because QLC+ only has one.
    spare: Option<SpareRest>,
    /// See [`Show::locks`], with the numbers in the project file.
    locks: BTreeSet<Scope>,
    selection_groups: Vec<SelectionRest>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SelectionRest {
    name: String,
    /// The numbers in the project file, with the type and name, because a number can belong to another
    /// fixture later.
    fixtures: BTreeMap<FixtureId, (DefKey, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SpareRest {
    /// A project with nothing but the console, so that it is written and read like the other one.
    pub project: String,
    pub is_first: bool,
    /// What it uses, because the numbers can belong to others later.
    /// Functions have their kind and name.
    pub functions: BTreeMap<FunctionId, (String, String)>,
    pub fixtures: BTreeMap<FixtureId, (DefKey, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TempoRest {
    /// The number in the project file.
    function: FunctionId,
    /// The number can belong to another function later.
    name: String,
    tempo: TempoMap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct NotesRest {
    /// The number in the project file.
    function: FunctionId,
    /// The number can belong to another function later.
    name: String,
    #[serde(default)]
    tracks: Vec<NoteTrack>,
    /// How versions before 13 wrote the only track they had: the texts by the time where they start.
    #[serde(default, rename = "notes", skip_serializing)]
    only_texts: BTreeMap<u32, String>,
}

impl NotesRest {
    fn tracks(&self) -> Vec<NoteTrack> {
        if self.only_texts.is_empty() {
            return self.tracks.clone();
        }
        let note = |(&start, text): (&u32, &String)| {
            (start, Note { text: text.clone(), ..Note::default() })
        };
        vec![NoteTrack {
            notes: self.only_texts.iter().map(note).collect(),
            ..NoteTrack::default()
        }]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct StepColoursRest {
    /// The number in the project file.
    function: FunctionId,
    /// The number can belong to another function later.
    name: String,
    /// One for each step.
    colours: Vec<Option<u32>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ColoursRest {
    all: BTreeMap<CentralColourId, CentralColour>,
    users: Vec<UserRest>,
}

/// A function that uses central colours.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct UserRest {
    /// The number in the project file.
    function: FunctionId,
    /// The number can belong to another function later.
    name: String,
    /// For the scene, or for each step. The fixtures have their numbers in the project file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    followers: Vec<Followers>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sets: BTreeMap<CentralColourId, u32>,
    /// For the colours of a matrix, by their place.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    painted: BTreeMap<u8, CentralColourId>,
}

impl ColoursRest {
    fn new(
        show: &Show,
        fixture_in_file: impl Fn(FixtureId) -> FixtureId,
        function_in_file: impl Fn(FunctionId) -> FunctionId,
    ) -> Option<Self> {
        let in_file = |all: &Followers| -> Followers {
            all.iter().map(|(id, colour)| (fixture_in_file(*id), *colour)).collect()
        };
        let users = show.functions.iter().filter_map(|(id, function)| {
            let all = function.followers();
            let has_any = all.iter().any(|(_, followers)| !followers.is_empty());
            let followers = all.iter().filter(|_| has_any).map(|(_, all)| in_file(all)).collect();
            let sets = function.scene().map(|scene| scene.sets_colours.clone()).unwrap_or_default();
            let painted = function.matrix().map(|it| it.followed.clone()).unwrap_or_default();
            let uses_any = has_any || !sets.is_empty() || !painted.is_empty();
            let (function, name) = (function_in_file(*id), function.name.clone());
            uses_any.then_some(UserRest { function, name, followers, sets, painted })
        });
        let users = users.collect();
        let all = show.central_colours.clone();
        (!all.is_empty()).then_some(Self { all, users })
    }
}

/// What QLC+ makes of it when it saves.
fn saved_beats(Beats { source, bpm }: Beats) -> Beats {
    match source {
        BeatSource::Off => Beats::default(),
        _ => Beats { source, bpm: Bpm::whole(bpm.rounded()).unwrap_or_default() },
    }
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
    modifiers: Vec<Arc<Modifier>>,
    /// The input profiles as `.qxi` files.
    #[serde(default)]
    profiles: Vec<String>,
    #[serde(default)]
    layouts: Vec<Arc<ControllerLayout>>,
    #[serde(default)]
    looks: Vec<Arc<FixtureLook>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scan: Option<RoomScan>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    surfaces: BTreeMap<String, Surface>,
    #[serde(default)]
    places: Vec<PlaceRest>,
    #[serde(default)]
    tempos: Vec<TempoRest>,
    #[serde(default)]
    notes: Vec<NotesRest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colours: Option<ColoursRest>,
    #[serde(default)]
    step_colours: Vec<StepColoursRest>,
    #[serde(default)]
    beats: Option<Beats>,
    #[serde(default)]
    spare: Option<SpareRest>,
    #[serde(default)]
    locks: BTreeSet<Scope>,
    #[serde(default)]
    selection_groups: Vec<SelectionRest>,
}

impl Companion {
    /// The numbers can be others in the file.
    pub(crate) fn new(
        show: &Show,
        fixture_in_file: impl Fn(FixtureId) -> FixtureId,
        function_in_file: impl Fn(FunctionId) -> FunctionId,
        spare: Option<SpareRest>,
    ) -> Self {
        let used = show.fixtures.values().map(|fixture| &fixture.def);
        let definitions = used.filter_map(|key| Some((key, show.definitions.get(key)?)));
        let definitions = definitions.filter(|(_, def)| !is_made_up(def));
        let definitions = definitions.map(|(key, def)| (key.clone(), def.clone())).collect();
        let places = show.places.iter().filter_map(|(id, places)| {
            let fixture = show.fixtures.get(id)?;
            Some(places.iter().filter_map(|at| PlaceRest::new(fixture_in_file(*id), fixture, at)))
        });
        let places = places.flatten().collect();
        let tempos = show.functions.iter().filter_map(|(id, function)| {
            let FunctionKind::Timeline(timeline) = &function.kind else { return None };
            let mut saved = Timeline { is_in_bars: timeline.is_in_bars, ..Timeline::default() };
            let (beats_per_bar, bpm) = saved_tempo(timeline);
            let first = &mut saved.tempo.first;
            first.bpm = Bpm::whole(bpm)?;
            first.beats_per_bar = beats_per_bar
                .and_then(|beats| beats.try_into().ok())
                .unwrap_or(first.beats_per_bar);
            let (function, name) = (function_in_file(*id), function.name.clone());
            let tempo = timeline.tempo.clone();
            (tempo != saved.tempo).then_some(TempoRest { function, name, tempo })
        });
        let tempos = tempos.collect();
        let notes = show.functions.iter().filter_map(|(id, function)| {
            let FunctionKind::Timeline(Timeline { notes, .. }) = &function.kind else {
                return None;
            };
            let (function, name) = (function_in_file(*id), function.name.clone());
            // One without anything is there anyway.
            let is_needed = notes.iter().any(|track| *track != NoteTrack::default());
            let (tracks, only_texts) = (notes.clone(), BTreeMap::new());
            is_needed.then_some(NotesRest { function, name, tracks, only_texts })
        });
        let notes = notes.collect();
        let step_colours = show.functions.iter().filter_map(|(id, function)| {
            let FunctionKind::Sequence(sequence) = &function.kind else { return None };
            let colours: Vec<_> = sequence.steps.iter().map(|step| step.colour).collect();
            let (function, name) = (function_in_file(*id), function.name.clone());
            let is_needed = colours.iter().any(Option::is_some);
            is_needed.then_some(StepColoursRest { function, name, colours })
        });
        let step_colours = step_colours.collect();
        let colours = ColoursRest::new(show, &fixture_in_file, &function_in_file);
        let beats = Some(show.beats).filter(|beats| *beats != saved_beats(*beats));
        let modifiers = show.fixtures.values().flat_map(|fixture| fixture.modifiers.values());
        let modifiers: BTreeSet<_> = modifiers.collect();
        let modifiers = modifiers.into_iter().filter_map(|name| show.modifiers.get(name).cloned());
        let profiles: BTreeSet<_> =
            show.universes.values().filter_map(|universe| universe.profile.as_ref()).collect();
        let layouts = profiles.iter().filter_map(|name| show.layouts.get(*name));
        // What comes with QLCrs stays out, so that the show gets its next version, too.
        let layouts = layouts.filter(|layout| !SHIPPED.contains(layout)).cloned().collect();
        let types = show.fixtures.values().map(|fixture| &fixture.def).collect::<BTreeSet<_>>();
        let looks = types.into_iter().filter_map(|key| show.looks.get(key).cloned()).collect();
        let profiles = profiles.into_iter().filter_map(|name| show.profiles.get(name).cloned());
        let (modifiers, profiles) = (modifiers.collect(), profiles.collect());
        let locks = show.locks.iter().map(|lock| match lock {
            Scope::Item(Part::Fixture(id)) => Scope::Item(Part::Fixture(fixture_in_file(*id))),
            Scope::Item(Part::Function(id)) => Scope::Item(Part::Function(function_in_file(*id))),
            lock => lock.clone(),
        });
        let locks = locks.collect();
        let selection_groups = show.selection_groups.iter().map(|group| {
            let fixtures = group.fixtures.iter().filter_map(|id| {
                let fixture = show.fixtures.get(id)?;
                Some((fixture_in_file(*id), (fixture.def.clone(), fixture.name.clone())))
            });
            SelectionRest { name: group.name.clone(), fixtures: fixtures.collect() }
        });
        let selection_groups = selection_groups.collect();
        Self {
            definitions,
            modifiers,
            profiles,
            layouts,
            looks,
            scan: show.scan.clone(),
            surfaces: show.surfaces.clone(),
            places,
            tempos,
            notes,
            step_colours,
            colours,
            beats,
            spare,
            locks,
            selection_groups,
        }
    }

    /// Gives places that QLC+ 4 saved the rest back. They may have been moved on the plan. Returns
    /// what belongs to something else now.
    pub(crate) fn complete(&self, show: &mut Show, from_qlc4: &BTreeSet<PlaceId>) -> Vec<String> {
        let mut lost = Vec::new();
        for rest in &self.places {
            // Who deleted it does not miss it.
            let Some(fixture) = show.fixtures.get(&rest.fixture) else { continue };
            if !from_qlc4.contains(&(rest.fixture, rest.head, rest.copy)) {
                continue;
            }
            if fixture.def != rest.def && fixture.name != rest.name {
                lost.push(place_of(&rest.name));
                continue;
            }
            let places = show.places.get_mut(&rest.fixture).into_iter().flatten();
            for at in places.filter(|at| (at.head, at.copy) == (rest.head, rest.copy)) {
                at.position[2] = rest.z;
                (at.rotation[0], at.rotation[2]) = (rest.rotation_x, rest.rotation_z);
                (at.zoom, at.is_locked) = (rest.zoom.filter(|zoom| *zoom > 0), rest.is_locked);
            }
        }
        // The heads of a fixture come after each other.
        lost.dedup();
        lost
    }

    /// Gives tempos back what QLC+ cannot save, unless somebody has changed them there. Returns the
    /// ones that were changed.
    pub(crate) fn complete_tempos(&self, show: &mut Show) -> Vec<String> {
        let mut lost = Vec::new();
        for rest in &self.tempos {
            // Who deleted it does not miss it.
            let Some(function) = show.functions.get_mut(&rest.function) else { continue };
            let FunctionKind::Timeline(timeline) = &mut function.kind else {
                lost.push(tempo_of(&rest.name));
                continue;
            };
            let is_in_bars = timeline.is_in_bars;
            let tempo = rest.tempo.clone();
            let known = Timeline { is_in_bars, tempo, ..Timeline::default() };
            let is_same = function.name == rest.name
                && known.tempo.is_valid()
                && saved_tempo(&known) == saved_tempo(timeline);
            match is_same {
                true => timeline.tempo = known.tempo,
                false => lost.push(tempo_of(&rest.name)),
            }
        }
        match self.beats {
            Some(beats) if saved_beats(beats) == show.beats => show.beats = beats,
            Some(_) => lost.push(TEMPO.into()),
            None => {}
        }
        lost
    }

    /// The names of what QLC+ forgets when it saves the project. It finds the types, curves and
    /// profiles in files of its own, if the user gives them to it.
    pub fn unknown_to_qlc(&self, is_qlc5: bool) -> Vec<String> {
        // Names all fields, so that none is forgotten here.
        let Self {
            definitions: _,
            modifiers: _,
            profiles: _,
            // QLC+ has no use for them.
            layouts: _,
            looks: _,
            scan,
            surfaces,
            places,
            tempos,
            notes,
            step_colours,
            colours,
            beats,
            spare,
            locks,
            selection_groups,
        } = self;
        // Only QLC+ 4 forgets places.
        let places = places.iter().filter(|_| !is_qlc5);
        let mut places: Vec<_> = places.map(|rest| place_of(&rest.name)).collect();
        places.dedup();
        let tempos = tempos.iter().map(|rest| tempo_of(&rest.name));
        let notes = notes.iter().map(|rest| notes_of(&rest.name));
        let step_colours = step_colours.iter().map(|rest| step_colours_of(&rest.name));
        let colours = colours.iter().map(|_| COLOURS.to_owned());
        let beats = beats.map(|_| TEMPO.to_owned());
        let spare = spare.iter().map(|_| SPARE.to_owned());
        let locks = (!locks.is_empty()).then(|| LOCKS.to_owned());
        let selections = selection_groups.iter().map(|group| selection_of(&group.name));
        places
            .into_iter()
            .chain(scan.iter().map(|_| SCAN.to_owned()))
            .chain((!surfaces.is_empty()).then(|| SURFACES.to_owned()))
            .chain(tempos)
            .chain(notes)
            .chain(step_colours)
            .chain(colours)
            .chain(beats)
            .chain(spare)
            .chain(locks)
            .chain(selections)
            .collect()
    }

    /// What `project` has of its own, or `None` if there is nothing.
    pub fn in_project(project: &str) -> Result<Option<Self>, String> {
        let document = parse(project, "Workspace").map_err(|error| error.to_string())?;
        let mut behind = document.root_element().next_siblings();
        let inside = behind.find_map(|node| node.pi().filter(|pi| pi.target == INSIDE));
        inside.map(|pi| Self::read(pi.value.unwrap_or_default())).transpose()
    }

    /// For the end of the project that it belongs to.
    pub(crate) fn for_project(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        // Only a text can have it, where JSON has another way to write it.
        let file = self.write().replace("?>", "?\\u003e");
        format!("<?{INSIDE} {file}?>\n")
    }

    /// Gives timelines their notes back. Returns the ones whose timeline is something else now.
    pub(crate) fn complete_notes(&self, show: &mut Show) -> Vec<String> {
        let mut lost = Vec::new();
        for rest in &self.notes {
            // Who deleted it does not miss it.
            let Some(function) = show.functions.get_mut(&rest.function) else { continue };
            match &mut function.kind {
                FunctionKind::Timeline(timeline) if function.name == rest.name => {
                    timeline.notes = rest.tracks();
                }
                _ => lost.push(notes_of(&rest.name)),
            }
        }
        lost
    }

    /// Gives the steps of sequences their colours back. Returns the sequences that have other steps now.
    pub(crate) fn complete_step_colours(&self, show: &mut Show) -> Vec<String> {
        let mut lost = Vec::new();
        for rest in &self.step_colours {
            // Who deleted it does not miss it.
            let Some(function) = show.functions.get_mut(&rest.function) else { continue };
            match &mut function.kind {
                FunctionKind::Sequence(sequence)
                    if function.name == rest.name && sequence.steps.len() == rest.colours.len() =>
                {
                    for (step, colour) in sequence.steps.iter_mut().zip(&rest.colours) {
                        step.colour = *colour;
                    }
                }
                _ => lost.push(step_colours_of(&rest.name)),
            }
        }
        lost
    }

    /// Puts the central colours back, and lets follow them what still has their values. Returns the functions that
    /// do not follow any more, because somebody has changed them in QLC+.
    pub(crate) fn complete_colours(&self, show: &mut Show) -> Vec<String> {
        let Some(rest) = &self.colours else { return Vec::new() };
        show.central_colours.clone_from(&rest.all);
        let mut lost = Vec::new();
        for user in &rest.users {
            // Who deleted it does not miss it.
            let Some(function) = show.functions.get(&user.function) else { continue };
            let mut followers = user.followers.clone();
            for followers in &mut followers {
                followers.retain(|fixture, _| show.fixtures.contains_key(fixture));
            }
            let completed = function.clone().following(show, &followers, &user.sets, &user.painted);
            let is_same = function.name == user.name;
            let Some((completed, is_complete)) = completed.filter(|_| is_same) else {
                lost.push(colours_of(&user.name));
                continue;
            };
            if !is_complete {
                lost.push(colours_of(&user.name));
            }
            show.functions.insert(user.function, completed);
        }
        lost
    }

    /// Puts the spare console back. What it uses may be gone or something else by now, and then its
    /// widgets do nothing, which the result tells. Also returns the console for [`Original`](crate::Original).
    pub(crate) fn complete_spare(
        &self,
        show: &mut Show,
        library: &Library,
    ) -> Result<(Vec<Skipped>, Option<OriginalConsole>), Error> {
        let Some(rest) = &self.spare else { return Ok((Vec::new(), None)) };
        let document = parse(&rest.project, "Workspace")?;
        let mut import = Import { show: std::mem::take(show), ..Import::default() };
        let is_other = |id: &FunctionId, function: &mut Function| {
            let known = rest.functions.get(id);
            known.is_some_and(|(kind, name)| kind != function.kind.name() && *name != function.name)
        };
        let functions: Vec<_> = import.show.functions.extract_if(.., is_other).collect();
        let is_other = |id: &FixtureId, fixture: &mut Fixture| {
            let known = rest.fixtures.get(id);
            known.is_some_and(|(def, name)| *def != fixture.def && *name != fixture.name)
        };
        let fixtures: Vec<_> = import.show.fixtures.extract_if(.., is_other).collect();
        let console = std::mem::take(&mut import.show.console);
        let size = std::mem::take(&mut import.show.console_size);
        let master = std::mem::take(&mut import.show.grand_master);
        if let Some(node) = child(document.root_element(), "VirtualConsole") {
            // What is unknown was told when the file was opened that had it.
            read_console(&mut import, library, node, &mut |_| ());
        }
        let node = child(document.root_element(), "VirtualConsole")
            // Otherwise the numbers in it belong to others now.
            .filter(|_| functions.is_empty() && fixtures.is_empty());
        let (element, known) = match node {
            Some(node) => (Element::read(node, &import.parts), import.show.clone()),
            None => (Element::new("VirtualConsole"), Show::default()),
        };
        let original = Some(OriginalConsole { element, show: known, is_first: rest.is_first });
        *show = import.show;
        show.grand_master = master;
        let widgets = std::mem::replace(&mut show.console, console);
        let size = std::mem::replace(&mut show.console_size, size);
        show.spare = Some(SpareConsole { widgets, size, is_first: rest.is_first });
        show.functions.extend(functions);
        show.fixtures.extend(fixtures);
        Ok((import.skipped, original))
    }

    /// Leaves out what is gone. Something else could get its number.
    pub(crate) fn complete_locks(&self, show: &mut Show) {
        let is_there = |lock: &&Scope| match lock {
            Scope::Folder(_) => true,
            Scope::Frame(id) => show.widgets_of_both().any(|(_, known, _)| known == *id),
            Scope::Item(part) => show.has(part),
        };
        show.locks = self.locks.iter().filter(is_there).cloned().collect();
    }

    /// Puts the selection groups back, without the fixtures that are gone. Returns the groups with fixtures that
    /// are something else now.
    pub(crate) fn complete_selections(&self, show: &mut Show) -> Vec<String> {
        let mut lost = Vec::new();
        let mut groups = Vec::new();
        for rest in &self.selection_groups {
            let known = rest
                .fixtures
                .iter()
                .filter_map(|(id, was)| Some((id, was, show.fixtures.get(id)?)));
            let (same, others): (Vec<_>, Vec<_>) =
                known.partition(|(_, (def, name), now)| *def == now.def || *name == now.name);
            if !others.is_empty() {
                lost.push(parts_of_selection(&rest.name));
            }
            let fixtures: BTreeSet<_> = same.into_iter().map(|(id, ..)| *id).collect();
            if !fixtures.is_empty() {
                groups.push(SelectionGroup { name: rest.name.clone(), fixtures });
            }
        }
        if SelectionGroup::are_valid(&groups) {
            show.selection_groups = groups;
        } else {
            lost =
                self.selection_groups.iter().map(|rest| parts_of_selection(&rest.name)).collect();
        }
        lost
    }

    /// Gives controllers their own layouts instead of those of the library. Returns the profiles of those that do not
    /// fit any more.
    pub(crate) fn complete_layouts(&self, show: &mut Show) -> Vec<String> {
        let mut misfits = Vec::new();
        for layout in &self.layouts {
            let profile = show.profiles.get(&layout.profile);
            match profile.map(|profile| layout.check(profile)) {
                Some(Ok(())) => _ = show.layouts.insert(layout.profile.clone(), layout.clone()),
                Some(Err(_)) => misfits.push(layout.profile.clone()),
                // The project does not use it any more.
                None => {}
            }
        }
        misfits
    }

    /// Puts the scan of the room around the stage again, and says whether that worked.
    pub(crate) fn complete_scan(&self, show: &mut Show) -> bool {
        show.scan = self.scan.clone().filter(RoomScan::is_valid);
        show.scan.is_some() == self.scan.is_some()
    }

    /// Puts the surfaces into the scanned room again. Returns the names of those that are damaged,
    /// too many or have no room.
    pub(crate) fn complete_surfaces(&self, show: &mut Show) -> Vec<String> {
        let mut left = MOST_SURFACES;
        let (fine, damaged) = self.surfaces.clone().into_iter().partition(|(name, it)| {
            let is_fine = show.scan.is_some() && !name.is_empty() && it.is_valid() && left > 0;
            left -= usize::from(is_fine);
            is_fine
        });
        show.surfaces = fine;
        BTreeMap::into_keys(damaged).collect()
    }

    /// Gives fixtures the looks that the library does not have. That of the library counts more, because it
    /// describes the fixture and not the show. Damaged ones are left out.
    pub(crate) fn complete_looks(&self, show: &mut Show) {
        for look in self.looks.iter().filter(|look| look.check().is_ok()) {
            show.looks.entry(look.key()).or_insert_with(|| look.clone());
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
        let mut companion = Self {
            modifiers: file.modifiers,
            layouts: file.layouts,
            looks: file.looks,
            scan: file.scan,
            surfaces: file.surfaces,
            places: file.places,
            tempos: file.tempos,
            notes: file.notes,
            step_colours: file.step_colours,
            colours: file.colours,
            beats: file.beats,
            spare: file.spare,
            locks: file.locks,
            selection_groups: file.selection_groups,
            ..Self::default()
        };
        if let Some(spare) = &companion.spare {
            parse(&spare.project, "Workspace")
                .map_err(|error| format!("it is damaged: {error}"))?;
        }
        for fixture in &file.fixtures {
            let def = read_fixture(fixture).map_err(|error| format!("it is damaged: {error}"))?;
            companion.definitions.insert(DefKey::of(&def), Arc::new(def));
        }
        for profile in &file.profiles {
            let profile =
                read_profile(profile).map_err(|error| format!("it is damaged: {error}"))?;
            companion.profiles.push(Arc::new(profile));
        }
        Ok(companion)
    }

    /// The files that the texts above timelines are about, as the functions have them.
    pub(crate) fn note_sounds(&mut self) -> impl Iterator<Item = &mut String> {
        let tracks = self.notes.iter_mut().flat_map(|notes| &mut notes.tracks);
        tracks.filter_map(|track| track.sound.as_mut())
    }

    pub fn write(&self) -> String {
        let fixtures = self.definitions.values().map(|def| write_fixture(def)).collect();
        let file = File {
            version: VERSION,
            fixtures,
            modifiers: self.modifiers.clone(),
            profiles: self.profiles.iter().map(|profile| write_profile(profile)).collect(),
            layouts: self.layouts.clone(),
            looks: self.looks.clone(),
            scan: self.scan.clone(),
            surfaces: self.surfaces.clone(),
            places: self.places.clone(),
            tempos: self.tempos.clone(),
            notes: self.notes.clone(),
            step_colours: self.step_colours.clone(),
            colours: self.colours.clone(),
            beats: self.beats,
            spare: self.spare.clone(),
            locks: self.locks.clone(),
            selection_groups: self.selection_groups.clone(),
        };
        let file = serde_json::to_string_pretty(&file);
        let file = file.expect("text and numbers can always be written");
        // No XML file can have these, so the names in the project are without them, too.
        file.replace(['\u{fffe}', '\u{ffff}'], "")
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
            && self.modifiers.is_empty()
            && self.profiles.is_empty()
            && self.layouts.is_empty()
            && self.looks.is_empty()
            && self.scan.is_none()
            && self.surfaces.is_empty()
            && self.places.is_empty()
            && self.tempos.is_empty()
            && self.notes.is_empty()
            && self.step_colours.is_empty()
            && self.colours.is_none()
            && self.beats.is_none()
            && self.spare.is_none()
            && self.locks.is_empty()
            && self.selection_groups.is_empty()
    }
}

/// The beat of the whole show.
const TEMPO: &str = "exact tempo of the show";

const COLOURS: &str = "the central colors";

const SPARE: &str = "the second console";

const SCAN: &str = "the scan of the room";

const SURFACES: &str = "the surfaces of the room";

const LOCKS: &str = "what is locked";

fn tempo_of(function: &str) -> String {
    format!("exact tempo of {function}")
}

fn notes_of(timeline: &str) -> String {
    format!("notes of {timeline}")
}

fn parts_of_selection(name: &str) -> String {
    format!("parts of the selection group {name}")
}

fn selection_of(name: &str) -> String {
    format!("the selection group {name}")
}

fn step_colours_of(sequence: &str) -> String {
    format!("colors of the steps of {sequence}")
}

fn colours_of(function: &str) -> String {
    format!("central colors of {function}")
}

fn place_of(fixture: &str) -> String {
    format!("parts of the place of {fixture} on the stage")
}

fn damaged(error: serde_json::Error) -> String {
    format!("it is damaged: {error}")
}

/// QLC+ makes these to fit the fixture, so there is no file for them.
pub fn is_made_up(def: &FixtureDef) -> bool {
    def.manufacturer == "Unknown"
        || def.manufacturer == "Generic" && matches!(def.model.as_str(), "Generic" | "RGBPanel")
}
