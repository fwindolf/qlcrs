//! One thing of a show as it was at some time, so that two of them can be compared.

use std::collections::BTreeMap;
use std::sync::Arc;

use qlcrs_api::WaitingChange;
use qlcrs_core::{
    Command, ControllerLayout, Fixture, FixtureGroup, FixtureId, Function, FunctionId,
    InputProfile, Part, Place, Show, Surface, Universe, Widget,
};

use crate::shared::function_tree::name_of;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Function(Box<Function>),
    Fixture(Box<Fixture>),
    Widget(Box<Widget>),
    Group(Box<FixtureGroup>),
    Universe(Box<Universe>),
    Places(Vec<Place>),
    Layout(Arc<ControllerLayout>),
    Surface(Surface),
    /// Nothing that is told in detail.
    Other,
}

impl Item {
    /// Nothing if it is not in the show.
    pub fn of(show: &Show, part: &Part) -> Option<Self> {
        match part {
            Part::Function(id) => {
                show.functions.get(id).map(|it| Self::Function(Box::new(it.clone())))
            }
            Part::Fixture(id) => {
                show.fixtures.get(id).map(|it| Self::Fixture(Box::new(it.clone())))
            }
            Part::Widget(id) => show.console.get(id).map(|it| Self::Widget(Box::new(it.clone()))),
            Part::InSpare(part) => match (&**part, &show.spare) {
                (Part::Widget(id), Some(spare)) => {
                    spare.widgets.get(id).map(|it| Self::Widget(Box::new(it.clone())))
                }
                _ => show.has(&Part::InSpare(part.clone())).then_some(Self::Other),
            },
            Part::Group(id) => show.groups.get(id).map(|it| Self::Group(Box::new(it.clone()))),
            Part::Universe(id) => {
                show.universes.get(id).map(|it| Self::Universe(Box::new(it.clone())))
            }
            Part::Places(id) => show.places.get(id).cloned().map(Self::Places),
            Part::Layout(name) => show.layouts.get(name).cloned().map(Self::Layout),
            Part::Surface(name) => show.surfaces.get(name).cloned().map(Self::Surface),
            other => show.has(other).then_some(Self::Other),
        }
    }

    /// What the command makes of its part, if it says all of it.
    fn made_by(command: &Command) -> Option<Option<Self>> {
        Some(Some(match command {
            Command::InSpare(command) => return Self::made_by(command),
            Command::PutFunction(_, it) => Self::Function(Box::new(it.clone())),
            Command::PutFixture(_, it) => Self::Fixture(Box::new(it.clone())),
            Command::PutWidget(_, it) => Self::Widget(Box::new(it.clone())),
            Command::PutGroup(_, it) => Self::Group(Box::new(it.clone())),
            Command::PutUniverse(_, it) => Self::Universe(Box::new(it.clone())),
            command if removes(command) => return Some(None),
            Command::PutPlaces(_, it) => Self::Places(it.clone()),
            Command::PutLayout(it) => Self::Layout(it.clone()),
            Command::PutSurface { surface, .. } => Self::Surface(surface.clone()),
            Command::SetSceneChannel { .. } => return None,
            _ => Self::Other,
        }))
    }
}

pub fn removes(command: &Command) -> bool {
    let command = match command {
        Command::InSpare(command) => command,
        command => command,
    };
    if let Command::PutPlaces(_, places) = command {
        return places.is_empty();
    }
    matches!(
        command,
        Command::RemoveDefinition(_)
            | Command::RemoveModifier(_)
            | Command::RemoveFixture(_)
            | Command::RemoveScript(_)
            | Command::RemoveGroup(_)
            | Command::RemoveChannelsGroup(_)
            | Command::RemovePalette(_)
            | Command::RemoveCentralColour(_)
            | Command::RemoveCueStack(_)
            | Command::RemoveFunction(_)
            | Command::RemoveWidget(_)
            | Command::RemoveUniverse(_)
            | Command::RemoveMidiTemplate(_)
            | Command::RemoveProfile(_)
            | Command::RemoveLayout(_)
            | Command::RemoveLook(_)
            | Command::RemoveSurface(_)
            | Command::SetSpare(None)
    )
}

/// What each part of a waiting change will be.
pub fn after(show: &Arc<Show>, change: &WaitingChange) -> BTreeMap<Part, Option<Item>> {
    let mut after = BTreeMap::new();
    let mut is_told = true;
    for command in &change.commands {
        let Some(part) = command.part() else { continue };
        match Item::made_by(command) {
            Some(item) => _ = after.insert(part, item),
            None => is_told = false,
        }
    }
    if is_told && change.parts.iter().all(|part| after.contains_key(part)) {
        return after;
    }
    // What goes along is only known from the whole show.
    let mut whole = show.clone();
    // The engine has checked it. If it became wrong since, a new state is on its way.
    _ = Arc::make_mut(&mut whole).apply(&change.commands);
    change.parts.iter().map(|part| (part.clone(), Item::of(&whole, part))).collect()
}

/// What a waiting change brings that other parts of it name.
#[derive(Default)]
pub struct Coming {
    /// The names of the functions that it adds or renames.
    pub functions: BTreeMap<FunctionId, String>,
    pub fixtures: BTreeMap<FixtureId, String>,
    /// Controllers by their names.
    pub profiles: BTreeMap<String, Arc<InputProfile>>,
}

impl Coming {
    pub fn of(change: &WaitingChange) -> Self {
        let mut coming = Self::default();
        for command in &change.commands {
            match command {
                Command::PutFunction(id, function) => {
                    coming.functions.insert(*id, name_of(*id, function));
                }
                Command::PutFixture(id, fixture) => {
                    coming.fixtures.insert(*id, fixture.name.clone());
                }
                Command::PutProfile(profile) => {
                    coming.profiles.insert(profile.name(), profile.clone());
                }
                _ => {}
            }
        }
        coming
    }

    pub fn fixture<'a>(&'a self, show: &'a Show, id: FixtureId) -> Option<&'a str> {
        let known = || show.fixtures.get(&id).map(|fixture| &fixture.name);
        self.fixtures.get(&id).or_else(known).map(String::as_str)
    }
}
