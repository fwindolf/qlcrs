//! Where the controls of a controller are, so that the windows can draw it.

use std::sync::Arc;

use qlcrs_core::{Command, ControllerLayout, Part, Show};
use serde_json::Value;

use super::{Fields, needed};
use crate::draft::Draft;
use crate::values::parse;

pub fn put(draft: &mut Draft, old: Option<&str>, new: Fields) -> Result<Part, String> {
    let name = match (old, new.get("profile")) {
        (Some(old), Some(Value::String(name))) if name != old => {
            return Err("A controller keeps its input profile. Add another one.".into());
        }
        (Some(old), _) => old.to_owned(),
        (None, profile) => needed(profile.and_then(Value::as_str), "profile")?.to_owned(),
    };
    if !draft.show.profiles.contains_key(&name) {
        return Err(format!(
            "The show has no input profile \"{name}\". Give it to a universe first."
        ));
    }
    let mut fields = match (old, draft.show.layouts.get(&name)) {
        (None, Some(_)) => {
            return Err(format!("There is a drawing of {name} already. Change that one."));
        }
        (_, Some(layout)) => written(layout),
        (_, None) => Fields::new(),
    };
    fields.extend(new);
    let layout: ControllerLayout = parse(fields)?;
    draft.run(vec![Command::PutLayout(Arc::new(layout))])?;
    Ok(Part::Layout(name))
}

pub fn read(show: &Show, name: &str) -> Option<Value> {
    show.layouts.get(name).map(|layout| written(layout).into())
}

fn written(layout: &ControllerLayout) -> Fields {
    // As a text first, because a value would show the rounding errors of each length.
    let text = serde_json::to_string(layout).expect("all keys are texts");
    serde_json::from_str(&text).expect("it was just written")
}
