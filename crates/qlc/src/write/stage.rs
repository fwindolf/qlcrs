//! Writes the plan of the stage.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use qlcrs_core::{Backdrop, FixtureId, FunctionId, Monitor, Place, Show, StagePlan};

use super::merge::merge;
use super::{ENGINE, Element, Original, Part, Writer, relocate, update};
use crate::stage::{MOVING_HEAD, VIEWS};
use crate::xml::number;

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
    if (&old.stage, &old.places, &old.monitor) == (&new.stage, &new.places, &new.monitor) {
        return;
    }
    let monitor = engine.child_or_new("Monitor", ENGINE);
    // QLC+ ignores the element without it.
    if monitor.attribute("DisplayMode").is_none() {
        monitor.set("DisplayMode", 0);
    }
    if old.monitor != new.monitor {
        write_monitor(monitor, before, after);
    }
    let grids = (write_grid(&old.stage), write_grid(&new.stage));
    if grids.0 != grids.1 {
        merge(monitor.child_or_new("Grid", MONITOR), &grids.0, &grids.1);
    }
    if old.stage.lens != new.stage.lens {
        write_lens(monitor, new.stage.lens);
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

fn write_monitor(element: &mut Element, before: &Writer, after: &Writer) {
    let (old, new) = (&before.show.monitor, &after.show.monitor);
    for (name, is_edited, value) in [
        ("DisplayMode", old.shows_stage != new.shows_stage, new.shows_stage),
        ("ShowLabels", old.shows_names != new.shows_names, new.shows_names),
    ] {
        if is_edited {
            element.set(name, u8::from(value));
        }
    }
    for (name, is_edited, value) in [
        ("ChannelStyle", old.counts_in_fixture != new.counts_in_fixture, new.counts_in_fixture),
        ("ValueStyle", old.is_in_percent != new.is_in_percent, new.is_in_percent),
    ] {
        if is_edited {
            element.child_or_new(name, MONITOR).text = u8::from(value).to_string();
        }
    }
    if old.font != new.font {
        element.children.retain(|child| child.name != "Font");
        if let Some(font) = &new.font {
            element.child_or_new("Font", MONITOR).text.clone_from(font);
        }
    }
    if old.backdrop != new.backdrop {
        // The show does not have the pictures of functions that QLCrs cannot read.
        let is_known = |item: &Element| {
            let id = item.attribute("ID").map(|id| FunctionId(number(id)));
            id.is_some_and(|id| before.show.functions.contains_key(&id))
        };
        let is_common = matches!(new.backdrop, Backdrop::Picture(_));
        element.children.retain(|child| match child.name.as_str() {
            "Background" => false,
            "BackgroundItem" => !is_common && !is_known(child),
            _ => true,
        });
        for picture in write_backdrop(after) {
            let at = element.place_for(&picture.name, MONITOR);
            element.children.insert(at, picture);
        }
    }
}

fn write_backdrop(writer: &Writer) -> Vec<Element> {
    match &writer.show.monitor.backdrop {
        Backdrop::None => Vec::new(),
        Backdrop::Picture(picture) => vec![Element::new("Background").containing(picture)],
        Backdrop::OfFunctions(pictures) => {
            let item = |(id, picture): (&FunctionId, _)| {
                let item = Element::new("BackgroundItem").with("ID", writer.ids.function(*id));
                item.containing(picture)
            };
            pictures.iter().map(item).collect()
        }
    }
}

fn write_lens(monitor: &mut Element, lens: Option<[f32; 3]>) {
    monitor.children.retain(|child| {
        child.name != "LightEmitter"
            || child.attribute("Res") != Some(MOVING_HEAD)
            || child.attribute("Head").is_some_and(|head| number(head) != 0)
    });
    if let Some([x, y, z]) = lens {
        let lens = Element::new("LightEmitter").with("Res", MOVING_HEAD);
        let at = monitor.place_for("LightEmitter", MONITOR);
        monitor.children.insert(at, lens.with("XPos", x).with("YPos", y).with("ZPos", z));
    }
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

/// What is not the same in the show as it is read from the file.
pub(super) fn differences(wanted: &Writer, found: &Writer, folder: Option<&Path>) -> Vec<String> {
    let (show, again) = (wanted.show, found.show);
    let mut names = Vec::new();
    if again.stage != show.stage {
        names.push("size of the stage".into());
    }
    let without_pictures =
        |show: &Show| Monitor { backdrop: Backdrop::None, ..show.monitor.clone() };
    if without_pictures(again) != without_pictures(show) {
        names.push("settings of the monitor".into());
    }
    let mut pictures = write_backdrop(wanted);
    if let Some(folder) = folder {
        pictures.iter_mut().for_each(|picture| relocate(picture, folder));
    }
    if write_backdrop(found) != pictures {
        names.push("pictures behind the stage".into());
    }
    let mut left: BTreeSet<_> = again.places.keys().collect();
    for (&id, places) in &show.places {
        let new = FixtureId(wanted.ids.fixture(id));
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
