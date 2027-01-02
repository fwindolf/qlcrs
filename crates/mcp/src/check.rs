use std::collections::BTreeSet;

use qlcrs_core::{
    Backdrop, ButtonAction, FunctionId, FunctionKind, Part, Show, SliderDrives, WidgetKind,
};
use serde_json::{Value, json};

use crate::find::starts;
use crate::items::Fields;
use crate::items::script::mistakes_of;
use crate::link::Link;
use crate::names::Label;
use crate::overview::{Direction, Nothing, connections};
use crate::values::parse;

pub fn check_show(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Nothing {} = parse(arguments)?;
    let now = link.connect()?.now();
    let show = &now.show;
    let labels = |parts: Vec<Part>| -> Vec<String> {
        parts.iter().map(|part| Label(show, part).to_string()).collect()
    };
    let used: BTreeSet<_> = show.fixtures.values().map(|fixture| fixture.universe).collect();
    let outputs = used.into_iter().filter_map(|id| {
        let mut connections = connections(now, id);
        connections.retain(|connection| connection.is == Direction::Output);
        let works = connections.iter().any(|connection| connection.works);
        (!works).then(|| {
            let universe = Label(show, &Part::Universe(id)).to_string();
            json!({ "universe": universe, "outputs": connections })
        })
    });
    let devices = &now.devices;
    let problems = [&devices.sound_problems, &devices.matrix_problems, &devices.script_mistakes];
    let problems = problems.into_iter().flatten().map(|(id, problem)| {
        json!({ "item": Label(show, &Part::Function(*id)).to_string(), "problem": problem })
    });
    let scripts = show.functions.iter().flat_map(|(id, function)| {
        let mistakes = match &function.kind {
            FunctionKind::Script(script) => mistakes_of(show, script),
            _ => Vec::new(),
        };
        let item = Label(show, &Part::Function(*id)).to_string();
        mistakes.into_iter().map(move |mistake| json!({ "item": item, "problem": mistake }))
    });
    let problems = problems.chain(scripts);
    let unused = unused_functions(show).into_iter().map(Part::Function).collect();
    Ok(json!({
        "dead_widgets": labels(dead_widgets(show)),
        "unused_functions": labels(unused),
        "empty_functions": labels(empty_functions(show)),
        "leftovers": leftovers(show),
        "fixtures_without_a_working_output": Vec::from_iter(outputs),
        "functions_with_problems": Vec::from_iter(problems),
        "notes": {
            "unused_functions": "No widget, script, show or other used function starts them, and \
                neither does the startup. Somebody can still start them by hand.",
            "overlapping_addresses": "QLCrs never lets two fixtures overlap.",
        },
    }))
}

/// Widgets that are there to start a function and have none.
fn dead_widgets(show: &Show) -> Vec<Part> {
    let dead = show.console.iter().filter(|(_, widget)| match &widget.kind {
        WidgetKind::Button(button) => matches!(
            button.action,
            ButtonAction::Toggle { function: None, .. }
                | ButtonAction::Flash { function: None, .. }
        ),
        WidgetKind::Slider(slider) => match &slider.drives {
            SliderDrives::Function { function, .. } => function.is_none(),
            SliderDrives::Level(level) => level.channels.is_empty(),
            SliderDrives::Submaster { .. } | SliderDrives::GrandMaster => false,
        },
        WidgetKind::CueList(list) => list.function.is_none(),
        WidgetKind::Matrix(matrix) => matrix.function.is_none(),
        WidgetKind::SpeedDial(dial) => dial.functions.is_empty(),
        WidgetKind::XyPad(pad) => pad.heads.is_empty(),
        WidgetKind::Frame(_)
        | WidgetKind::Clock(_)
        | WidgetKind::AudioTriggers(_)
        | WidgetKind::Label => false,
    });
    dead.map(|(id, _)| Part::Widget(*id)).collect()
}

/// What nothing starts. Those that use others come first, because they have to be deleted first.
fn unused_functions(show: &Show) -> Vec<FunctionId> {
    // Shows on a timeline are started by hand.
    let shows = show.functions.iter();
    let shows = shows.filter(|(_, it)| matches!(it.kind, FunctionKind::Timeline(_)));
    let pictures = match &show.monitor.backdrop {
        Backdrop::OfFunctions(pictures) => pictures.keys().copied().collect(),
        _ => Vec::new(),
    };
    let widgets = show.widgets_of_both().flat_map(|(_, _, widget)| widget.functions());
    let roots = widgets.chain(shows.map(|(id, _)| *id)).chain(show.startup).chain(pictures);
    let mut known = BTreeSet::new();
    for id in roots {
        visit(show, id, &mut known, &mut Vec::new());
    }
    let mut unused = Vec::new();
    for id in show.functions.keys() {
        visit(show, *id, &mut known, &mut unused);
    }
    unused.reverse();
    unused
}

/// Adds the function after all that it starts, and only those that are not known.
fn visit(
    show: &Show,
    id: FunctionId,
    known: &mut BTreeSet<FunctionId>,
    found: &mut Vec<FunctionId>,
) {
    let mut open = vec![(id, false)];
    while let Some((id, is_done)) = open.pop() {
        if is_done {
            found.push(id);
        } else if show.functions.contains_key(&id) && known.insert(id) {
            open.push((id, true));
            open.extend(starts(show, id).into_iter().map(|id| (id, false)));
        }
    }
}

fn empty_functions(show: &Show) -> Vec<Part> {
    // A sequence writes into its scene.
    let sequences = show.functions.values().filter_map(|function| match &function.kind {
        FunctionKind::Sequence(sequence) => Some(sequence.scene),
        _ => None,
    });
    let sequences: BTreeSet<_> = sequences.collect();
    let empty = show.functions.iter().filter(|(id, function)| match &function.kind {
        FunctionKind::Scene(scene) => {
            scene.values.values().all(|channels| channels.is_empty())
                && scene.palettes.is_empty()
                && scene.sets_colours.is_empty()
                && !sequences.contains(id)
        }
        FunctionKind::Collection(members) => members.is_empty(),
        FunctionKind::Chaser(chaser) => chaser.steps.is_empty(),
        FunctionKind::Sequence(sequence) => sequence.steps.is_empty(),
        FunctionKind::Efx(efx) => efx.fixtures.is_empty(),
        FunctionKind::Matrix(matrix) => matrix.group.is_none(),
        FunctionKind::Timeline(timeline) => timeline.tracks.iter().all(|it| it.items.is_empty()),
        FunctionKind::Audio(audio) => audio.file.is_empty(),
        FunctionKind::Video(video) => video.source.is_empty(),
        FunctionKind::Script(script) => script.text().is_empty(),
    });
    empty.map(|(id, _)| Part::Function(*id)).collect()
}

/// Parts of effects and groups for what a fixture does not have, for example since its mode was changed.
fn leftovers(show: &Show) -> Vec<String> {
    let mut found = Vec::new();
    for (id, function) in &show.functions {
        let FunctionKind::Efx(efx) = &function.kind else { continue };
        for entry in &efx.fixtures {
            let fixture = &show.fixtures[&entry.fixture];
            let head = show.definitions.get(&fixture.def);
            let head = head.and_then(|def| def.head(&fixture.mode, entry.head));
            if !head.is_some_and(|head| head.can(entry.drives)) {
                found.push(format!(
                    "{} moves or lights head {} of {}, which cannot do that.",
                    Label(show, &Part::Function(*id)),
                    u32::from(entry.head) + 1,
                    Label(show, &Part::Fixture(entry.fixture))
                ));
            }
        }
    }
    for (id, group) in &show.groups {
        let heads = group.heads.iter();
        let gone = heads.filter(|it| it.head >= show.head_count(&show.fixtures[&it.fixture]));
        found.extend(gone.map(|it| {
            format!(
                "{} has head {} of {}, which does not exist.",
                Label(show, &Part::Group(*id)),
                u32::from(it.head) + 1,
                Label(show, &Part::Fixture(it.fixture))
            )
        }));
    }
    found
}
