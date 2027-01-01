use std::collections::BTreeMap;

use qlcrs_core::{FixtureId, Place, StagePlan, StageView};
use roxmltree::Node;

use crate::fixture::{finite, rgb};
use crate::project::{Import, Skipped};
use crate::write::Part;
use crate::xml::{decimal, elements, number};

/// The model whose lens counts when QLC+ aims a moving head.
pub(crate) const MOVING_HEAD: &str = "moving_head.dae";

pub(crate) const VIEWS: [StageView; 5] =
    [StageView::Flat, StageView::Top, StageView::Front, StageView::Right, StageView::Left];

/// Reads the plan of the stage. How the values of channels are shown is in the same element, and is
/// left out.
pub(crate) fn read_stage(import: &mut Import, node: Node, skip: &mut impl FnMut(String)) {
    let mut unknown = 0;
    let mut places: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    let mut is_left_out = false;
    for node in elements(node) {
        match node.tag_name().name() {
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
