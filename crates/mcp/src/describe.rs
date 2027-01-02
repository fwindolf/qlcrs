use serde::Deserialize;
use serde_json::{Value, json};

use crate::items::Fields;
use crate::values::parse;

/// For each kind its fields, and operations as an example.
const KINDS: &str = include_str!("describe.json");

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Arguments {
    kind: Option<String>,
}

pub fn describe(arguments: Fields) -> Result<Value, String> {
    let Arguments { kind } = parse(arguments)?;
    let all: Fields = serde_json::from_str(KINDS).expect("the file comes with the program");
    let kinds = || all.keys().filter(|kind| *kind != "common").collect::<Vec<_>>();
    let Some(kind) = kind else {
        return Ok(json!({ "common": all["common"], "kinds": kinds() }));
    };
    match all.get(&kind) {
        Some(description) => Ok(json!({ "kind": kind, "description": description })),
        None => {
            let kinds: Vec<_> = kinds().into_iter().map(String::as_str).collect();
            Err(format!("There is no description of \"{kind}\", but of: {}.", kinds.join(", ")))
        }
    }
}
