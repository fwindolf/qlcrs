//! What functions and widgets mean, and what the agent does with that.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Aspect, FixtureId, Join, Likeness, Meaning, Meanings, Part, Show, Swap};
use serde::Deserialize;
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
pub fn lamps(
    draft: &Draft,
    meanings: &Meanings,
    text: &str,
) -> Result<BTreeSet<FixtureId>, String> {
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
    let alone = swap.alone.iter().flatten().map(|id| {
        format!("{} has no partner and stays as it is.", draft.label(&Part::Widget(*id)))
    });
    let notes = alone.collect();
    draft.run(commands)?;
    Ok(notes)
}

/// Lets a lamp do what its neighbours do.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinStep {
    lamp: String,
    /// Without any, all of the same type and mode.
    #[serde(default)]
    like: Vec<String>,
    /// For each question, by its number in the notes, the lamp to follow.
    #[serde(default)]
    follow: BTreeMap<usize, String>,
}

fn fixture(draft: &Draft, name: &str) -> Result<FixtureId, String> {
    match draft.find(name, &[Kind::Fixture])? {
        Part::Fixture(id) => Ok(id),
        _ => unreachable!("only fixtures were looked for"),
    }
}

pub fn join(draft: &mut Draft, step: &JoinStep) -> Result<Vec<String>, String> {
    let lamp = fixture(draft, &step.lamp)?;
    let same = Join::neighbours(&draft.show, lamp);
    let mut like = BTreeSet::new();
    for name in &step.like {
        let other = fixture(draft, name)?;
        if !same.contains(&other) {
            let [other, lamp] = [other, lamp].map(|id| draft.label(&Part::Fixture(id)));
            return Err(format!("{other} is not another lamp with the type and mode of {lamp}."));
        }
        like.insert(other);
    }
    if like.is_empty() {
        like = same;
    }
    if like.is_empty() {
        return Err("No other lamp has the same type and mode.".into());
    }
    let join = Join::of(&draft.show, lamp, &like);
    let mut follow = BTreeMap::new();
    for (number, name) in &step.follow {
        let other = fixture(draft, name)?;
        let at = number.checked_sub(1).filter(|at| *at < join.questions.len());
        let at = at.ok_or(format!("There is no question {number}."))?;
        if !like.contains(&other) {
            return Err(format!("{name} is none of the lamps that question {number} is about."));
        }
        follow.insert(at, other);
    }
    let names = |parts: &[Part]| {
        const MOST: usize = 5;
        let some: Vec<_> = parts.iter().take(MOST).map(|part| draft.label(part)).collect();
        let more = match parts.len().saturating_sub(MOST) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{}{more}", some.join(", "))
    };
    let mut notes = Vec::new();
    for (at, question) in join.questions.iter().enumerate() {
        if follow.contains_key(&at) {
            continue;
        }
        let sides = question.sides.iter().map(|side| {
            let lamps = side.iter().map(|id| draft.label(&Part::Fixture(*id)));
            lamps.collect::<Vec<_>>().join(" and ")
        });
        notes.push(format!(
            "Question {}: in {} these lamps do not do the same: {}. The new one does nothing there \
             until `follow` names one of them.",
            at + 1,
            names(&question.parts),
            sides.collect::<Vec<_>>().join("; or ")
        ));
    }
    if !join.scripts.is_empty() {
        notes.push(format!("Scripts stay as they are: {}.", names(&join.scripts)));
    }
    let commands = join.commands(&draft.show, &follow);
    draft.run(commands)?;
    Ok(notes)
}
