//! The fixtures on the stage and their places, which both views of it change.

use std::collections::BTreeSet;

use gpui_kit::{App, Entity, Window};
use qlcrs_core::{Command, FixtureId, Place, Show, StagePlan};
use qlcrs_language::{count, tr};

use super::lamp::Lamp;
use super::plan;
use crate::session::Session;
use crate::shared::fixture_picker::pick_fixtures;

/// A change of several places, which is one step for undo.
pub type Places<'a> = &'a mut dyn FnMut(&StagePlan, FixtureId, &mut Place);

/// The place of the fixture itself, and not of a copy or a single head. Only this one is drawn, as in QLC+ 4.
fn own_place(place: &Place) -> bool {
    place.head == 0 && place.copy == 0
}

pub fn place_of(show: &Show, id: FixtureId) -> Option<&Place> {
    show.places.get(&id)?.iter().find(|place| own_place(place))
}

/// "Spot 1", or how many there are.
pub fn named_all(show: &Show, ids: &BTreeSet<FixtureId>) -> String {
    match ids.first().filter(|_| ids.len() == 1).and_then(|id| show.fixtures.get(id)) {
        Some(fixture) => fixture.name.clone(),
        None => count!(ids.len(), "{count} fixture", "{count} fixtures"),
    }
}

/// `what` becomes the name for undo, together with the fixtures.
pub fn change_places(
    session: &Entity<Session>,
    what: &str,
    ids: &BTreeSet<FixtureId>,
    cx: &mut App,
    change: Places,
) {
    session.update(cx, |session, cx| {
        let show = session.ahead();
        let mut commands = Vec::new();
        for &id in ids {
            let Some(mut places) = show.places.get(&id).cloned() else { continue };
            let Some(place) = places.iter_mut().find(|place| own_place(place)) else { continue };
            change(&show.stage, id, place);
            commands.push(Command::PutPlaces(id, places));
        }
        if !commands.is_empty() {
            session.edit(tr!("{what} {name}", what, name = named_all(&show, ids)), commands, cx);
        }
    });
}

/// Asks which fixtures to put on the stage.
pub fn add(session: Entity<Session>, window: &mut Window, cx: &mut App) {
    let show = session.read(cx).ahead();
    let without = show.places.keys().copied().collect();
    let session = session.downgrade();
    pick_fixtures(show, without, window, cx, move |chosen, cx| {
        // The window may be closed by now.
        _ = session.update(cx, |session, cx| put(session, &chosen, cx));
    });
}

/// In QLC+ all of them land on the same spot, where one hides the others.
fn put(session: &mut Session, chosen: &[FixtureId], cx: &mut gpui_kit::Context<Session>) {
    let show = session.ahead();
    let size = |id| {
        let lamp = Lamp::new(&show, show.fixtures.get(&id)?);
        Some(plan::seen_size(&show.stage, lamp.size))
    };
    let areas = show
        .places
        .keys()
        .filter_map(|id| Some((plan::spot(&show.stage, place_of(&show, *id)?), size(*id)?)));
    let mut taken: Vec<plan::Area> = areas.collect();
    let stage = plan::size(&show.stage);
    let mut commands = Vec::new();
    for &id in chosen.iter().filter(|id| !show.places.contains_key(id)) {
        let Some(size) = size(id) else { continue };
        let spot = plan::free_spot(&taken, size, stage);
        taken.push((spot, size));
        let mut place = Place::default();
        plan::put(&show.stage, &mut place, spot);
        commands.push(Command::PutPlaces(id, vec![place]));
    }
    session.edit(tr!("Add fixtures to the stage").into(), commands, cx);
}

pub fn remove(session: &Entity<Session>, ids: &BTreeSet<FixtureId>, cx: &mut App) {
    if ids.is_empty() {
        return;
    }
    session.update(cx, |session, cx| {
        let fixtures = named_all(&session.ahead(), ids);
        let commands = ids.iter().map(|id| Command::PutPlaces(*id, Vec::new())).collect();
        session.edit(tr!("Take {fixtures} off the stage", fixtures), commands, cx);
    });
}
