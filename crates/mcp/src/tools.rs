use std::time::Instant;

use serde_json::{Value, json};

use crate::items::Fields;
use crate::link::Link;
use crate::{changes, check, describe, edit, effects, find, output, overview, scan};

/// What an agent sees of the tools.
const TOOLS: &str = include_str!("tools.json");
/// In bytes. An agent cannot read much more at once.
const LONGEST_ANSWER: usize = 60_000;

pub enum Outcome {
    Done(Value),
    /// Until the user decides, or at the latest then.
    Wait(Instant),
}

pub struct Report {
    pub content: Value,
    /// A JPEG in base64.
    pub picture: Option<String>,
    pub is_error: bool,
}

pub fn list() -> Value {
    serde_json::from_str(TOOLS).expect("the file comes with the program")
}

pub fn has(name: &str) -> bool {
    list().as_array().is_some_and(|tools| tools.iter().any(|tool| tool["name"] == name))
}

/// Uses a tool. Returns nothing yet if it waits.
pub fn call(link: &mut Link, name: &str, arguments: Fields) -> Result<Report, Instant> {
    let mut picture = None;
    let result = match name {
        "show_overview" => overview::show_overview(link, arguments),
        "find" => find::find(link, arguments),
        "get" => find::get(link, arguments),
        "check_show" => check::check_show(link, arguments),
        "read_output" => output::read_output(link, arguments),
        "look_at_scan" => scan::look_at_scan(link, arguments).map(|(answer, drawn)| {
            picture = Some(drawn);
            answer
        }),
        "locate" => scan::locate(link, arguments),
        "measure_surface" => scan::measure_surface(link, arguments),
        "describe" => describe::describe(arguments),
        "edit" => edit::edit(link, arguments),
        "build_effects" => effects::build_effects(link, arguments),
        _ => match changes::changes(link, arguments) {
            Ok(Outcome::Done(answer)) => Ok(answer),
            Ok(Outcome::Wait(until)) => return Err(until),
            Err(error) => Err(error),
        },
    };
    let is_error = result.is_err();
    let key = if matches!(name, "edit" | "build_effects") { "refused" } else { "error" };
    let content = result.unwrap_or_else(|error| json!({ key: error }));
    Ok(Report { content: with_news(link, content), picture, is_error })
}

/// Adds what the agent does not know yet.
pub fn with_news(link: &mut Link, mut content: Value) -> Value {
    if let Some(news) = link.take_news() {
        content["news"] = news.into();
    }
    if let Some(connection) = link.connection() {
        let decisions = std::mem::take(&mut connection.decisions);
        let now = connection.now();
        let decisions = decisions.iter().map(|it| changes::decision(&now.show, it));
        let decisions: Vec<_> = decisions.collect();
        connection.seen = now.number;
        if !decisions.is_empty() {
            content["decisions"] = decisions.into();
        }
    }
    shorten(&mut content);
    content
}

/// Cuts the lists of an answer that is too long.
fn shorten(content: &mut Value) {
    fn cut(value: &mut Value, most: usize) {
        match value {
            Value::Array(list) => {
                list.truncate(most);
                list.iter_mut().for_each(|value| cut(value, most));
            }
            Value::Object(fields) => {
                let mut count = 0;
                fields.retain(|_, _| {
                    count += 1;
                    count <= most
                });
                fields.values_mut().for_each(|value| cut(value, most));
            }
            Value::String(text) => {
                let most = most.saturating_mul(100);
                if let Some((end, _)) = text.char_indices().nth(most) {
                    text.truncate(end);
                }
            }
            _ => {}
        }
    }
    let mut most = 4096;
    while content.to_string().len() > LONGEST_ANSWER {
        most /= 2;
        cut(content, most);
        content["cut"] = format!(
            "This answer was too long, so each list ends after {most} entries. Ask for less at \
             once. Do not send a list back that was cut."
        )
        .into();
    }
}
