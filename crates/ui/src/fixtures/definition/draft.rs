//! The definition while it is edited, with the steps to go back and forward.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::*;
use qlcrs_core::{ChannelDef, DefKey, FixtureDef, Physical};
use qlcrs_language::{heard, tr};

/// What the window begins with.
pub enum Start {
    New,
    /// One of the library, or one that only the show has.
    Edit(Arc<FixtureDef>),
    /// One that differs from that of the library, if there is one: of a file, or of the show.
    Other(Arc<FixtureDef>),
}

/// A field for text: its name, and the places of what it belongs to.
pub type Field = (&'static str, Option<usize>, Option<usize>);

/// The definition while it is edited. Every page shows it and changes it.
pub struct Draft {
    def: FixtureDef,
    start: FixtureDef,
    /// Saving changes something even if nothing was edited.
    is_other: bool,
    /// The one of the library that "Save" replaces.
    replaces: Option<DefKey>,
    known: BTreeSet<DefKey>,
    past: Vec<FixtureDef>,
    future: Vec<FixtureDef>,
    /// Where the last step was typed.
    typing: Option<Field>,
}

/// A step was taken back or done again. Holds the definition before that.
pub struct Went(pub FixtureDef);

impl EventEmitter<Went> for Draft {}

/// What was copied, also for the next definition that is edited.
#[derive(Default)]
pub struct Copied {
    pub channel: Option<ChannelDef>,
    pub physical: Option<Physical>,
}

impl Global for Copied {}

impl Draft {
    pub fn new(start: Start, known: BTreeSet<DefKey>) -> Self {
        let is_other = matches!(start, Start::Other(_));
        let (def, replaces) = match start {
            Start::New => {
                let author = ["USER", "USERNAME"].iter().find_map(|name| std::env::var(name).ok());
                let author = author.unwrap_or_default();
                (FixtureDef { kind: "Other".into(), author, ..FixtureDef::default() }, None)
            }
            Start::Edit(def) => (def.as_ref().clone(), Some(DefKey::of(&def))),
            Start::Other(def) => {
                let key = Some(DefKey::of(&def)).filter(|key| known.contains(key));
                (def.as_ref().clone(), key)
            }
        };
        Self {
            start: def.clone(),
            def,
            is_other,
            replaces,
            known,
            past: Vec::new(),
            future: Vec::new(),
            typing: None,
        }
    }

    pub fn def(&self) -> &FixtureDef {
        &self.def
    }

    pub fn replaces(&self) -> Option<&DefKey> {
        self.replaces.as_ref()
    }

    pub fn is_changed(&self) -> bool {
        self.def != self.start
    }

    /// Whether saving would do nothing.
    pub fn is_saved(&self) -> bool {
        !self.is_changed() && !self.is_other && self.replaces.is_some()
    }

    /// Whether saving replaces one that the user does not see here.
    pub fn hides_another(&self) -> bool {
        self.is_other && self.replaces.is_some()
    }

    /// Nobody replaces a type without having opened it.
    pub fn is_taken(&self) -> bool {
        let key = DefKey::of(&self.def);
        self.replaces.as_ref() != Some(&key) && self.known.contains(&key)
    }

    /// Why it cannot be saved.
    pub fn problem(&self) -> Option<String> {
        let problem = self.def.problems().first().map(|it| heard(&it.to_string()));
        problem.or_else(|| {
            let name = self.def.title();
            self.is_taken().then(|| tr!("{name} exists. Choose another model name.", name))
        })
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Everything typed into a field in one go is one step. It starts from what was there before, so a name
    /// that is half typed leaves no trace.
    fn step(&mut self, field: Option<Field>, change: impl FnOnce(&mut FixtureDef)) {
        let before = if field.is_some() && self.typing == field { self.past.pop() } else { None };
        let before = before.unwrap_or_else(|| self.def.clone());
        let mut def = before.clone();
        change(&mut def);
        self.typing = field;
        if def == before {
            self.typing = None;
        } else {
            self.past.push(before);
            self.future.clear();
        }
        self.def = def;
    }

    /// Goes one step back, or forward again. Returns the definition before that, if there was such a step.
    fn go(&mut self, forward: bool) -> Option<FixtureDef> {
        let (from, to) = match forward {
            true => (&mut self.future, &mut self.past),
            false => (&mut self.past, &mut self.future),
        };
        let before = std::mem::replace(&mut self.def, from.pop()?);
        to.push(before.clone());
        self.typing = None;
        Some(before)
    }
}

/// Changes the definition, and shows that on every page.
pub fn edit(draft: &Entity<Draft>, cx: &mut App, change: impl FnOnce(&mut FixtureDef)) {
    draft.update(cx, |draft, cx| {
        draft.step(None, change);
        cx.notify();
    });
}

/// Like [`edit`], for what the user types. `change` gets the definition from before this field was typed in.
pub fn type_in(
    draft: &Entity<Draft>,
    field: Field,
    cx: &mut App,
    change: impl FnOnce(&mut FixtureDef),
) {
    draft.update(cx, |draft, cx| {
        draft.step(Some(field), change);
        cx.notify();
    });
}

pub fn go(draft: &Entity<Draft>, forward: bool, cx: &mut App) {
    draft.update(cx, |draft, cx| {
        if let Some(before) = draft.go(forward) {
            cx.emit(Went(before));
            cx.notify();
        }
    });
}

/// The first place where two lists differ, within the new one.
pub fn first_change<T: PartialEq>(before: &[T], now: &[T]) -> Option<usize> {
    let same = before.iter().zip(now).take_while(|(before, now)| before == now).count();
    (before != now && !now.is_empty()).then(|| same.min(now.len() - 1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use qlcrs_core::{Alias, Capability, ChannelDef, FixtureDef};

    use super::{Draft, Start, first_change};

    fn draft() -> Draft {
        let channel = |name: &str| ChannelDef { name: name.into(), ..ChannelDef::default() };
        let mut def =
            FixtureDef { channels: ["Red", "Blue"].map(channel).into(), ..FixtureDef::default() };
        let alias = Alias { mode: "All".into(), channel: "Red".into(), becomes: "Blue".into() };
        def.channels[0].capabilities =
            vec![Capability { aliases: vec![alias], ..Capability::default() }];
        Draft::new(Start::Edit(def.into()), BTreeSet::new())
    }

    fn name(draft: &mut Draft, name: &str) {
        draft.step(Some(("name", Some(1), None)), |def| {
            def.change_channel(1, |it| it.name = name.into());
        });
    }

    #[test]
    fn a_name_that_is_typed_letter_by_letter_is_one_step() {
        let mut draft = draft();
        let start = draft.def.clone();
        for typed in ["R", "Re", "Red", "Redd", "Redder"] {
            name(&mut draft, typed);
        }
        let alias = &draft.def.channels[0].capabilities[0].aliases[0];
        assert_eq!((alias.channel.as_str(), alias.becomes.as_str()), ("Red", "Redder"));
        assert!(draft.go(false).is_some());
        assert_eq!(draft.def, start);
        assert!(draft.go(false).is_none());
        draft.go(true);
        assert_eq!(draft.def.channels[1].name, "Redder");
    }

    #[test]
    fn what_was_typed_and_deleted_again_is_no_step() {
        let mut draft = draft();
        name(&mut draft, "Bluer");
        name(&mut draft, "Blue");
        assert!(!draft.can_undo() && !draft.is_changed());
        name(&mut draft, "Cold");
        draft.step(None, |def| def.remove_channel(0));
        name(&mut draft, "Cold");
        draft.go(false);
        assert_eq!(draft.def.channels.len(), 2);
        assert_eq!(draft.def.channels[1].name, "Cold");
    }

    #[test]
    fn the_first_change_is_within_the_list() {
        assert_eq!(first_change(&[1, 2, 3], &[1, 3]), Some(1));
        assert_eq!(first_change(&[1, 2], &[1]), Some(0));
        assert_eq!(first_change(&[1], &[1, 2]), Some(1));
        assert_eq!(first_change(&[1], &[1]), None);
        assert_eq!(first_change(&[1], &[]), None);
    }
}
