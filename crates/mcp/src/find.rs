use std::cell::OnceCell;
use std::collections::BTreeSet;

use qlcrs_api::{Answer, Request};
use qlcrs_core::{Command, FunctionId, FunctionKind, Meanings, Part, Show};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::draft::with_waiting;
use crate::items::{self, Fields};
use crate::link::{Link, unexpected};
use crate::meaning;
use crate::names::{Kind, Label, find as find_item, kind_of, name_of};
use crate::values::parse;

const PAGE: usize = 100;
/// More would not fit into one answer anyway.
const MOST_ITEMS: usize = 50;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Wanted {
    text: String,
    kind: Option<String>,
    folder: Option<String>,
    uses: Option<String>,
    like: Option<String>,
    library: bool,
    skip: usize,
}

pub fn find(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let wanted: Wanted = parse(arguments)?;
    let text = wanted.text.to_lowercase();
    if wanted.library {
        if wanted.folder.is_some() || wanted.uses.is_some() || wanted.like.is_some() {
            return Err("`folder`, `uses` and `like` are for the show, not for the library.".into());
        }
        return find_in_library(link, &text, wanted.kind.as_deref(), wanted.skip);
    }
    let show = &link.connect()?.now().show;
    let used = wanted.uses.map(|text| find_item(show, &BTreeSet::new(), &text, &Kind::ALL));
    let like = wanted.like.map(|text| meaning::like(show, &text)).transpose()?;
    let parts = match (used.transpose()?, &like) {
        (Some(_), Some(_)) => return Err("Give either `uses` or `like`.".into()),
        (Some(part), None) => users(show, &part),
        (None, Some(like)) => like.keys().cloned().collect(),
        (None, None) => Kind::ALL.into_iter().flat_map(|kind| kind.items(show)).collect(),
    };
    let is_wanted = |part: &Part| {
        let is_kind = |kind: &str| {
            let general = match part {
                Part::InSpare(part) => Kind::of(part),
                part => Kind::of(part),
            };
            general.is_some_and(|it| it.name() == kind) || kind_of(show, part) == Some(kind)
        };
        let is_in = |folder: &str| match part {
            Part::Function(id) => {
                let rest = show.functions[id].folder.strip_prefix(folder);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            }
            _ => false,
        };
        wanted.kind.as_deref().is_none_or(is_kind)
            && wanted.folder.as_deref().is_none_or(is_in)
            && name_of(show, part).is_some_and(|name| name.to_lowercase().contains(&text))
    };
    let found: Vec<_> = parts.iter().filter(|part| is_wanted(part)).collect();
    Ok(page(&found, wanted.skip, |part| {
        let mut line = json!({
            "item": Label(show, part).to_string(),
            "kind": kind_of(show, part),
        });
        match part {
            Part::Function(id) => line["folder"] = show.functions[id].folder.clone().into(),
            Part::Fixture(id) => {
                let fixture = &show.fixtures[id];
                line["universe"] = (u32::from(fixture.universe) + 1).into();
                line["address"] = (u32::from(fixture.address) + 1).into();
                line["channels"] = show.channel_count(fixture).into();
            }
            Part::Widget(id) => {
                if let Value::Object(line) = &mut line {
                    line.append(&mut items::widget::outline(show, &show.console[id]));
                }
            }
            _ => {}
        }
        if let Some(why) = like.as_ref().and_then(|like| like.get(*part)) {
            line["same"] = json!(why);
        }
        line
    }))
}

fn page<T>(found: &[T], skip: usize, line: impl Fn(&T) -> Value) -> Value {
    let lines: Vec<_> = found.iter().skip(skip).take(PAGE).map(line).collect();
    let next = skip.saturating_add(lines.len());
    let mut answer = json!({ "total": found.len(), "found": lines });
    if next < found.len() {
        answer["more"] = format!("There are more. Go on with \"skip\": {next}.").into();
    }
    answer
}

fn find_in_library(
    link: &mut Link,
    text: &str,
    kind: Option<&str>,
    skip: usize,
) -> Result<Value, String> {
    let library = match link.ask(Request::Library)? {
        Answer::Library(library) => library,
        other => return Err(unexpected(&other)),
    };
    let types = library.fixtures.iter().map(|it| ("fixture_type", it.key().0));
    let patterns = library.scripts.iter().map(|name| ("pattern", name.clone()));
    let profiles = library.profiles.iter().map(|it| ("input_profile", it.name.clone()));
    let all = types.chain(patterns).chain(profiles);
    // "Acme PAR" finds "Acme/PAR 56".
    let is_wanted = |name: &str| {
        let name = name.to_lowercase();
        text.split_whitespace().all(|word| name.contains(word))
    };
    let all = all.filter(|(of, name)| kind.is_none_or(|kind| kind == *of) && is_wanted(name));
    let found: Vec<_> = all.collect();
    Ok(page(&found, skip, |(kind, name)| json!({ "kind": kind, "name": name })))
}

/// What would change if the item was not there.
pub fn users(show: &Show, part: &Part) -> Vec<Part> {
    let functions = |is_user: &dyn Fn(FunctionId) -> bool| {
        let users = show.functions.keys().copied().filter(|id| is_user(*id));
        users.map(Part::Function).collect::<Vec<_>>()
    };
    let in_scene = |id, uses: &dyn Fn(&qlcrs_core::Scene) -> bool| {
        show.functions[&id].scene().is_some_and(uses)
    };
    let widget = |in_spare, id| match in_spare {
        true => Part::InSpare(Box::new(Part::Widget(id))),
        false => Part::Widget(id),
    };
    let widgets = show.widgets_of_both();
    match part {
        Part::Definition(key) => {
            let fixtures = show.fixtures.iter().filter(|(_, fixture)| fixture.def == *key);
            fixtures.map(|(id, _)| Part::Fixture(*id)).collect()
        }
        Part::Fixture(fixture) => {
            let groups = show.groups.iter();
            let groups =
                groups.filter(|(_, group)| group.heads.iter().any(|it| it.fixture == *fixture));
            let widgets = widgets.filter(|(_, id, widget)| {
                Command::PutWidget(*id, (*widget).clone()).uses_fixture(*fixture)
            });
            let mut users = functions(&|id| show.functions[&id].uses(*fixture));
            users.extend(groups.map(|(id, _)| Part::Group(*id)));
            users.extend(widgets.map(|(in_spare, id, _)| widget(in_spare, id)));
            users
        }
        Part::Function(function) => {
            let mut users = functions(&|id| starts(show, id).contains(function));
            let widgets =
                widgets.filter(|(_, _, widget)| widget.functions().any(|id| id == *function));
            users.extend(widgets.map(|(in_spare, id, _)| widget(in_spare, id)));
            users
        }
        Part::Group(group) => functions(&|id| {
            let draws = match &show.functions[&id].kind {
                FunctionKind::Matrix(matrix) => matrix.group == Some(*group),
                _ => false,
            };
            draws || in_scene(id, &|scene| scene.palette_groups.contains(group))
        }),
        Part::Palette(palette) => {
            functions(&|id| in_scene(id, &|scene| scene.palettes.contains(palette)))
        }
        Part::CentralColour(colour) => {
            show.users_of_colour(*colour).into_iter().map(Part::Function).collect()
        }
        Part::Widget(frame) => {
            let inside = show.console.iter().filter(|(_, widget)| widget.parent == Some(*frame));
            inside.map(|(id, _)| Part::Widget(*id)).collect()
        }
        Part::Universe(universe) => {
            let fixtures = show.fixtures.iter().filter(|(_, it)| it.universe == *universe);
            fixtures.map(|(id, _)| Part::Fixture(*id)).collect()
        }
        Part::Layout(profile) => {
            let universes = show.universes.iter();
            let universes = universes.filter(|(_, it)| it.profile.as_ref() == Some(profile));
            universes.map(|(id, _)| Part::Universe(*id)).collect()
        }
        _ => Vec::new(),
    }
}

/// The functions that this one starts or writes into.
pub fn starts(show: &Show, id: FunctionId) -> Vec<FunctionId> {
    let function = &show.functions[&id];
    let mut all = function.children();
    match &function.kind {
        FunctionKind::Script(script) => all.extend(script.functions()),
        FunctionKind::Timeline(timeline) => {
            all.extend(timeline.tracks.iter().filter_map(|track| track.scene));
        }
        _ => {}
    }
    all
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Items {
    items: Vec<String>,
}

pub fn get(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Items { items } = parse(arguments)?;
    if items.len() > MOST_ITEMS {
        return Err(format!("At most {MOST_ITEMS} items at once."));
    }
    let connection = link.connect()?;
    let show = &connection.now().show;
    let after = with_waiting(show, connection.waiting());
    // Only for those who ask for something that has a meaning.
    let (meanings, meanings_after) = (OnceCell::new(), OnceCell::new());
    let items = items.iter().map(|text| {
        let (show, meanings, part) = match find_item(show, &BTreeSet::new(), text, &Kind::ALL) {
            Ok(part) => (&**show, &meanings, part),
            // It can wait for the user.
            Err(error) => match find_item(&after, &BTreeSet::new(), text, &Kind::ALL) {
                Ok(part) => (&after, &meanings_after, part),
                Err(_) => return json!({ "item": text, "error": error }),
            },
        };
        let mut item = json!({
            "item": Label(show, &part).to_string(),
            "fields": items::read(show, &part),
        });
        if let Some(info) = items::info(show, &part) {
            item["info"] = info;
        }
        if matches!(part, Part::Function(_) | Part::Widget(_)) {
            let meanings = meanings.get_or_init(|| Meanings::of(show));
            if let Some(does) = meaning::does(show, meanings, &part) {
                item["does"] = does;
            }
        }
        let change = connection.waiting().find(|change| change.parts.contains(&part));
        if let Some(change) = change {
            item["has_waiting_change"] = change.id.number.into();
        }
        let users: Vec<_> =
            users(show, &part).iter().map(|it| Label(show, it).to_string()).collect();
        item["used_by"] = users.into();
        item
    });
    Ok(json!({ "items": Vec::from_iter(items) }))
}
