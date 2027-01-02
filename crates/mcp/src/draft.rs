use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use qlcrs_api::{Answer, IdKind, LibraryItem, LibraryKey, Request, WaitingChange};
use qlcrs_core::{
    CentralColourId, Command, CommandError, DefKey, FixtureDef, FixtureId, FunctionId, GroupId,
    PaletteId, Part, Show, WidgetId,
};

use crate::link::{Link, unexpected};
use crate::names::{self, Kind, Label};
use crate::values::from_one;

/// An edit that grows, with the show as it would be after it.
pub struct Draft<'a> {
    pub show: Show,
    pub commands: Vec<Command>,
    /// What the edit adds.
    pub new: BTreeSet<Part>,
    /// Where new functions go that name no folder.
    pub folder: String,
    link: &'a mut Link,
    ids: BTreeMap<IdKind, Vec<u32>>,
}

/// The show with what this agent's changes do that still wait.
pub fn with_waiting<'a>(show: &Show, waiting: impl Iterator<Item = &'a WaitingChange>) -> Show {
    let mut show = show.clone();
    for change in waiting {
        // The engine drops one that no longer fits, and tells it.
        let _ = show.apply(&change.commands);
    }
    show
}

impl<'a> Draft<'a> {
    pub fn new(show: Show, folder: String, link: &'a mut Link) -> Self {
        let (commands, new, ids) = Default::default();
        Self { show, commands, new, folder, link, ids }
    }

    /// The first of as many numbers in a row that nobody else uses.
    pub fn take_ids(&mut self, kind: IdKind, count: u32) -> Result<u32, String> {
        match self.link.ask(Request::NewIds { kind, count })? {
            Answer::NewIds(first) => Ok(first),
            other => Err(unexpected(&other)),
        }
    }

    /// Gets numbers for [`next_id`](Self::next_id).
    pub fn reserve(&mut self, kind: IdKind, count: u32) -> Result<(), String> {
        let first = self.take_ids(kind, count)?;
        // The last one is taken first.
        self.ids.insert(kind, (first..first + count).rev().collect());
        Ok(())
    }

    pub fn next_id(&mut self, kind: IdKind) -> Result<u32, String> {
        if self.ids.get(&kind).is_none_or(Vec::is_empty) {
            self.reserve(kind, 1)?;
        }
        Ok(self.ids.get_mut(&kind).and_then(Vec::pop).expect("one was just added"))
    }

    /// Adds the commands, or none of them with the reason.
    pub fn run(&mut self, commands: Vec<Command>) -> Result<(), String> {
        self.show.apply(&commands).map_err(|error| self.explain(&error))?;
        self.commands.extend(commands);
        Ok(())
    }

    /// Why a command does not work, and what would.
    fn explain(&self, error: &CommandError) -> String {
        let label = |part| self.label(&part);
        match error {
            CommandError::AddressTaken { by, .. } => {
                format!("{} has channels there.", label(Part::Fixture(*by)))
            }
            CommandError::FunctionInUse { function, by } => format!(
                "{} is still used by {}. Change or delete that one, too.",
                label(Part::Function(*function)),
                label(Part::Function(*by))
            ),
            CommandError::UnknownMode { def, mode } => {
                let modes = self.show.definitions.get(def).map(|def| mode_names(def));
                format!("There is no mode \"{mode}\". There are: {}.", modes.unwrap_or_default())
            }
            error => format!("It does not fit the show: {error}."),
        }
    }

    pub fn label(&self, part: &Part) -> String {
        Label(&self.show, part).to_string()
    }

    pub fn find(&self, text: &str, kinds: &[Kind]) -> Result<Part, String> {
        names::find(&self.show, &self.new, text, kinds)
    }

    pub fn fixture(&self, text: &str) -> Result<FixtureId, String> {
        match self.find(text, &[Kind::Fixture])? {
            Part::Fixture(id) => Ok(id),
            _ => unreachable!("only fixtures were looked for"),
        }
    }

    pub fn function(&self, text: &str) -> Result<FunctionId, String> {
        match self.find(text, &[Kind::Function])? {
            Part::Function(id) => Ok(id),
            _ => unreachable!("only functions were looked for"),
        }
    }

    /// `None` for an empty text.
    pub fn function_or_none(&self, text: &str) -> Result<Option<FunctionId>, String> {
        (!text.is_empty()).then(|| self.function(text)).transpose()
    }

    pub fn group(&self, text: &str) -> Result<GroupId, String> {
        match self.find(text, &[Kind::Group])? {
            Part::Group(id) => Ok(id),
            _ => unreachable!("only groups were looked for"),
        }
    }

    pub fn palette(&self, text: &str) -> Result<PaletteId, String> {
        match self.find(text, &[Kind::Palette])? {
            Part::Palette(id) => Ok(id),
            _ => unreachable!("only palettes were looked for"),
        }
    }

    pub fn central_colour(&self, text: &str) -> Result<CentralColourId, String> {
        match self.find(text, &[Kind::CentralColour])? {
            Part::CentralColour(id) => Ok(id),
            _ => unreachable!("only central colours were looked for"),
        }
    }

    pub fn widget(&self, text: &str) -> Result<WidgetId, String> {
        match self.find(text, &[Kind::Widget])? {
            Part::Widget(id) => Ok(id),
            _ => unreachable!("only widgets were looked for"),
        }
    }

    /// A channel of a fixture by its name, or by its number from 1.
    pub fn channel(&self, id: FixtureId, text: &str) -> Result<u16, String> {
        let fixture = &self.show.fixtures[&id];
        let channels = self.show.channels(fixture).unwrap_or_default();
        if let Some(at) = channels.iter().position(|channel| channel.name == text) {
            return Ok(at as u16);
        }
        let number = text.parse().ok().and_then(|number| from_one(number, "channel").ok());
        number.filter(|at| usize::from(*at) < channels.len()).ok_or_else(|| {
            let names: Vec<_> = channels.iter().map(|channel| &*channel.name).collect();
            format!("{} has no channel \"{text}\", but: {}.", fixture.name, names.join(", "))
        })
    }

    /// A head, which counts from 1 for the agent.
    pub fn head(&self, id: FixtureId, number: u32) -> Result<u16, String> {
        let count = self.show.head_count(&self.show.fixtures[&id]);
        let head = from_one(number, "head")?;
        match head < count {
            true => Ok(head),
            false => Err(format!("{} has only {count} heads.", self.show.fixtures[&id].name)),
        }
    }

    /// A fixture type with this mode, from the show or else from the library.
    pub fn fixture_type(&mut self, text: &str, mode: &str) -> Result<Arc<FixtureDef>, String> {
        let of_show = self.find(text, &[Kind::FixtureType]).ok();
        let of_show = of_show.or_else(|| {
            let part = Part::Definition(DefKey(text.into()));
            self.show.has(&part).then_some(part)
        });
        let key = match of_show {
            Some(Part::Definition(key)) => {
                let def = &self.show.definitions[&key];
                if def.mode(mode).is_some() {
                    return Ok(def.clone());
                }
                key
            }
            _ => DefKey(text.strip_prefix("fixture_type:").unwrap_or(text).into()),
        };
        let found = self.link.library_item(LibraryKey::Definition(key.clone()));
        let def = match (found, self.show.definitions.get(&key)) {
            (Ok(LibraryItem::Definition(def)), _) => def,
            (_, Some(def)) => def.clone(),
            (_, None) => {
                return Err(format!(
                    "No fixture type is called \"{text}\". It is \"Manufacturer/Model\": look with \
                     `find` in the library, or add one of the kind `fixture_type`."
                ));
            }
        };
        match def.mode(mode) {
            Some(_) => Ok(def),
            None => Err(format!(
                "{} has no mode \"{mode}\". There are: {}.",
                def.title(),
                mode_names(&def)
            )),
        }
    }

    /// Something from the library of this computer. Fails if it is not there.
    pub fn library_item(&mut self, key: LibraryKey) -> Result<LibraryItem, String> {
        self.link.library_item(key)
    }

    /// Puts what this name means from the library into the show, unless it is there.
    pub fn take_from_library(&mut self, key: LibraryKey) -> Result<(), String> {
        let is_there = match &key {
            LibraryKey::Script(name) => self.show.scripts.contains_key(name),
            LibraryKey::Profile(name) => self.show.profiles.contains_key(name),
            _ => false,
        };
        if is_there {
            return Ok(());
        }
        let commands = match (&key, self.link.library_item(key.clone())?) {
            (LibraryKey::Script(name), LibraryItem::Script(source)) => {
                vec![Command::PutScript(name.clone(), source)]
            }
            (_, LibraryItem::Profile { profile, layout }) => {
                LibraryItem::put_profile(profile, layout)
            }
            _ => return Err("QLCrs gave something else than what was asked for.".into()),
        };
        self.run(commands)
    }
}

fn mode_names(def: &FixtureDef) -> String {
    def.modes.iter().map(|mode| &*mode.name).collect::<Vec<_>>().join(", ")
}
