//! Writes the plan of the stage.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{FixtureId, Place, Show, StagePlan};

use super::merge::merge;
use super::{ENGINE, Element, Original, Part, Writer, update};
use crate::stage::VIEWS;

/// An order that QLC+ reads.
const MONITOR: &[&str] = &[
    "Font",
    "ChannelStyle",
    "ValueStyle",
    "ShowFixtureGroups",
    "Background",
    "BackgroundItem",
    "Grid",
    "Rendering",
    "ScaleLock",
    "StageItem",
    "FxItem",
    "LightEmitter",
    "MeshItem",
];

/// A fixture, its head and its copy.
pub(crate) type PlaceId = (FixtureId, u16, u16);

fn places(show: &Show) -> BTreeMap<PlaceId, &Place> {
    let places = show.places.iter();
    places
        .flat_map(|(&id, places)| places.iter().map(move |at| ((id, at.head, at.copy), at)))
        .collect()
}

pub(super) fn write_stage(engine: &mut Element, before: &Writer, after: &Writer) {
    let (old, new) = (before.show, after.show);
    if (&old.stage, &old.places) == (&new.stage, &new.places) {
        return;
    }
    let monitor = engine.child_or_new("Monitor", ENGINE);
    // QLC+ ignores the element without it.
    if monitor.attribute("DisplayMode").is_none() {
        monitor.set("DisplayMode", 0);
    }
    if old.stage != new.stage {
        let grid = monitor.child_or_new("Grid", MONITOR);
        merge(grid, &write_grid(&old.stage), &write_grid(&new.stage));
    }
    let (old, new) = (places(old), places(new));
    let id = |part| match part {
        Part::Place(id, head, copy) => Some((id, head, copy)),
        _ => None,
    };
    update(monitor, "FxItem", MONITOR, (&old, &new), id, |is_new, id, place| {
        let mut element = write_place(after.ids.fixture(id.0), place);
        if !is_new && old.get(&id) != new.get(&id) {
            // QLC+ would not look at the new ones if it stayed.
            element.set("Rotation", place.rotation[1]);
            // And it did not look at these before.
            for name in ["XRot", "YRot", "ZRot"] {
                element.set(name, 0);
            }
        }
        element
    });
}

fn write_grid(stage: &StagePlan) -> Element {
    let [width, height, depth] = stage.size;
    let mut grid = Element::new("Grid")
        .with("Width", width)
        .with("Height", height)
        .with("Depth", depth)
        .with("Units", u8::from(stage.is_in_feet));
    if let Some(view) = VIEWS.iter().position(|view| *view == stage.view).filter(|view| *view > 0) {
        grid.set("POV", view);
    }
    grid
}

fn write_place(id: u32, place: &Place) -> Element {
    let mut element = Element::new("FxItem").with("ID", id);
    if place.head > 0 {
        element.set("Head", place.head);
    }
    if place.copy > 0 {
        element.set("Linked", place.copy);
        if !place.name.is_empty() {
            element.set("Name", &place.name);
        }
    }
    for (name, is_set) in [
        ("Hidden", place.is_hidden),
        ("InvertedPan", place.is_pan_inverted),
        ("InvertedTilt", place.is_tilt_inverted),
        ("Locked", place.is_locked),
    ] {
        if is_set {
            element.set(name, "True");
        }
    }
    for (name, value) in ["XPos", "YPos", "ZPos"].into_iter().zip(place.position) {
        element.set(name, value);
    }
    for (name, value) in ["XRot", "YRot", "ZRot"].into_iter().zip(place.rotation) {
        if value != 0.0 {
            element.set(name, value);
        }
    }
    if let Some(colour) = place.gel {
        element.set("GelColor", format!("#{colour:06x}"));
    }
    if let Some(zoom) = place.zoom {
        element.set("FixedZoom", zoom);
    }
    element
}

impl Original {
    /// The places that QLC+ 4 wrote. It leaves out what its plan does not show, and only version 5
    /// and QLCrs write a third coordinate.
    pub(crate) fn places_from_qlc4(&self) -> BTreeSet<PlaceId> {
        let engine = self.file.child("Engine");
        let monitor = engine.and_then(|engine| engine.child("Monitor"));
        let places = monitor.into_iter().flat_map(|monitor| &monitor.children);
        let flat = places.filter(|place| place.attribute("ZPos").is_none());
        flat.filter_map(|place| match place.part {
            Some(Part::Place(id, head, copy)) => Some((id, head, copy)),
            _ => None,
        })
        .collect()
    }
}

/// What is not the same in `again`, the show as it is read from the file.
pub(super) fn differences(
    show: &Show,
    again: &Show,
    id_in_file: impl Fn(FixtureId) -> u32,
) -> Vec<String> {
    let mut names = Vec::new();
    if again.stage != show.stage {
        names.push("size of the stage".into());
    }
    let mut left: BTreeSet<_> = again.places.keys().collect();
    for (&id, places) in &show.places {
        let new = FixtureId(id_in_file(id));
        left.remove(&new);
        if again.places.get(&new) != Some(places) {
            let name = show.fixtures.get(&id).map_or("", |fixture| &fixture.name);
            names.push(format!("place of {name} on the stage"));
        }
    }
    if !left.is_empty() {
        names.push("fixtures that were not on the stage".into());
    }
    names
}
