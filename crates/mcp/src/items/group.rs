use qlcrs_api::IdKind;
use qlcrs_core::{Command, FixtureGroup, GroupHead, GroupId, Part, Show};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Fields, fixture_label, needed};
use crate::draft::Draft;
use crate::values::{from_one, parse, set, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct GroupFields {
    name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    heads: Option<Vec<CellFields>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CellFields {
    fixture: String,
    /// All of them without a number.
    head: Option<u32>,
    column: Option<u32>,
    row: Option<u32>,
}

pub fn put(draft: &mut Draft, old: Option<GroupId>, fields: Fields) -> Result<Part, String> {
    let fields: GroupFields = parse(fields)?;
    let mut group = match old {
        Some(id) => draft.show.groups[&id].clone(),
        None => FixtureGroup {
            name: needed(fields.name.clone(), "name")?,
            height: 1,
            ..FixtureGroup::default()
        },
    };
    set(&mut group.name, fields.name);
    set(&mut group.width, fields.width);
    set(&mut group.height, fields.height);
    if let Some(cells) = fields.heads {
        group.heads.clear();
        let mut anywhere = Vec::new();
        for CellFields { fixture, head, column, row } in cells {
            let fixture = draft.fixture(&fixture)?;
            let heads = match head {
                Some(head) => {
                    let head = draft.head(fixture, head)?;
                    head..head + 1
                }
                None => 0..draft.show.head_count(&draft.show.fixtures[&fixture]),
            };
            match (column, row) {
                (Some(column), Some(row)) if heads.len() == 1 => {
                    let (x, y) = (from_one(column, "column")?, from_one(row, "row")?);
                    group.heads.push(GroupHead { x, y, fixture, head: heads.start });
                }
                (None, None) => anywhere.extend(heads.map(|head| (fixture, head))),
                _ => return Err("A place needs `head`, `column` and `row`.".into()),
            }
        }
        if group.width == 0 {
            group.width = (group.heads.len() + anywhere.len()) as u32;
        }
        group.add(anywhere);
    }
    let id = match old {
        Some(id) => id,
        None => GroupId(draft.next_id(IdKind::Group)?),
    };
    draft.run(vec![Command::PutGroup(id, group)])?;
    Ok(Part::Group(id))
}

pub fn read(show: &Show, group: &FixtureGroup) -> Value {
    let heads = group.heads.iter().map(|head| CellFields {
        fixture: fixture_label(show, head.fixture),
        head: Some(u32::from(head.head) + 1),
        column: Some(head.x.saturating_add(1)),
        row: Some(head.y.saturating_add(1)),
    });
    write(GroupFields {
        name: Some(group.name.clone()),
        width: Some(group.width),
        height: Some(group.height),
        heads: Some(heads.collect()),
    })
}
