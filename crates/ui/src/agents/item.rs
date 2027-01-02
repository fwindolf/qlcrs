//! One thing of a show as it was at some time, so that two of them can be compared.

use std::collections::BTreeMap;
use std::sync::Arc;

use qlcrs_api::WaitingChange;
use qlcrs_core::{
    Command, Fixture, FixtureGroup, Function, FunctionId, Part, Show, Universe, Widget,
};

use crate::shared::function_tree::name_of;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Function(Box<Function>),
    Fixture(Box<Fixture>),
    Widget(Box<Widget>),
    Group(Box<FixtureGroup>),
    Universe(Box<Universe>),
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
    matches!(
        command,
        Command::RemoveDefinition(_)
            | Command::RemoveModifier(_)
            | Command::RemoveFixture(_)
            | Command::RemoveScript(_)
            | Command::RemoveGroup(_)
            | Command::RemoveChannelsGroup(_)
            | Command::RemovePalette(_)
            | Command::RemoveCueStack(_)
            | Command::RemoveFunction(_)
            | Command::RemoveWidget(_)
            | Command::RemoveUniverse(_)
            | Command::RemoveMidiTemplate(_)
            | Command::RemoveProfile(_)
            | Command::RemoveLayout(_)
            | Command::RemoveLook(_)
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

/// The names of the functions that a waiting change adds or renames.
pub fn coming_functions(change: &WaitingChange) -> BTreeMap<FunctionId, String> {
    let names = change.commands.iter().filter_map(|command| match command {
        Command::PutFunction(id, function) => Some((*id, name_of(*id, function))),
        _ => None,
    });
    names.collect()
}
