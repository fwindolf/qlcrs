use std::collections::BTreeMap;

use qlcrs_core::{Backdrop, FixtureId, FunctionId, Place, StagePlan, StageView};
use roxmltree::Node;

use crate::fixture::{finite, rgb};
use crate::project::{Import, Skipped};
use crate::write::Part;
use crate::xml::{decimal, elements, number};

/// The model whose lens counts when QLC+ aims a moving head.
pub(crate) const MOVING_HEAD: &str = "moving_head.dae";

pub(crate) const VIEWS: [StageView; 5] =
    [StageView::Flat, StageView::Top, StageView::Front, StageView::Right, StageView::Left];

/// Reads the plan of the stage, and how it and the values of channels are shown.
pub(crate) fn read_stage(import: &mut Import, node: Node, skip: &mut impl FnMut(String)) {
    let mut unknown = 0;
    let mut places: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    let mut is_left_out = false;
    let monitor = &mut import.show.monitor;
    monitor.shows_stage = node.attribute("DisplayMode").is_some_and(|mode| number(mode) == 1);
    monitor.shows_names = node.attribute("ShowLabels") == Some("1");
    let mut pictures = BTreeMap::new();
    for node in elements(node) {
        let text = node.text().unwrap_or_default().trim();
        let monitor = &mut import.show.monitor;
        match node.tag_name().name() {
            "Font" => monitor.font = (!text.is_empty()).then(|| text.into()),
            "ChannelStyle" => monitor.counts_in_fixture = number(text) == 1,
            "ValueStyle" => monitor.is_in_percent = number(text) == 1,
            "Background" if !text.is_empty() => monitor.backdrop = Backdrop::Picture(text.into()),
            "Background" => {}
            "BackgroundItem" => {
                let id = node.attribute("ID").map(|id| FunctionId(number(id)));
                pictures.extend(id.filter(|_| !text.is_empty()).map(|id| (id, text.to_owned())));
            }
            "Grid" => {
                let lens = import.show.stage.lens;
                import.show.stage = StagePlan { lens, ..read_grid(node) };
            }
            "LightEmitter" if is_lens(node) => {
                let at = |name| finite(node.attribute(name).map_or(0.0, decimal) as f32);
                import.show.stage.lens = Some(["XPos", "YPos", "ZPos"].map(at));
            }
            "FxItem" => {
                let Some(id) = node.attribute("ID").map(|id| FixtureId(number(id))) else {
                    continue;
                };
                if !import.show.fixtures.contains_key(&id) {
                    unknown += 1;
                    continue;
                }
                let place = read_place(node);
                let part = Part::Place(id, place.head, place.copy);
                import.parts.insert(node.id(), part);
                // The last one counts.
                places.entry(id).or_default().insert((place.head, place.copy), place);
            }
            _ => is_left_out = true,
        }
    }
    // QLC+ forgets these when it saves a file that has both.
    if import.show.monitor.backdrop == Backdrop::None && !pictures.is_empty() {
        import.show.monitor.backdrop = Backdrop::OfFunctions(pictures);
    }
    for (id, mut places) in places {
        // QLC+ shows the fixture itself whenever it shows one of its heads.
        places.entry((0, 0)).or_default();
        import.show.places.insert(id, places.into_values().collect());
    }
    if is_left_out {
        skip("Monitor".into());
    }
    if unknown > 0 {
        import.skipped.push(Skipped::Places { count: unknown });
    }
}

/// To be called once the show has its functions.
pub(crate) fn drop_unknown_functions(import: &mut Import) {
    let show = &mut import.show;
    let Backdrop::OfFunctions(pictures) = &mut show.monitor.backdrop else { return };
    let before = pictures.len();
    pictures.retain(|id, _| show.functions.contains_key(id));
    let count = before - pictures.len();
    if pictures.is_empty() {
        show.monitor.backdrop = Backdrop::None;
    }
    if count > 0 {
        import.skipped.push(Skipped::Pictures { count });
    }
}

fn is_lens(node: Node) -> bool {
    node.attribute("Res") == Some(MOVING_HEAD)
        && node.attribute("Head").is_none_or(|head| number(head) == 0)
}

fn read_grid(node: Node) -> StagePlan {
    let whole = |name| node.attribute(name).map(number);
    let [width, height, _] = StagePlan::default().size;
    let height = whole("Height").unwrap_or(height);
    StagePlan {
        // Older files have no depth.
        size: [whole("Width").unwrap_or(width), height, whole("Depth").unwrap_or(height)]
            .map(|size| size.clamp(1, StagePlan::LARGEST)),
        is_in_feet: whole("Units") == Some(1),
        view: whole("POV")
            .and_then(|view| VIEWS.get(view as usize).copied())
            .unwrap_or(StageView::Flat),
        lens: None,
    }
}

fn read_place(node: Node) -> Place {
    let whole = |name| node.attribute(name).map_or(0, number) as u16;
    let decimal =
        |name: &'static str| node.attribute(name).map(|value| finite(decimal(value) as f32));
    let three = |names: [&'static str; 3]| names.map(|name| decimal(name).unwrap_or(0.0));
    let is_set = |name| node.has_attribute(name);
    let copy = whole("Linked");
    Place {
        head: whole("Head"),
        copy,
        name: node.attribute("Name").filter(|_| copy > 0).unwrap_or_default().into(),
        position: three(["XPos", "YPos", "ZPos"]),
        // Older files have only one, and then QLC+ does not look at the others.
        rotation: match decimal("Rotation") {
            Some(rotation) => [0.0, rotation, 0.0],
            None => three(["XRot", "YRot", "ZRot"]),
        },
        gel: node.attribute("GelColor").and_then(rgb),
        zoom: Some(whole("FixedZoom")).filter(|zoom| *zoom > 0),
        // Whatever the value is.
        is_hidden: is_set("Hidden"),
        is_pan_inverted: is_set("InvertedPan"),
        is_tilt_inverted: is_set("InvertedTilt"),
        is_locked: is_set("Locked"),
    }
}
