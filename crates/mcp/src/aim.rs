//! Turns moving heads towards something in the room.

use std::collections::BTreeSet;

use qlcrs_core::{Command, FixtureId, FunctionKind, Meanings, Part, Scene, Show};
use qlcrs_stage::{Vector, aim};
use serde::Deserialize;

use crate::draft::Draft;
use crate::meaning::lamps;
use crate::names::Kind;
use crate::scan::Target;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimStep {
    lamps: Vec<String>,
    at: Target,
    scene: String,
}

/// Returns what the agent should know about it.
pub fn aim_at(draft: &mut Draft, step: &AimStep) -> Result<Vec<String>, String> {
    let part = draft.find(&step.scene, &[Kind::Function])?;
    let Part::Function(id) = part else { unreachable!("only functions were looked for") };
    let mut function = draft.show.functions[&id].clone();
    let FunctionKind::Scene(scene) = &mut function.kind else {
        return Err(format!("{} is no scene.", draft.label(&part)));
    };
    let target = step.at.place(&draft.show)?;
    let meanings = Meanings::of(&draft.show);
    let mut all = BTreeSet::new();
    for name in &step.lamps {
        all.extend(lamps(draft, &meanings, name)?);
    }
    let (mut notes, mut is_any) = (Vec::new(), false);
    for lamp in all {
        let missing = aim_lamp(&draft.show, scene, lamp, target);
        is_any |= missing.is_ok();
        if let Some(what) = missing.unwrap_or_else(Some) {
            notes.push(format!("{} {what}", draft.label(&Part::Fixture(lamp))));
        }
    }
    if !is_any {
        return Err(match notes.is_empty() {
            true => "`lamps` names nothing.".into(),
            false => notes.join(" "),
        });
    }
    draft.run(vec![Command::PutFunction(id, function)])?;
    Ok(notes)
}

/// Puts the values for pan and tilt of its heads into the scene. Gives what is missing, if anything is.
fn aim_lamp(
    show: &Show,
    scene: &mut Scene,
    lamp: FixtureId,
    target: Vector,
) -> Result<Option<&'static str>, &'static str> {
    let fixture = &show.fixtures[&lamp];
    let heads = (0..show.head_count(fixture)).filter_map(|number| {
        let head = show.definitions.get(&fixture.def)?.head(&fixture.mode, number)?;
        (head.pan.is_some() || head.tilt.is_some()).then_some((number, head))
    });
    let heads: Vec<_> = heads.collect();
    if heads.is_empty() {
        return Err("has no pan or tilt.");
    }
    if !show.places.get(&lamp).is_some_and(|places| places.iter().any(|place| place.is_own())) {
        return Err("has no place on the stage.");
    }
    let old = scene.values.get(&lamp).cloned().unwrap_or_default();
    let mut new = old.clone();
    let (mut done, mut is_far) = (BTreeSet::new(), false);
    for (number, head) in heads {
        // Heads that turn together are one.
        if [head.pan, head.tilt].into_iter().flatten().all(|channel| done.contains(&channel)) {
            continue;
        }
        // Without a value, a head can come from anywhere, so the middle of its range is best.
        let now = |coarse: Option<u16>, fine: Option<u16>| {
            let value = |channel: Option<u16>| channel.and_then(|it| old.get(&it)).copied();
            let fine = value(fine).unwrap_or(0);
            value(coarse).map_or(0.5, |it| f32::from(u16::from_be_bytes([it, fine])) / 65536.0)
        };
        let now = [now(head.pan, head.pan_fine), now(head.tilt, head.tilt_fine)];
        let Some([pan, tilt]) = aim(show, lamp, number, now, target) else {
            is_far = true;
            continue;
        };
        let axes = [(pan, head.pan, head.pan_fine), (tilt, head.tilt, head.tilt_fine)];
        for (part, coarse, fine) in axes {
            let Some(coarse) = coarse else { continue };
            let [high, low] = match fine {
                Some(_) => ((part * 65536.0).round() as u16).to_be_bytes(),
                None => [(part * 256.0).round() as u8, 0],
            };
            new.insert(coarse, high);
            new.extend(fine.map(|fine| (fine, low)));
            done.insert(coarse);
        }
    }
    if done.is_empty() {
        return Err("cannot turn there.");
    }
    scene.values.insert(lamp, new);
    Ok(is_far.then_some("cannot turn all of its heads there."))
}
