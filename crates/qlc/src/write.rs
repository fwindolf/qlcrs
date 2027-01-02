//! Writes projects for QLC+.
//!
//! A show that was read from a file goes back into the XML of that file: what was not edited stays
//! exactly as it was, and so does everything that QLCrs does not know.

mod console;
mod element;
mod fixture;
mod function;
mod merge;
mod modifier;
mod profile;
mod stage;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use qlcrs_core::{
    BeatSource, Beats, ChannelsGroup, ChannelsGroupId, CueStack, CueStackId, DmxChannel, Fixture,
    FixtureId, FunctionId, FunctionKind, GroupId, Merge, PaletteId, Passthrough, Patch, Show,
    UNIVERSE_SIZE, Universe, Widget, WidgetId,
};

use crate::companion::SpareRest;
use crate::project::{self, NONE};
use crate::xml::number;
use crate::{Companion, Error, Library, read_project_with};

pub(crate) use element::{Element, Part, Parts};
pub use fixture::write_fixture;
pub(crate) use function::saved_tempo;
use function::write_speed;
use merge::merge;
pub use modifier::write_modifier;
pub use profile::write_profile;
pub(crate) use stage::PlaceId;

/// The order that QLC+ writes.
const FILE: &[&str] = &["Creator", "Engine", "VirtualConsole", "SimpleDesk"];
const ENGINE: &[&str] = &[
    "InputOutputMap",
    "Fixture",
    "FixtureGroup",
    "ChannelsGroup",
    "Palette",
    "Function",
    "Monitor",
];

/// Stands at the end of every project that QLCrs writes. QLC+ leaves it out when it saves.
const MARK: &str = "<!-- Saved by QLCrs -->\n";

/// Whether the last program that saved this project was QLCrs.
pub fn is_saved_by_qlcrs(project: &str) -> bool {
    project.ends_with(MARK)
}

/// The file that a show was read from. The default is no file.
#[derive(Clone, Debug, Default)]
pub struct Original {
    file: Element,
    text: Option<Arc<str>>,
    /// What [`Companion::read`] got.
    pub companion_text: Option<Arc<str>>,
    /// The show as it was read, to tell what was edited since.
    show: Show,
    /// The console that was not in use. QLC+ may have left something in it that QLCrs does not know.
    pub(crate) spare: Option<OriginalConsole>,
    /// Where the pictures and videos are, if the file goes to another folder.
    folder: Option<PathBuf>,
}

/// A `VirtualConsole` as it was read.
#[derive(Clone, Debug)]
pub(crate) struct OriginalConsole {
    pub element: Element,
    /// The show with this console in use.
    pub show: Show,
    pub is_first: bool,
}

/// See [`Original::read_back`].
pub struct ReadBack {
    pub show: Show,
    /// Some things have other numbers than before.
    pub is_renumbered: bool,
    /// The names of what is not the same.
    pub changed: Vec<String>,
}

impl Original {
    pub(crate) fn new(file: Element, text: &str, show: Show) -> Self {
        Self {
            file,
            text: Some(text.into()),
            companion_text: None,
            show,
            spare: None,
            folder: None,
        }
    }

    /// The file as it was read. Nothing for a show that came from none.
    pub fn text(&self) -> Option<&Arc<str>> {
        self.text.as_ref()
    }

    /// The fixtures and fixture groups of `show` as a `.qxfl` file, which QLC+ 4 imports.
    pub fn write_fixture_list(&self, show: &Show) -> String {
        let ids = Ids::new(&self.file, &self.show, show);
        let writer = Writer { show, ids: &ids, file: &self.file, original: &self.show };
        let namespace = "http://www.qlcplus.org/FixtureList";
        let mut list = Element::new("FixtureList").with("xmlns", namespace);
        let creator = list.child_or_new("Creator", FILE);
        creator.field("Name", "QLCrs");
        creator.field("Version", env!("CARGO_PKG_VERSION"));
        let fixtures = show.fixtures.iter().map(|(&id, fixture)| writer.fixture(id, fixture));
        list.children.extend(fixtures);
        list.children.extend(show.groups.iter().map(|(&id, group)| writer.group(id, group)));
        list.to_file()
    }

    /// Whether the file is of version 5. This decides how it is saved.
    pub fn is_qlc5(&self) -> bool {
        is_qlc5(&self.file)
    }

    /// Returns `show` as a `.qxw` file.
    ///
    /// New functions, fixtures, groups and palettes get other numbers if the file has something
    /// with the same number that is not in the show.
    pub fn write(&self, show: &Show) -> String {
        let mut file = self.file.clone();
        if file.name.is_empty() {
            file = Element::new("Workspace").with("xmlns", "http://www.qlcplus.org/Workspace");
            let creator = file.child_or_new("Creator", FILE);
            creator.field("Name", "QLCrs");
            creator.field("Version", env!("CARGO_PKG_VERSION"));
        }
        let engine = file.child_or_new("Engine", FILE);
        let ids = Ids::new(&self.file, &self.show, show);
        let before =
            &Writer { show: &self.show, ids: &ids, file: &self.file, original: &self.show };
        let after = &Writer { show, ids: &ids, file: &self.file, original: &self.show };

        if self.show.startup != show.startup {
            engine.attributes.retain(|(name, _)| name != "Autostart");
            if let Some(id) = show.startup {
                engine.set("Autostart", ids.function(id));
            }
        }
        let mut map = Element::new("InputOutputMap");
        let known = engine.children.iter().position(|child| child.name == map.name);
        if let Some(at) = known {
            map = engine.children.remove(at);
        }
        let beats = |beats| {
            let mut map = Element::new("InputOutputMap");
            map.children.push(write_beats(beats));
            map
        };
        merge(&mut map, &beats(self.show.beats), &beats(show.beats));
        let id = |part| if let Part::Universe(id) = part { Some(id) } else { None };
        let order = &["BeatGenerator", "Universe"];
        let universes = (&self.show.universes, &show.universes);
        update(&mut map, "Universe", order, universes, id, |_, id, item| {
            write_universe(id, item, after.is_qlc5())
        });
        if known.is_some() || !map.children.is_empty() {
            engine.children.insert(known.unwrap_or(0), map);
        }

        let id = |part| if let Part::Fixture(id) = part { Some(id) } else { None };
        let fixtures = (&self.show.fixtures, &show.fixtures);
        let writer = |is_new| if is_new { after } else { before };
        let mut left_out = Vec::new();
        if self.show.fixtures != show.fixtures {
            let is_left_out = |child: &Element| child.name == "Fixture" && child.part.is_none();
            left_out.extend(engine.children.extract_if(.., |child| is_left_out(child)));
        }
        update(engine, "Fixture", ENGINE, fixtures, id, |new, id, item| {
            writer(new).fixture(id, item)
        });
        // Nothing would keep them out any more, and they would appear in the show. QLC+ forgets them
        // as soon as it saves.
        left_out.retain(|fixture| after.is_in_the_way(fixture));
        // Of fixtures at the same address QLC+ takes the first, which must be the one in the show.
        let at = engine.place_for("Fixture", ENGINE);
        engine.children.splice(at..at, left_out);
        let id = |part| if let Part::Group(id) = part { Some(id) } else { None };
        let groups = (&self.show.groups, &show.groups);
        update(engine, "FixtureGroup", ENGINE, groups, id, |new, id, item| {
            writer(new).group(id, item)
        });
        write_channels_groups(engine, before, after);
        let id = |part| if let Part::Palette(id) = part { Some(id) } else { None };
        let palettes = (&self.show.palettes, &show.palettes);
        update(engine, "Palette", ENGINE, palettes, id, |new, id, item| {
            writer(new).palette(id, item)
        });
        if self.show.functions != show.functions {
            // An empty scene of a sequence takes the channels of the first step when it is read. An
            // edit may change that step, so the scene needs its own.
            for function in engine.children.iter_mut().filter(|child| child.name == "Function") {
                let Some(Part::Function(id)) = function.part else { continue };
                let Some(known) = self.show.functions.get(&id) else { continue };
                let is_value = |child: &Element| match child.name.as_str() {
                    "FixtureVal" => !child.text.trim().is_empty(),
                    name => name == "Value",
                };
                if known.scene().is_some() && !function.children.iter().any(is_value) {
                    let mut values = before.function(id, known);
                    values.children.retain(|child| child.name == "FixtureVal");
                    let none = Element { children: Vec::new(), ..values.clone() };
                    merge(function, &none, &values);
                }
            }
        }
        let id = |part| if let Part::Function(id) = part { Some(id) } else { None };
        let functions = (&self.show.functions, &show.functions);
        update(engine, "Function", ENGINE, functions, id, |new, id, item| {
            writer(new).function(id, item)
        });

        stage::write_stage(engine, before, after);

        let known = file.children.iter().position(|child| child.name == "VirtualConsole");
        let parts = |show: &Show| (show.console_size, show.grand_master);
        if known.is_some() || !show.console.is_empty() || parts(show) != parts(&self.show) {
            let (console, original) = self.original_console(show, self.is_first(show));
            let before = &Writer { show: &original, original: &original, ..*before };
            let console =
                console::write(console, before, &Writer { original: &original, ..*after });
            match known {
                Some(at) => file.children[at] = console,
                None => file.children.insert(file.place_for("VirtualConsole", FILE), console),
            }
        }
        if self.show.cue_stacks != show.cue_stacks {
            let desk = file.child_or_new("SimpleDesk", FILE).child_or_new("Engine", &[]);
            let id = |part| if let Part::CueStack(id) = part { Some(id) } else { None };
            let stacks = (&self.show.cue_stacks, &show.cue_stacks);
            update(desk, "CueStack", &[], stacks, id, |_, id, item| write_cue_stack(id, item));
        }
        if let Some(folder) = &self.folder {
            relocate(&mut file, folder);
        }
        file.to_file() + &self.companion(show).for_project() + MARK
    }

    /// What is also in the file that [`Self::write`] returns, and belongs beside it.
    pub fn companion(&self, show: &Show) -> Companion {
        let ids = Ids::new(&self.file, &self.show, show);
        let function = |id| FunctionId(ids.function(id));
        let spare = self.spare(show, &ids);
        let mut companion = Companion::new(show, |id| FixtureId(ids.fixture(id)), function, spare);
        if let Some((scan, folder)) = companion.scan.as_mut().zip(self.folder.as_deref())
            && is_in_folder(&scan.file)
        {
            scan.file = full_path(&scan.file, folder);
        }
        if let Some(folder) = &self.folder {
            companion
                .note_sounds()
                .filter(|file| is_in_folder(file))
                .for_each(|file| *file = full_path(file, folder));
        }
        companion
    }

    /// The console that is not in use, as a project of the same version.
    fn spare(&self, show: &Show, ids: &Ids) -> Option<SpareRest> {
        let is_first = show.spare.as_ref()?.is_first;
        let show = &with_spare_in_use(show);
        let (console, original) = self.original_console(show, is_first);
        // It belongs to the show, which has it already.
        let original = &Show { grand_master: show.grand_master, ..original };
        let before = &Writer { show: original, ids, file: &self.file, original };
        let after = &Writer { show, ids, file: &self.file, original };
        let mut file = Element::new("Workspace");
        file.children.extend(self.file.child("Creator").cloned());
        file.children.push(console::write(console, before, after));
        if let Some(folder) = &self.folder {
            relocate(&mut file, folder);
        }
        let functions = show.console.values().flat_map(Widget::functions);
        let functions = functions.filter_map(|id| {
            let function = show.functions.get(&id)?;
            let known = (function.kind.name().to_owned(), function.name.clone());
            Some((FunctionId(ids.function(id)), known))
        });
        let is_used = |id: &FixtureId| show.console.values().any(|it| it.uses_fixture(*id));
        let fixtures = show.fixtures.iter().filter(|(id, _)| is_used(id));
        let fixtures = fixtures.map(|(id, fixture)| {
            (FixtureId(ids.fixture(*id)), (fixture.def.clone(), fixture.name.clone()))
        });
        let (functions, fixtures) = (functions.collect(), fixtures.collect());
        Some(SpareRest { project: file.to_file(), is_first, functions, fixtures })
    }

    /// Whether the console in use is the first one.
    fn is_first(&self, show: &Show) -> bool {
        let Some(other) = &self.spare else {
            return show.spare.as_ref().is_none_or(|spare| !spare.is_first);
        };
        match &show.spare {
            Some(spare) => !spare.is_first,
            // One of them was deleted.
            None => {
                let kept = |before: &Show| {
                    let known = before.console.iter();
                    known.filter(|(id, widget)| show.console.get(id) == Some(widget)).count()
                };
                other.is_first == (kept(&other.show) > kept(&self.show))
            }
        }
    }

    /// What the file had for a console of `show`, where it is in use, and the show from then. A copy begins with
    /// what its model had, and an empty one with what is not in a widget.
    fn original_console(&self, show: &Show, is_first: bool) -> (Element, Show) {
        if let Some(other) = self.spare.as_ref().filter(|other| other.is_first == is_first) {
            return (other.element.clone(), other.show.clone());
        }
        let known = |id: &WidgetId, widget: &Widget| {
            !widget.is_page() && show.console.get(id).is_some_and(|it| it.kind == widget.kind)
        };
        let of_file = self.spare.as_ref().is_none_or(|other| !other.is_first);
        let is_known =
            is_first == of_file || self.show.console.iter().any(|(id, widget)| known(id, widget));
        let element = self.file.child("VirtualConsole").cloned();
        let mut element = element.unwrap_or_else(|| Element::new("VirtualConsole"));
        let mut show = self.show.clone();
        if !is_known {
            element.children.retain(|child| !console::is_widget(child));
            show.console.clear();
        }
        (element, show)
    }

    /// Reads `file`, which was written for `show`, the way it will be read when it is opened.
    pub fn read_back(
        &self,
        show: &Show,
        file: &str,
        library: &Library,
        companion: &Companion,
    ) -> Result<ReadBack, Error> {
        let again = read_project_with(file, library, companion)?.show;
        // Read again, an item that is as long as its function follows it.
        let show = &following(show);
        let ids = Ids::new(&self.file, &self.show, show);
        let wanted = &Writer { show, ids: &ids, file: &self.file, original: &self.show };
        let found =
            &Writer { show: &again, ids: &Ids::default(), file: &self.file, original: &self.show };
        let mut names = Vec::new();
        // The numbers in an item can differ, but then it is still written the same.
        let is_renumbered = !ids.is_empty();
        macro_rules! compare {
            ($items:ident, $id:ident, $item:ident, $what:literal) => {
                for (&id, item) in &show.$items {
                    let new = $id(ids.$item(id));
                    let is_same = again.$items.get(&new).is_some_and(|other| {
                        let is_written_the_same =
                            || found.$item(new, other) == wanted.$item(id, item);
                        other == item || is_renumbered && is_written_the_same()
                    });
                    if !is_same {
                        names.push(format!(concat!($what, " {}"), item.name));
                    }
                }
                let known: BTreeSet<_> = show.$items.keys().map(|&id| ids.$item(id)).collect();
                for (_, item) in again.$items.iter().filter(|(id, _)| !known.contains(&id.0)) {
                    names
                        .push(format!(concat!($what, " {}, which was not in the show"), item.name));
                }
            };
        }
        compare!(fixtures, FixtureId, fixture, "fixture");
        compare!(groups, GroupId, group, "fixture group");
        compare!(palettes, PaletteId, palette, "palette");
        compare!(functions, FunctionId, function, "function");
        let groups = |writer: &Writer| -> Vec<Element> {
            let groups = writer.show.channels_groups.iter();
            groups.map(|(id, group)| writer.channels_group(*id, group)).collect()
        };
        if groups(wanted) != groups(found) {
            names.push("channels groups".into());
        }
        for (id, universe) in &show.universes {
            if again.universes.get(id) != Some(universe) {
                names.push(format!("universe {}", universe.name));
            }
        }
        // A profile of the library counts more than that of the show.
        let used: BTreeSet<_> =
            show.universes.values().filter_map(|universe| universe.profile.as_ref()).collect();
        for profile in used.iter().filter_map(|name| show.profiles.get(*name)) {
            let name = profile.name();
            if again.profiles.get(&name).is_some_and(|other| other != profile) {
                names.push(format!("input profile {name}, which is another one in the library"));
            }
        }
        for name in show.layouts.keys().filter(|name| used.contains(name)) {
            if again.layouts.get(name) != show.layouts.get(name) {
                names.push(format!("the layout of {name}"));
            }
        }
        let types: BTreeSet<_> = show.fixtures.values().map(|fixture| &fixture.def).collect();
        for (key, look) in show.looks.iter().filter(|(key, _)| types.contains(key)) {
            if again.looks.get(key).is_some_and(|other| other != look) {
                names.push(format!("the look of {}, which is another one in the library", key.0));
            }
        }
        // The file only has the name of a script.
        for (name, source) in &show.scripts {
            if again.scripts.get(name).is_some_and(|other| other != source) {
                names.push(format!("matrix script {name}, which is another one in the library"));
            }
        }
        for (id, stack) in &show.cue_stacks {
            if again.cue_stacks.get(id) != Some(stack) {
                names.push(format!("cues of playback {}", u64::from(id.0) + 1));
            }
        }
        if again.beats != show.beats {
            names.push("tempo".into());
        }
        if again.startup != show.startup.map(|id| FunctionId(ids.function(id))) {
            names.push("function that starts with the show".into());
        }
        names.extend(stage::differences(wanted, found, self.folder.as_deref()));
        let original = &self.original_console(show, self.is_first(show)).1;
        let (wanted, found) = (&Writer { original, ..*wanted }, &Writer { original, ..*found });
        names.extend(console::differences(wanted, found, self.folder.as_deref()));
        if let Some(spare) = &show.spare {
            let (show, again) = (&with_spare_in_use(show), &with_spare_in_use(&again));
            let original = &self.original_console(show, spare.is_first).1;
            let wanted = &Writer { show, original, ..*wanted };
            let found = &Writer { show: again, original, ..*found };
            let changed = console::differences(wanted, found, self.folder.as_deref());
            names.extend(changed.iter().map(|name| format!("{name} (second console)")));
        }
        Ok(ReadBack { show: again, is_renumbered, changed: names })
    }

    /// To be called when the new file goes to another folder than `folder`, where the file was. It
    /// still finds its pictures and videos there.
    pub fn leave(&mut self, folder: &Path) {
        self.folder = Some(folder.into());
    }
}

fn with_spare_in_use(show: &Show) -> Show {
    let mut show = show.clone();
    show.swap_consoles();
    show
}

/// The show with [`Timeline::follow_lengths`] for every timeline.
fn following(show: &Show) -> Show {
    let mut all = show.clone();
    for function in all.functions.values_mut() {
        if let FunctionKind::Timeline(timeline) = &mut function.kind {
            timeline.follow_lengths(&show.functions);
        }
    }
    all
}

fn write_cue_stack(CueStackId(id): CueStackId, stack: &CueStack) -> Element {
    let mut element = Element::new("CueStack").with("ID", id);
    element.children.push(write_speed(stack.speed));
    for cue in &stack.cues {
        let mut child = Element::new("Cue").with("Name", &cue.name);
        let values = cue.values.iter().map(|(DmxChannel(channel), value)| {
            Element::new("Value").with("Channel", channel).containing(value)
        });
        child.children.extend(values);
        child.children.push(write_speed(cue.speed));
        element.children.push(child);
    }
    element
}

/// Whether the file is named as it is seen from the folder of the project.
fn is_in_folder(path: &str) -> bool {
    let is_windows = path.as_bytes().get(1) == Some(&b':') || path.starts_with('\\');
    // A colon in front stands for something inside QLC+.
    let is_elsewhere = is_windows || path.starts_with([':', '/']) || path.contains("://");
    !path.is_empty() && path != "None" && !is_elsewhere
}

fn full_path(path: &str, folder: &Path) -> String {
    format!("{}/{path}", folder.display())
}

fn relocate(element: &mut Element, folder: &Path) {
    let is_file = is_in_folder;
    let full = |path: &str| full_path(path, folder);
    let names = ["BackgroundImage", "Background", "BackgroundItem", "Filename", "Source"];
    if names.contains(&element.name.as_str())
        && element.children.is_empty()
        && is_file(&element.text)
    {
        element.text = full(&element.text);
    }
    // A lens belongs to a lamp of QLC+, which it names.
    let is_lens = element.name == "LightEmitter";
    for (name, value) in &mut element.attributes {
        if ["Icon", "Res"].contains(&name.as_str()) && !is_lens && is_file(value) {
            *value = full(value);
        }
    }
    for child in &mut element.children {
        relocate(child, folder);
    }
}

/// Brings the elements of one kind in line with the show. `write` is told whether to write the
/// item as it is after the edits.
fn update<Id: Copy + Ord, T: PartialEq>(
    parent: &mut Element,
    name: &str,
    order: &[&str],
    (before, after): (&BTreeMap<Id, T>, &BTreeMap<Id, T>),
    id_of: impl Fn(Part) -> Option<Id>,
    write: impl Fn(bool, Id, &T) -> Element,
) {
    let mut found = BTreeSet::new();
    parent.children.retain_mut(|child| {
        let Some(id) = child.part.and_then(&id_of) else { return true };
        let Some(item) = after.get(&id) else { return false };
        found.insert(id);
        let new = write(true, id, item);
        match before.get(&id).map(|item| write(false, id, item)) {
            Some(old) if old.attribute("Type") == new.attribute("Type") => merge(child, &old, &new),
            _ => *child = new,
        }
        true
    });
    for (&id, item) in after.iter().filter(|(id, _)| !found.contains(id)) {
        let at = parent.place_for(name, order);
        parent.children.insert(at, write(true, id, item));
    }
}

/// All numbers in a file, of what it has and of what is missing. Something new with the number of
/// something missing would take its place.
#[derive(Default)]
struct Used {
    fixtures: BTreeSet<u32>,
    groups: BTreeSet<u32>,
    palettes: BTreeSet<u32>,
    functions: BTreeSet<u32>,
}

impl Used {
    fn collect(&mut self, element: &Element) {
        let parse = |text: &str| text.trim().parse::<u32>().ok().filter(|id| *id != NONE);
        let attribute = |name| element.attribute(name).and_then(parse);
        let own = || attribute("ID").into_iter().chain(parse(&element.text));
        match element.name.as_str() {
            "Fixture" => {
                self.fixtures.extend(own());
                self.fixtures.extend(element.child("ID").map(|id| number(&id.text)));
            }
            "FixtureVal" | "FxItem" => self.fixtures.extend(attribute("ID")),
            "ChannelsGroup" => {
                self.fixtures.extend(element.text.split(',').step_by(2).filter_map(parse));
            }
            // The values of a sequence: a fixture, its channels, the next fixture, and so on.
            "Step" if element.attribute("Values").is_some() => {
                self.fixtures.extend(element.text.split(':').step_by(2).filter_map(parse));
            }
            "Step" | "Function" | "Chaser" | "ShowFunction" => self.functions.extend(own()),
            "FixtureGroup" => self.groups.extend(own()),
            "Palette" => self.palettes.extend(own()),
            _ => {}
        }
        self.fixtures.extend(attribute("Fixture"));
        for name in ["Autostart", "BoundScene", "SceneID", "Function", "FunctionID"] {
            self.functions.extend(attribute(name));
        }
        element.children.iter().for_each(|child| self.collect(child));
    }
}

/// The numbers in the file, where they are not the ones in the show.
#[derive(Debug, Default)]
struct Ids {
    fixtures: BTreeMap<u32, u32>,
    groups: BTreeMap<u32, u32>,
    palettes: BTreeMap<u32, u32>,
    functions: BTreeMap<u32, u32>,
}

impl Ids {
    /// `file` is the original.
    fn new(file: &Element, before: &Show, after: &Show) -> Self {
        let mut used = Used::default();
        used.collect(file);
        // `known` is what the show had, and `ids` what it has.
        let renumber = |taken: &BTreeSet<u32>, known: &BTreeSet<u32>, ids: &BTreeSet<u32>| {
            let last = ids.last().max(taken.last()).copied().unwrap_or(0);
            let free = (last.saturating_add(1)..NONE).chain(0..last);
            let mut free = free.filter(|id| !taken.contains(id) && !ids.contains(id));
            let clashing = ids.difference(known).filter(|id| taken.contains(id));
            clashing.filter_map(|id| Some((*id, free.next()?))).collect()
        };
        macro_rules! renumber {
            ($kind:ident) => {{
                let ids = |show: &Show| show.$kind.keys().map(|id| id.0).collect();
                renumber(&used.$kind, &ids(before), &ids(after))
            }};
        }
        Self {
            fixtures: renumber!(fixtures),
            groups: renumber!(groups),
            palettes: renumber!(palettes),
            functions: renumber!(functions),
        }
    }

    fn is_empty(&self) -> bool {
        let all = [&self.fixtures, &self.groups, &self.palettes, &self.functions];
        all.iter().all(|ids| ids.is_empty())
    }

    fn fixture(&self, FixtureId(id): FixtureId) -> u32 {
        self.fixtures.get(&id).copied().unwrap_or(id)
    }

    fn group(&self, GroupId(id): GroupId) -> u32 {
        self.groups.get(&id).copied().unwrap_or(id)
    }

    fn palette(&self, PaletteId(id): PaletteId) -> u32 {
        self.palettes.get(&id).copied().unwrap_or(id)
    }

    fn function(&self, FunctionId(id): FunctionId) -> u32 {
        self.functions.get(&id).copied().unwrap_or(id)
    }
}

fn is_qlc5(file: &Element) -> bool {
    let version = file.child("Creator").and_then(|creator| creator.child("Version"));
    version.is_some_and(|version| project::is_qlc5(&version.text))
}

/// Writes the parts of one show the way QLC+ 4.14 does.
struct Writer<'a> {
    show: &'a Show,
    ids: &'a Ids,
    /// The original.
    file: &'a Element,
    /// The show in the original.
    original: &'a Show,
}

impl Writer<'_> {
    fn is_qlc5(&self) -> bool {
        is_qlc5(self.file)
    }

    /// Whether a fixture of the show has the number or an address of this one.
    fn is_in_the_way(&self, left_out: &Element) -> bool {
        let field = |name| left_out.child(name).map_or(0, |field| number(&field.text)) as usize;
        let count = field("Channels").max(1);
        let start = Some(field("Address")).filter(|start| start + count <= UNIVERSE_SIZE);
        let start = start.unwrap_or(0);
        self.show.fixtures.iter().any(|(&id, fixture)| {
            let other = fixture.address as usize;
            let overlaps = fixture.universe as usize == field("Universe")
                && start < other + self.show.channel_count(fixture)
                && other < start + count;
            self.ids.fixture(id) as usize == field("ID") || overlaps
        })
    }

    fn fixture(&self, id: FixtureId, fixture: &Fixture) -> Element {
        let mut element = Element::new("Fixture");
        let channels = self.show.channel_count(fixture);
        let (manufacturer, model) = fixture.def.0.split_once('/').unwrap_or(("", &fixture.def.0));
        let unknown =
            (manufacturer == "Unknown").then(|| self.unknown_type(model, channels)).flatten();
        let mut size = None;
        let (manufacturer, model, mode) = match (manufacturer, model, unknown) {
            (.., Some(names)) => names,
            ("Generic", "Generic", _) | ("Unknown", ..) => ("Generic", "Generic", "Generic"),
            ("Generic", "RGBPanel", _) => {
                let mode = fixture.mode.split_once(", ").map_or(&*fixture.mode, |(mode, _)| mode);
                let def = self.show.definitions.get(&fixture.def);
                // QLC+ needs a size, also if nobody knows it.
                size = def.and_then(|def| def.mode(&fixture.mode)).map(|mode| {
                    let physical = mode.physical.as_ref();
                    physical.map_or((mode.heads.len() as u32, 1), |it| (it.width_mm, it.height_mm))
                });
                (manufacturer, model, mode)
            }
            _ => (manufacturer, model, fixture.mode.as_str()),
        };
        element.field("Manufacturer", manufacturer);
        element.field("Model", model);
        element.field("Mode", mode);
        if let Some((width, height)) = size {
            element.field("Width", width);
            element.field("Height", height);
        }
        element.field("ID", self.ids.fixture(id));
        element.field("Name", &fixture.name);
        element.field("Universe", fixture.universe);
        element.field("Address", fixture.address);
        element.field("Channels", channels);
        let with_rule = |rule| {
            let channels = fixture.merge.iter().filter(move |(_, known)| **known == rule);
            channels.map(|(channel, _)| *channel).collect::<Vec<_>>()
        };
        for (name, channels) in [
            ("ExcludeFade", fixture.no_fade.iter().copied().collect()),
            ("ForcedHTP", with_rule(Merge::Htp)),
            ("ForcedLTP", with_rule(Merge::Ltp)),
        ] {
            if !channels.is_empty() {
                let channels: Vec<_> = channels.iter().map(ToString::to_string).collect();
                element.field(name, channels.join(","));
            }
        }
        for (channel, name) in &fixture.modifiers {
            let modifier = Element::new("Modifier").with("Channel", channel).with("Name", name);
            element.children.push(modifier);
        }
        element
    }

    fn channels_group(
        &self,
        ChannelsGroupId(id): ChannelsGroupId,
        group: &ChannelsGroup,
    ) -> Element {
        let mut element = Element::new("ChannelsGroup")
            .with("ID", id)
            .with("Name", &group.name)
            .with("Value", group.level);
        if let Some(input) = group.input {
            element.set("InputUniverse", input.universe);
            element.set("InputChannel", input.channel);
        }
        let channels = group.channels.iter();
        let channels = channels.map(|(id, channel)| format!("{},{channel}", self.ids.fixture(*id)));
        element.containing(channels.collect::<Vec<_>>().join(","))
    }

    /// The names of a type that QLCrs has no definition for. `model` is the manufacturer and the
    /// model in one.
    fn unknown_type(&self, model: &str, channels: usize) -> Option<(&str, &str, &str)> {
        let fixtures = self.file.child("Engine")?.children.iter().filter(|c| c.name == "Fixture");
        fixtures.into_iter().find_map(|fixture| {
            let field = |name| fixture.child(name).map_or("", |field| field.text.trim());
            let name = |name| fixture.child(name).map_or("", |field| field.text.as_str());
            let names = (name("Manufacturer"), name("Model"), name("Mode"));
            let is_same = format!("{} {}", names.0, names.1) == model
                && field("Channels").parse() == Ok(channels);
            is_same.then_some(names)
        })
    }
}

/// Their order in the file is the order that QLC+ shows them in.
fn write_channels_groups(engine: &mut Element, before: &Writer, after: &Writer) {
    let (old, new) = (&before.show.channels_groups, &after.show.channels_groups);
    if old == new {
        return;
    }
    let mut known = BTreeMap::new();
    let mut place = None;
    let children = std::mem::take(&mut engine.children);
    for child in children {
        if let Some(Part::ChannelsGroup(id)) = child.part {
            place.get_or_insert(engine.children.len());
            known.insert(id, child);
        } else {
            engine.children.push(child);
        }
    }
    let groups = new.iter().map(|(id, group)| {
        let element = after.channels_group(*id, group);
        let original = known.remove(id).zip(old.iter().find(|(old, _)| old == id));
        match original {
            Some((mut original, (_, old))) => {
                merge(&mut original, &before.channels_group(*id, old), &element);
                original
            }
            None => element,
        }
    });
    let groups: Vec<_> = groups.collect();
    let at = place.unwrap_or_else(|| engine.place_for("ChannelsGroup", ENGINE));
    engine.children.splice(at..at, groups);
}

fn write_beats(beats: Beats) -> Element {
    let element = Element::new("BeatGenerator");
    let source = match beats.source {
        // Without the tempo, because QLCrs does not know the one in the file.
        BeatSource::Off => return element.with("BeatType", "Disabled"),
        BeatSource::Internal => "Internal",
        BeatSource::Input => "Plugin",
        BeatSource::Audio => "Audio",
    };
    element.with("BeatType", source).with("BPM", beats.bpm.rounded())
}

fn write_universe(id: u16, universe: &Universe, is_qlc5: bool) -> Element {
    let mut element = Element::new("Universe").with("Name", &universe.name).with("ID", id);
    let passthrough = match universe.passthrough {
        None => None,
        Some(Passthrough::Highest) if !is_qlc5 => Some("True"),
        // Version 4 turns it off if it does not know the value.
        Some(_) if !is_qlc5 => None,
        Some(Passthrough::Highest) => Some("HTP"),
        Some(Passthrough::Latest) => Some("LTP"),
        Some(Passthrough::Input) => Some("Overwrite"),
    };
    if let Some(mode) = passthrough {
        element.set("Passthrough", mode);
    }
    if let Some(input) = &universe.input {
        let mut input = write_patch("Input", input);
        if let Some(profile) = &universe.profile {
            input.set("Profile", profile);
        }
        element.children.push(input);
    }
    element.children.extend(universe.outputs.iter().map(|patch| write_patch("Output", patch)));
    element.children.extend(universe.feedback.iter().map(|patch| write_patch("Feedback", patch)));
    element
}

fn write_patch(name: &str, Patch { adapter, device, options }: &Patch) -> Element {
    let mut element = Element::new(name).with("Plugin", adapter);
    if let Some(id) = device.id.as_ref().or(device.name.as_ref()) {
        element.set("UID", id);
    }
    if let Some(name) = &device.name {
        element.set("Name", name);
    }
    if let Some(line) = device.line {
        element.set("Line", line);
    }
    if !options.is_empty() {
        let mut parameters = Element::new("PluginParameters");
        for (name, value) in options {
            parameters.set(name, value);
        }
        element.children.push(parameters);
    }
    element
}
