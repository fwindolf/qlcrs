//! Points the heads of a scene somewhere.

use gpui_kit::*;
use qlcrs_core::{FixtureId, Head, Show};
use qlcrs_language::tr;

use super::channels::Channel;
use super::{Fader, SceneEditor};
use crate::icons::QlcIcon;
use crate::shared::parts::tool;
use crate::shared::position_dialog::{Moved, Start, Turned, degrees, try_positions};

/// The heads of a fixture that can turn.
pub(super) fn heads(show: &Show, id: FixtureId) -> Vec<Head> {
    let Some(fixture) = show.fixtures.get(&id) else { return Vec::new() };
    let Some(definition) = show.definitions.get(&fixture.def) else { return Vec::new() };
    let heads = (0..).map_while(|head| definition.head(&fixture.mode, head));
    heads.filter(|head| head.pan.or(head.tilt).is_some()).collect()
}

/// The coarse and the fine channel of pan and tilt.
fn axes(head: &Head) -> [(Option<u16>, Option<u16>); 2] {
    [(head.pan, head.pan_fine), (head.tilt, head.tilt_fine)]
}

/// The values that point all heads of these fixtures there, on the axes that are given.
pub(super) fn aimed(show: &Show, fixtures: &[FixtureId], at: Moved) -> Vec<(Channel, u8)> {
    let mut values = Vec::new();
    for &id in fixtures {
        for head in heads(show, id) {
            for ((coarse, fine), at) in axes(&head).into_iter().zip(at) {
                let (Some(coarse), Some(at)) = (coarse, at) else { continue };
                let [high, low] = at.to_be_bytes();
                values.push(((id, coarse), high));
                values.extend(fine.map(|fine| ((id, fine), low)));
            }
        }
    }
    values
}

/// Where the first head points that has each axis, and whether others point elsewhere.
pub(super) fn now(
    show: &Show,
    fixtures: &[FixtureId],
    value: impl Fn(Channel) -> u8,
) -> (Turned, [bool; 2]) {
    let all = fixtures.iter().flat_map(|&id| heads(show, id).into_iter().map(move |it| (id, it)));
    let all: Vec<_> = all.collect();
    let on = |axis: usize| {
        let mut places = all.iter().filter_map(|(id, head)| {
            let (coarse, fine) = axes(head)[axis];
            let low = fine.map_or(0, |fine| value((*id, fine)));
            Some(u16::from_be_bytes([value((*id, coarse?)), low]))
        });
        let first = places.next().unwrap_or_default();
        (first, places.any(|place| place != first))
    };
    let [pan, tilt] = [0, 1].map(on);
    ([pan.0, tilt.0], [pan.1, tilt.1])
}

impl SceneEditor {
    pub(super) fn turning(&self, cx: &App) -> Vec<FixtureId> {
        let mut fixtures = self.scope(cx);
        fixtures.retain(|id| !heads(self.show(cx), *id).is_empty());
        fixtures
    }

    pub(super) fn position_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_turn = !self.turning(cx).is_empty();
        let name = match (can_turn, self.tab(cx).is_some(), self.chosen(cx).is_empty()) {
            (false, ..) => tr!("Position: no fixture here has pan or tilt"),
            (true, true, _) => tr!("Position of this fixture"),
            (true, false, true) => tr!("Position of all fixtures"),
            (true, false, false) => tr!("Position of the selected fixtures"),
        };
        tool("position-tool", QlcIcon::XyPad, name, can_turn)
            .on_click(cx.listener(|this, _, window, cx| this.choose_position(window, cx)))
    }

    fn choose_position(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_control(cx);
        let fixtures = self.turning(cx);
        let Some(&first) = fixtures.first() else { return };
        let show = self.show(cx);
        let value = |channel| self.value_of(Fader::Channel(channel), cx);
        let (at, is_mixed) = now(show, &fixtures, value);
        let start = Start { at, is_mixed, degrees: degrees(show, first) };
        let title = tr!("Position of {fixtures}", fixtures = self.name_of_all(&fixtures, cx));
        let show =
            self.trying(tr!("Change the position"), cx, move |show, at| aimed(show, &fixtures, at));
        try_positions(title, start, window, cx, show);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use qlcrs_core::{
        ChannelDef, ChannelGroup, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode,
        Show,
    };

    use super::{aimed, now};

    #[test]
    fn a_position_goes_to_the_coarse_and_the_fine_channel() {
        let channel = |group, fine| ChannelDef { group, fine, ..ChannelDef::default() };
        let (pan, tilt) = (ChannelGroup::Pan, ChannelGroup::Tilt);
        let channels = vec![
            channel(ChannelGroup::Intensity, false),
            channel(pan, false),
            channel(pan, true),
            channel(tilt, false),
        ];
        let mode = FixtureMode {
            name: "All".into(),
            channels: (0..channels.len()).collect(),
            ..FixtureMode::default()
        };
        let def = FixtureDef { channels, modes: vec![mode], ..FixtureDef::default() };
        let fixture = Fixture {
            name: String::new(),
            def: DefKey::of(&def),
            mode: "All".into(),
            universe: 0,
            address: 0,
            merge: Default::default(),
            no_fade: Default::default(),
            modifiers: Default::default(),
        };
        let id = FixtureId(4);
        let mut show = Show::default();
        show.apply(&[Command::PutDefinition(def.into()), Command::PutFixture(id, fixture)])
            .unwrap();
        let values = aimed(&show, &[id], [Some(0x1234), Some(0x5678)]);
        assert_eq!(values, [((id, 1), 0x12), ((id, 2), 0x34), ((id, 3), 0x56)]);
        let values = BTreeMap::from_iter(values);
        let value = |channel| values[&channel];
        assert_eq!(now(&show, &[id], value), ([0x1234, 0x5600], [false; 2]));
        assert_eq!(aimed(&show, &[id], [None, Some(0x5678)]), [((id, 3), 0x56)]);
    }
}
