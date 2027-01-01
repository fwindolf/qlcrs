use std::collections::{BTreeMap, BTreeSet};

use qlcrs_api::Request;
use qlcrs_core::{FixtureId, Part};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::items::{Fields, channel_name};
use crate::link::Link;
use crate::names::{Kind, Label, find};
use crate::values::parse;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Arguments {
    /// All of them without a name.
    fixtures: Vec<String>,
}

pub fn read_output(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Arguments { fixtures: names } = parse(arguments)?;
    link.ask(Request::WatchFrames(true))?;
    // The last frame of an earlier call can have come after it.
    link.connect()?.take_frames();
    let frames = link.wait_for(|connection| connection.take_frames())?;
    link.ask(Request::WatchFrames(false))?;
    let now = link.connect()?.now();
    let show = &now.show;
    let wanted = names.iter().map(|name| find(show, &BTreeSet::new(), name, &[Kind::Fixture]));
    let wanted: Vec<Part> = wanted.collect::<Result<_, _>>()?;
    let is_wanted = |id: FixtureId| wanted.is_empty() || wanted.contains(&Part::Fixture(id));
    let mut fixtures = BTreeMap::new();
    let mut dark = 0;
    for (id, fixture) in show.fixtures.iter().filter(|(id, _)| is_wanted(**id)) {
        let frame = frames.get(usize::from(fixture.universe));
        let values = (0..show.channel_count(fixture) as u16).map(|channel| {
            let value = frame.and_then(|it| it.get(usize::from(fixture.address + channel)));
            (channel_name(show, *id, channel), value.copied().unwrap_or(0))
        });
        let values: BTreeMap<_, _> = values.collect();
        if wanted.is_empty() && values.values().all(|value| *value == 0) {
            dark += 1;
            continue;
        }
        fixtures.insert(Label(show, &Part::Fixture(*id)).to_string(), values);
    }
    Ok(json!({
        "fixtures": fixtures,
        "fixtures_with_all_at_0": dark,
        "grand_master": now.live.grand_master,
        "blackout": now.live.blackout,
    }))
}
