//! The list of universes, and the commands that change it.

use std::collections::BTreeMap;
use std::ops::Range;

use crate::{Command, KeyLight, Show, Universe, WidgetId, WidgetKind};

/// QLC+ has as many in a new project.
const AT_FIRST: u16 = 4;

impl Show {
    /// The numbers of the universes, which QLC+ counts without gaps.
    pub fn universe_range(&self) -> Range<u16> {
        0..self.universes.keys().last().map_or(AT_FIRST, |last| last.saturating_add(1))
    }

    /// The name of a universe, or its number if it has none.
    pub fn universe_name(&self, id: u16) -> String {
        match self.universes.get(&id) {
            Some(universe) if !universe.name.is_empty() => universe.name.clone(),
            _ => format!("Universe {}", u32::from(id) + 1),
        }
    }

    /// What a control can show, if that is less than the profile of its universe says.
    pub fn key_lights(&self, universe: u16, channel: u32) -> Option<&[KeyLight]> {
        let profile = self.universes.get(&universe)?.profile.as_ref()?;
        self.layouts.get(profile)?.lights(channel)
    }

    /// The buttons whose pads can show the kinds of light of their controller, such as dim or blinking.
    pub fn pads_with_kinds(&self) -> Vec<WidgetId> {
        let pads = self.console.iter().filter(|(_, widget)| match &widget.kind {
            WidgetKind::Button(button) => button.trigger.control.is_some_and(|control| {
                self.key_lights(control.universe, control.channel).is_none()
            }),
            _ => false,
        });
        pads.map(|(id, _)| *id).collect()
    }

    /// The colours that the controller of this universe shows while the functions of its buttons run, as 0xRRGGBB
    /// and by channel.
    pub fn pad_colours(&self, universe: u16) -> BTreeMap<u32, u32> {
        let name = self.universes.get(&universe).and_then(|universe| universe.profile.as_ref());
        let Some(profile) = name.and_then(|name| self.profiles.get(name)) else {
            return BTreeMap::new();
        };
        let buttons = self.console.values().filter_map(|widget| match &widget.kind {
            WidgetKind::Button(button) => button.trigger.control.as_ref(),
            _ => None,
        });
        let here = buttons.filter(|control| control.universe == universe);
        here.filter_map(|control| {
            let value = Some(profile.feedback(control).on.value).filter(|value| *value > 0)?;
            let colour = match self.key_lights(universe, control.channel) {
                Some(lights) => {
                    // Values in between show the same as the next lower one.
                    let lower = lights.iter().filter(|light| light.value <= value);
                    let light = lower.max_by_key(|light| light.value);
                    light.or_else(|| lights.iter().min_by_key(|light| light.value))?.colour.0
                }
                None => profile.colours.get(&value)?.1,
            };
            Some((control.channel, colour))
        })
        .collect()
    }

    /// Changes a universe. The first change puts all others of the list in the show, too, so that
    /// there are as many as before.
    pub fn change_universe(&self, id: u16, change: impl FnOnce(&mut Universe)) -> Vec<Command> {
        let mut universe = self.universes.get(&id).cloned().unwrap_or_default();
        change(&mut universe);
        let missing = self.universe_range().filter(|other| *other != id);
        let missing = missing.filter(|other| !self.universes.contains_key(other));
        let missing = missing.map(|other| Command::PutUniverse(other, Universe::default()));
        missing.chain([Command::PutUniverse(id, universe)]).collect()
    }

    /// A new universe after the last one, with its number.
    pub fn add_universe(&self) -> Option<(u16, Vec<Command>)> {
        let id = self.universe_range().end;
        (id < u16::MAX).then(|| (id, self.change_universe(id, |_| {})))
    }

    /// Deletes the last universe. Nothing if it is the only one.
    pub fn delete_last_universe(&self) -> Option<Vec<Command>> {
        let last = self.universe_range().end - 1;
        if last == 0 {
            return None;
        }
        // The one before becomes the last, so it has to be in the show.
        let mut commands = self.change_universe(last - 1, |_| {});
        commands.retain(|command| match command {
            Command::PutUniverse(id, _) => *id != last && !self.universes.contains_key(id),
            _ => true,
        });
        if self.universes.contains_key(&last) {
            commands.push(Command::RemoveUniverse(last));
        }
        Some(commands)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Show, Universe};

    #[test]
    fn a_new_show_has_the_universes_of_qlc() {
        let mut show = Show::default();
        assert_eq!(show.universe_range(), 0..4);
        show.apply(&show.delete_last_universe().unwrap()).unwrap();
        assert_eq!(show.universe_range(), 0..3);
        let (id, commands) = show.add_universe().unwrap();
        show.apply(&commands).unwrap();
        assert_eq!((id, show.universe_range()), (3, 0..4));
        for _ in 0..3 {
            show.apply(&show.delete_last_universe().unwrap()).unwrap();
        }
        assert_eq!((show.universe_range(), show.delete_last_universe()), (0..1, None));
    }

    #[test]
    fn the_first_change_keeps_the_others_in_the_list() {
        let mut show = Show::default();
        show.apply(&show.change_universe(1, |universe| universe.name = "Bar".into())).unwrap();
        assert_eq!((show.universe_range(), &*show.universes[&1].name), (0..4, "Bar"));
        // A project can have a gap.
        let mut show = Show::default();
        show.universes.insert(2, Universe::default());
        show.apply(&show.delete_last_universe().unwrap()).unwrap();
        assert_eq!(show.universe_range(), 0..2);
    }
}
