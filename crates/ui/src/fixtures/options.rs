//! How channels fade and mix, while the window for it is open. Nothing is an edit until "OK".

use std::collections::BTreeMap;
use std::sync::Arc;

use qlcrs_core::{ChannelDef, Command, FixtureId, Merge, Modifier, Show};

/// A channel of a fixture, as its position there.
pub type Channel = (FixtureId, u16);

/// Only what the user changed, so that edits of others in the meantime stay.
#[derive(Default)]
pub struct Changes {
    fades: BTreeMap<Channel, bool>,
    merges: BTreeMap<Channel, Merge>,
    /// The names of curves.
    curves: BTreeMap<Channel, Option<String>>,
    /// The curves with these names. There is one version of each, as in the show.
    modifiers: BTreeMap<String, Arc<Modifier>>,
}

fn def_of(show: &Show, (id, channel): Channel) -> Option<&ChannelDef> {
    show.channels(show.fixtures.get(&id)?)?.get(usize::from(channel)).copied()
}

impl Changes {
    pub fn can_fade(&self, show: &Show, channel: Channel) -> bool {
        let saved = || {
            let fixture = show.fixtures.get(&channel.0);
            fixture.is_some_and(|fixture| !fixture.no_fade.contains(&channel.1))
        };
        self.fades.get(&channel).copied().unwrap_or_else(saved)
    }

    /// `None` if there is no such channel.
    pub fn merge(&self, show: &Show, channel: Channel) -> Option<Merge> {
        let natural = def_of(show, channel)?.default_merge();
        let saved = show.fixtures.get(&channel.0)?.merge.get(&channel.1);
        Some(self.merges.get(&channel).or(saved).copied().unwrap_or(natural))
    }

    pub fn set_fade(&mut self, channels: &[Channel], can_fade: bool) {
        self.fades.extend(channels.iter().map(|&channel| (channel, can_fade)));
    }

    pub fn set_merge(&mut self, channels: &[Channel], merge: Merge) {
        self.merges.extend(channels.iter().map(|&channel| (channel, merge)));
    }

    /// The curve that changes what the channel sends.
    pub fn curve(&self, show: &Show, channel: Channel) -> Option<Arc<Modifier>> {
        let saved = || show.fixtures.get(&channel.0)?.modifiers.get(&channel.1);
        let name = self.curves.get(&channel).map_or_else(saved, Option::as_ref)?;
        self.modifiers.get(name).or_else(|| show.modifiers.get(name)).cloned()
    }

    pub fn set_curve(&mut self, channels: &[Channel], curve: Option<Arc<Modifier>>) {
        let name = curve.as_ref().map(|curve| curve.name.clone());
        self.curves.extend(channels.iter().map(|&channel| (channel, name.clone())));
        self.modifiers.extend(curve.map(|curve| (curve.name.clone(), curve)));
    }

    /// The curve was saved. Whoever chose it before gets it as it is now.
    pub fn update_curve(&mut self, curve: Arc<Modifier>) {
        if let Some(known) = self.modifiers.get_mut(&curve.name) {
            *known = curve;
        }
    }

    pub fn commands(&self, show: &Show) -> Vec<Command> {
        let mut fixtures = BTreeMap::new();
        let known = |id: &FixtureId| show.fixtures.get(id).cloned();
        for (&(id, channel), &can_fade) in &self.fades {
            let Some(before) = known(&id) else { continue };
            let fixture = fixtures.entry(id).or_insert(before);
            match can_fade {
                true => fixture.no_fade.remove(&channel),
                false => fixture.no_fade.insert(channel),
            };
        }
        for (&(id, channel), &merge) in &self.merges {
            let (Some(before), Some(def)) = (known(&id), def_of(show, (id, channel))) else {
                continue;
            };
            let fixture = fixtures.entry(id).or_insert(before);
            // As in QLC+, only what a channel does not do by itself is kept.
            match merge == def.default_merge() {
                true => fixture.merge.remove(&channel),
                false => fixture.merge.insert(channel, merge),
            };
        }
        let mut modifiers = BTreeMap::new();
        for (&(id, channel), curve) in &self.curves {
            let Some(before) = known(&id).filter(|_| def_of(show, (id, channel)).is_some()) else {
                continue;
            };
            let fixture = fixtures.entry(id).or_insert(before);
            match curve {
                None => drop(fixture.modifiers.remove(&channel)),
                Some(name) => {
                    fixture.modifiers.insert(channel, name.clone());
                    let curve = self.modifiers.get(name);
                    if let Some(curve) =
                        curve.filter(|&curve| show.modifiers.get(name) != Some(curve))
                    {
                        modifiers.insert(name, Command::PutModifier(curve.clone()));
                    }
                }
            }
        }
        let fixtures = fixtures
            .into_iter()
            .filter(|(id, fixture)| show.fixtures.get(id) != Some(fixture))
            .map(|(id, fixture)| Command::PutFixture(id, fixture));
        // A fixture can only use a curve that is there.
        modifiers.into_values().chain(fixtures).collect()
    }
}

/// The same channel on all fixtures of this type, wherever their mode has it.
pub fn on_same_type(show: &Show, (id, channel): Channel) -> Vec<Channel> {
    let place = || {
        let fixture = show.fixtures.get(&id)?;
        let def = show.definitions.get(&fixture.def)?;
        let index = *def.mode(&fixture.mode)?.channels.get(usize::from(channel))?;
        Some((&fixture.def, def, index))
    };
    let Some((key, def, index)) = place() else { return vec![(id, channel)] };
    let same = show.fixtures.iter().filter(|(_, fixture)| fixture.def == *key);
    same.filter_map(|(&id, fixture)| {
        let channels = &def.mode(&fixture.mode)?.channels;
        Some((id, channels.iter().position(|&other| other == index)? as u16))
    })
    .collect()
}

/// The same on fixtures in the same mode only.
pub fn on_same_mode(show: &Show, channel: Channel) -> Vec<Channel> {
    let mode = |id| show.fixtures.get(&id).map(|fixture| &fixture.mode);
    let mut channels = on_same_type(show, channel);
    channels.retain(|&(id, _)| mode(id) == mode(channel.0));
    channels
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{ChannelGroup, DefKey, Fixture, FixtureDef, FixtureMode};

    use super::*;

    /// Two modes that have the channels in another order.
    fn show() -> Show {
        let channel =
            |name: &str, group| ChannelDef { name: name.into(), group, ..ChannelDef::default() };
        let mode = |name: &str, channels| FixtureMode {
            name: name.into(),
            channels,
            ..FixtureMode::default()
        };
        let def = FixtureDef {
            manufacturer: "Test".into(),
            model: "Spot".into(),
            kind: "Moving Head".into(),
            author: String::new(),
            channels: vec![
                channel("Dimmer", ChannelGroup::Intensity),
                channel("Pan", ChannelGroup::Pan),
            ],
            modes: vec![mode("Short", vec![0]), mode("Long", vec![1, 0])],
            physical: Default::default(),
        };
        let mut show = Show::default();
        for (id, mode) in [(1, "Short"), (2, "Long"), (3, "Long")] {
            let fixture = Fixture {
                name: format!("Spot {id}"),
                def: DefKey::of(&def),
                mode: mode.into(),
                universe: 0,
                address: id as u16 * 10,
                merge: Default::default(),
                no_fade: Default::default(),
                modifiers: Default::default(),
            };
            show.fixtures.insert(FixtureId(id), fixture);
        }
        show.definitions.insert(DefKey::of(&def), Arc::new(def));
        show
    }

    const DIMMER: Channel = (FixtureId(1), 0);
    const PAN: Channel = (FixtureId(2), 0);

    #[test]
    fn the_same_channel_is_found_in_every_mode() {
        let show = show();
        assert_eq!(on_same_type(&show, DIMMER), [DIMMER, (FixtureId(2), 1), (FixtureId(3), 1)]);
        assert_eq!(on_same_type(&show, PAN), [PAN, (FixtureId(3), 0)]);
    }

    #[test]
    fn only_what_differs_from_the_usual_is_kept() {
        let mut show = show();
        let mut changes = Changes::default();
        assert!(changes.can_fade(&show, PAN));
        assert_eq!(changes.merge(&show, PAN), Some(Merge::Ltp));
        assert_eq!(changes.merge(&show, (FixtureId(2), 2)), None);
        changes.set_fade(&[PAN], false);
        changes.set_merge(&[PAN, DIMMER], Merge::Htp);
        let commands = changes.commands(&show);
        assert_eq!(commands.len(), 1, "the dimmer is HTP anyway: {commands:?}");
        show.apply(&commands).unwrap();
        let fixture = &show.fixtures[&PAN.0];
        assert_eq!((fixture.no_fade.len(), fixture.merge[&0]), (1, Merge::Htp));
        assert_eq!(changes.commands(&show), []);

        let mut back = Changes::default();
        assert!(!back.can_fade(&show, PAN));
        back.set_fade(&[PAN], true);
        back.set_merge(&[PAN], Merge::Ltp);
        show.apply(&back.commands(&show)).unwrap();
        let fixture = &show.fixtures[&PAN.0];
        assert!(fixture.no_fade.is_empty() && fixture.merge.is_empty());
    }

    #[test]
    fn a_curve_comes_into_the_show_with_the_first_channel_that_has_it() {
        let mut show = show();
        let curve = Arc::new(Modifier { name: "Half".into(), points: vec![(0, 0), (255, 127)] });
        let mut changes = Changes::default();
        changes.set_curve(&[DIMMER, PAN], Some(curve.clone()));
        assert_eq!(changes.curve(&show, PAN), Some(curve.clone()));
        let commands = changes.commands(&show);
        assert_eq!(commands.len(), 3, "{commands:?}");
        show.apply(&commands).unwrap();
        assert_eq!(show.fixtures[&DIMMER.0].modifiers[&0], "Half");
        assert_eq!(changes.commands(&show), []);

        let mut back = Changes::default();
        assert_eq!(back.curve(&show, DIMMER), Some(curve));
        back.set_curve(&[DIMMER], None);
        show.apply(&back.commands(&show)).unwrap();
        assert!(show.fixtures[&DIMMER.0].modifiers.is_empty());
        assert_eq!(show.fixtures[&PAN.0].modifiers.len(), 1);
    }

    #[test]
    fn all_channels_get_the_latest_version_of_a_curve() {
        let curve =
            |end| Arc::new(Modifier { name: "Mine".into(), points: vec![(0, 0), (255, end)] });
        for is_chosen in [true, false] {
            let mut show = show();
            let mut changes = Changes::default();
            changes.set_curve(&[PAN], Some(curve(100)));
            // Saved again for another channel, which then may keep another one.
            match is_chosen {
                true => changes.set_curve(&[DIMMER], Some(curve(200))),
                false => changes.update_curve(curve(200)),
            }
            assert_eq!(changes.curve(&show, PAN), Some(curve(200)));
            show.apply(&changes.commands(&show)).unwrap();
            assert_eq!(show.modifiers["Mine"], curve(200));
        }
    }
}
