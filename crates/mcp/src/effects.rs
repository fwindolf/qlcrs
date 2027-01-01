use std::collections::BTreeMap;

use qlcrs_api::{IdKind, LibraryKey};
use qlcrs_core::{EffectNumbers, EffectWish, Effects, Part, Tempo, WishedPattern};
use serde::Deserialize;
use serde_json::Value;

use crate::draft::Draft;
use crate::edit::submit;
use crate::items::Fields;
use crate::link::Link;
use crate::values::{Rgb, Time, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    new_task: Option<String>,
    task: Option<u64>,
    #[serde(default)]
    dry_run: bool,
    folder: Option<String>,
    /// Names with fixtures.
    #[serde(default)]
    groups: BTreeMap<String, Vec<String>>,
    colours: Option<Vec<Named>>,
    #[serde(default)]
    targets: BTreeMap<String, [f32; 3]>,
    round: Option<Time>,
    swing: Option<u16>,
    #[serde(default)]
    programs: BTreeMap<String, BTreeMap<String, String>>,
    patterns: Option<Vec<Pattern>>,
}

/// A list and no map, because the order is the one of the colour change.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    name: String,
    colour: Rgb,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pattern {
    name: String,
    script: String,
    #[serde(default)]
    settings: BTreeMap<String, String>,
    #[serde(default)]
    colours: Vec<String>,
    step: Option<Time>,
}

pub fn build_effects(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let mut wanted: Arguments = parse(arguments)?;
    let (new_task, task, dry_run) = (wanted.new_task.take(), wanted.task, wanted.dry_run);
    submit(link, new_task, task, dry_run, |draft| {
        let wish = wish(draft, wanted)?;
        draw_up(draft, &wish)
    })
}

fn wish(draft: &Draft, wanted: Arguments) -> Result<EffectWish, String> {
    let mut wish = EffectWish { folder: draft.folder.clone(), ..EffectWish::default() };
    if let Some(folder) = wanted.folder {
        wish.folder = folder;
    }
    for (name, fixtures) in wanted.groups {
        let fixtures = fixtures.iter().map(|fixture| draft.fixture(fixture));
        wish.groups.insert(name, fixtures.collect::<Result<_, _>>()?);
    }
    if let Some(colours) = wanted.colours {
        let colours = colours.into_iter().map(|Named { name, colour: Rgb(colour) }| {
            let colour = colour.ok_or_else(|| format!("{name} needs a colour such as #ff8800."))?;
            Ok((name, colour & 0xff_ffff))
        });
        wish.colours = colours.collect::<Result<_, String>>()?;
    }
    wish.targets = wanted.targets;
    wish.programs = wanted.programs;
    let time = |time: Option<Time>, usual| time.map_or(Ok(usual), |it| it.read(Tempo::Time));
    wish.round = time(wanted.round, wish.round)?;
    wish.swing = wanted.swing.unwrap_or(wish.swing);
    if let Some(patterns) = wanted.patterns {
        let patterns =
            patterns.into_iter().map(|Pattern { name, script, settings, colours, step }| {
                Ok(WishedPattern { name, script, settings, colours, step: time(step, 100)? })
            });
        wish.patterns = Some(patterns.collect::<Result<_, String>>()?);
    }
    Ok(wish)
}

fn draw_up(draft: &mut Draft, wish: &EffectWish) -> Result<(usize, Vec<String>), String> {
    let draw = |draft: &Draft, first| Effects::build(&draft.show, wish, first);
    for script in draw(draft, EffectNumbers::default())?.missing_scripts {
        // One that the library lacks, too, is among what is left out.
        let _ = draft.take_from_library(LibraryKey::Script(script));
    }
    let new = draw(draft, EffectNumbers::default())?.new;
    let first = EffectNumbers {
        functions: draft.take_ids(IdKind::Function, new.functions)?,
        palettes: draft.take_ids(IdKind::Palette, new.palettes)?,
        groups: draft.take_ids(IdKind::Group, new.groups)?,
    };
    let effects = draw(draft, first)?;
    if effects.count == 0 {
        return Err(format!("Nothing can be built: {}.", effects.left_out.join("; ")));
    }
    let added = effects.commands.iter().filter_map(|command| {
        let part = command.part()?;
        (!draft.show.has(&part)).then_some(part)
    });
    let added: Vec<Part> = added.collect();
    draft.run(effects.commands)?;
    draft.new.extend(added);
    let left_out = effects.left_out.into_iter().map(|it| format!("Left out: {it}."));
    Ok((effects.count, left_out.collect()))
}
