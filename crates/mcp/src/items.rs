//! Each kind of item with the fields that an agent reads and writes. What [`read`] gives can be sent back.

mod central_colour;
mod controller;
mod fixture;
mod fixture_type;
mod function;
mod group;
mod palette;
mod scene;
pub mod script;
mod steps;
pub mod surface;
mod universe;
pub mod widget;

use qlcrs_api::IdKind;
use qlcrs_core::{Command, FixtureId, FunctionKind, Part, Show};
use serde_json::{Map, Value};

use crate::draft::Draft;
use crate::names::{Label, kind_of};

pub use scene::channel_name;

pub type Fields = Map<String, Value>;

/// What numbers a new item of this kind needs. `None` if it has a name instead, or if no such kind can be added.
pub fn id_kind(kind: &str) -> Option<IdKind> {
    Some(match kind {
        "fixture" => IdKind::Fixture,
        "group" => IdKind::Group,
        "palette" => IdKind::Palette,
        "central_colour" => IdKind::CentralColour,
        kind if function::ADDABLE.contains(&kind) => IdKind::Function,
        kind if widget::ADDABLE.contains(&kind) => IdKind::Widget,
        _ => return None,
    })
}

/// Adds an item. Returns what it is now.
pub fn add(draft: &mut Draft, mut fields: Fields) -> Result<Part, String> {
    let kind = match fields.remove("kind") {
        Some(Value::String(kind)) => kind,
        _ => return Err("`kind` is missing, such as \"scene\". `describe` lists them.".into()),
    };
    let part = match kind.as_str() {
        "fixture_type" => fixture_type::put(draft, None, fields)?,
        "fixture" => fixture::put(draft, None, fields)?,
        "group" => group::put(draft, None, fields)?,
        "palette" => palette::put(draft, None, fields)?,
        "central_colour" => central_colour::put(draft, None, fields)?,
        "universe" => universe::put(draft, None, fields)?,
        "controller" => controller::put(draft, None, fields)?,
        "surface" => surface::put(draft, None, fields)?,
        kind if function::ADDABLE.contains(&kind) => function::add(draft, kind, fields)?,
        kind if widget::ADDABLE.contains(&kind) => widget::add(draft, kind, fields)?,
        kind => {
            return Err(format!("An agent cannot add a \"{kind}\". `describe` lists what it can."));
        }
    };
    draft.new.insert(part.clone());
    Ok(part)
}

/// Changes only these fields of an item.
pub fn change(draft: &mut Draft, part: &Part, mut fields: Fields) -> Result<(), String> {
    let kind = kind_of(&draft.show, part).unwrap_or_default();
    if let Some(wanted) = fields.remove("kind")
        && wanted != kind
    {
        return Err(format!("{} is a {kind} and cannot become a {wanted}.", draft.label(part)));
    }
    match part {
        Part::Definition(key) => fixture_type::put(draft, Some(key), fields)?,
        Part::Fixture(id) => fixture::put(draft, Some(*id), fields)?,
        Part::Group(id) => group::put(draft, Some(*id), fields)?,
        Part::Palette(id) => palette::put(draft, Some(*id), fields)?,
        Part::CentralColour(id) => central_colour::put(draft, Some(*id), fields)?,
        Part::Universe(id) => universe::put(draft, Some(*id), fields)?,
        Part::Layout(name) => controller::put(draft, Some(name), fields)?,
        Part::Surface(name) => surface::put(draft, Some(name), fields)?,
        Part::Function(id) => return function::change(draft, *id, fields),
        Part::Widget(id) => return widget::change(draft, *id, fields),
        _ => return Err(format!("An agent cannot change {part}.")),
    };
    Ok(())
}

pub fn delete(draft: &mut Draft, part: &Part) -> Result<(), String> {
    let command = match part {
        Part::Definition(key) => Command::RemoveDefinition(key.clone()),
        Part::Fixture(id) => Command::RemoveFixture(*id),
        Part::Group(id) => Command::RemoveGroup(*id),
        Part::Palette(id) => Command::RemovePalette(*id),
        Part::CentralColour(id) => Command::RemoveCentralColour(*id),
        Part::Function(id) => Command::RemoveFunction(*id),
        Part::Widget(id) => Command::RemoveWidget(*id),
        Part::Layout(name) => Command::RemoveLayout(name.clone()),
        Part::Surface(name) => Command::RemoveSurface(name.clone()),
        Part::Universe(id) => return universe::delete(draft, *id),
        _ => return Err(format!("An agent cannot delete {part}.")),
    };
    draft.run(vec![command])
}

/// The fields that can be changed, with the kind. `None` if the show has no such item.
pub fn read(show: &Show, part: &Part) -> Option<Value> {
    let kind = kind_of(show, part)?;
    let mut fields = match part {
        Part::Definition(key) => fixture_type::read(show.definitions.get(key)?),
        Part::Fixture(id) => fixture::read(show, *id)?,
        Part::Group(id) => group::read(show, show.groups.get(id)?),
        Part::Palette(id) => palette::read(show.palettes.get(id)?),
        Part::CentralColour(id) => central_colour::read(show, show.central_colours.get(id)?),
        Part::Universe(id) => universe::read(show, *id)?,
        Part::Layout(name) => controller::read(show, name)?,
        Part::Surface(name) => surface::read(show, name)?,
        Part::Function(id) => function::read(show, show.functions.get(id)?),
        Part::Widget(id) => widget::read(show, show.console.get(id)?),
        _ => return None,
    };
    if let Value::Object(fields) = &mut fields {
        fields.insert("kind".into(), kind.into());
    }
    Some(fields)
}

/// What else helps to work with it: the channels and heads of a fixture, the controls and lights of a controller, the
/// middle of a surface.
pub fn info(show: &Show, part: &Part) -> Option<Value> {
    match part {
        Part::Fixture(id) => Some(fixture::info(show, *id)),
        Part::Universe(id) => universe::info(show, *id),
        Part::Surface(name) => surface::info(show, name),
        Part::Function(id) => match &show.functions.get(id)?.kind {
            FunctionKind::Script(script) => Some(script::info(show, script)),
            _ => None,
        },
        _ => None,
    }
}

fn label(show: &Show, part: Part) -> String {
    Label(show, &part).to_string()
}

fn fixture_label(show: &Show, id: FixtureId) -> String {
    label(show, Part::Fixture(id))
}

/// A field that a new item cannot do without.
fn needed<T>(field: Option<T>, name: &str) -> Result<T, String> {
    field.ok_or_else(|| format!("`{name}` is missing."))
}
