//! What functions and widgets mean, and what the agent does with that.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Aspect, FixtureId, Likeness, Meaning, Meanings, Part, Show, Swap};
use serde_json::{Value, json};

use crate::draft::Draft;
use crate::names::{Kind, Label, find};

/// `None` for what has nothing to do with lamps.
fn of<'a>(meanings: &'a Meanings, part: &Part) -> Option<&'a Meaning> {
    let meaning = match part {
        Part::Function(id) => meanings.function(*id),
        Part::Widget(id) => meanings.widget(*id),
        _ => None,
    };
    meaning.filter(|meaning| !meaning.lamps.is_empty())
}

pub fn does(show: &Show, meanings: &Meanings, part: &Part) -> Option<Value> {
    let Meaning { lamps, aspects, colours } = of(meanings, part)?;
    let lamps = lamps.iter().map(|id| Label(show, &Part::Fixture(*id)).to_string());
    let aspects = aspects.iter().map(|aspect| match aspect {
        Aspect::Dimmer => "dimmer",
        Aspect::Colour => "colour",
        Aspect::Position => "position",
        Aspect::Movement => "movement",
        Aspect::Beam => "beam",
    });
    let mut does = json!({ "lamps": Vec::from_iter(lamps), "sets": Vec::from_iter(aspects) });
    if !colours.is_empty() {
        does["colours"] = colours.iter().map(|colour| format!("#{colour:06x}")).collect();
    }
    Some(does)
}

/// The widgets that are like this one, without itself, and what is the same.
pub fn like(show: &Show, text: &str) -> Result<BTreeMap<Part, Vec<&'static str>>, String> {
    let part = find(show, &BTreeSet::new(), text, &[Kind::Widget])?;
    let Part::Widget(id) = part else { unreachable!("only widgets were looked for") };
    let mut found = BTreeMap::<_, Vec<_>>::new();
    for (likeness, widgets) in Meanings::of(show).like(show, id) {
        let why = match likeness {
            Likeness::Lamps => "lamps",
            Likeness::LampType => "lamp_type",
            Likeness::Colour => "colour",
        };
        for other in widgets.into_iter().filter(|other| *other != id) {
            found.entry(Part::Widget(other)).or_default().push(why);
        }
    }
    Ok(found)
}

/// The lamps that an item stands for.
fn lamps(draft: &Draft, meanings: &Meanings, text: &str) -> Result<BTreeSet<FixtureId>, String> {
    let kinds = [Kind::Fixture, Kind::Group, Kind::Function, Kind::Widget];
    let part = draft.find(text, &kinds)?;
    let lamps = match &part {
        Part::Fixture(id) => [*id].into(),
        Part::Group(id) => draft.show.groups[id].heads.iter().map(|head| head.fixture).collect(),
        part => of(meanings, part).map(|it| it.lamps.clone()).unwrap_or_default(),
    };
    match lamps.is_empty() {
        true => Err(format!("{} has no lamps.", draft.label(&part))),
        false => Ok(lamps),
    }
}

/// Exchanges what two sets of lamps have on the console.
pub fn swap_lamps(draft: &mut Draft, [one, other]: &[String; 2]) -> Result<Vec<String>, String> {
    let meanings = Meanings::of(&draft.show);
    let [one, other] = [lamps(draft, &meanings, one)?, lamps(draft, &meanings, other)?];
    if !one.is_disjoint(&other) {
        return Err("A lamp cannot change places with itself: both have some of the same.".into());
    }
    let swap = Swap::between(&draft.show, &meanings, &one, &other);
    if swap.pairs.is_empty() {
        return Err("No widgets of these lamps are at places that look alike. `get` tells in \
                    `does` which lamps a widget is for."
            .into());
    }
    run(draft, &swap)
}

/// Exchanges what two blocks of widgets have, place for place.
pub fn swap_places(draft: &mut Draft, both: &[Vec<String>; 2]) -> Result<Vec<String>, String> {
    let mut blocks = [BTreeSet::new(), BTreeSet::new()];
    for (block, names) in blocks.iter_mut().zip(both) {
        for name in names {
            let part = draft.find(name, &[Kind::Widget])?;
            let Part::Widget(id) = part else { unreachable!("only widgets were looked for") };
            block.insert(id);
        }
    }
    let [one, other] = &blocks;
    let swap = Swap::blocks(&draft.show, one, other)
        .ok_or("A widget cannot change places with itself: it is in both blocks.")?;
    if swap.pairs.is_empty() {
        return Err(
            "No widgets of the two blocks are of the same kind and at the same place, seen \
                    from the top left of each block."
                .into(),
        );
    }
    run(draft, &swap)
}

/// Tells which widgets have no partner.
fn run(draft: &mut Draft, swap: &Swap) -> Result<Vec<String>, String> {
    let commands = swap.commands(&draft.show);
    let alone = swap.alone.iter().map(|id| {
        format!("{} has no partner and stays as it is.", draft.label(&Part::Widget(*id)))
    });
    let notes = alone.collect();
    draft.run(commands)?;
    Ok(notes)
}
