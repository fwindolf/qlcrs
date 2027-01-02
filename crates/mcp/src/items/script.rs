//! Scripts in the language of QLC+ 4, with names and with the reason for each line that does not work.

use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{Part, Script, ScriptLanguage, Show};
use serde_json::{Value, json};

use super::label;
use crate::draft::Draft;

/// An answer with more would not help.
const MOST_MISTAKES: usize = 20;

/// The commands that name something, and whether that is a fixture.
const NAMING: [(&str, bool); 5] = [
    ("startfunction", false),
    ("stopfunction", false),
    ("waitfunctionstart", false),
    ("waitfunctionstop", false),
    ("setfixture", true),
];

/// Why this line does not work. `None` also for one that only the whole script can tell about.
fn mistake(show: &Show, line: &str) -> Option<String> {
    let script = Script::new(line);
    let functions = script.functions().filter(|id| !show.functions.contains_key(id));
    let functions = functions.map(Part::Function);
    let fixtures = script.fixtures().filter(|id| !show.fixtures.contains_key(id));
    let missing = functions.chain(fixtures.map(Part::Fixture)).next();
    if let Some(part) = missing {
        return Some(format!("There is no {part}."));
    }
    let (id, channel) = script.channels().find(|(id, channel)| {
        let fixture = show.fixtures.get(id);
        let count = fixture.and_then(|it| show.channels(it)).map_or(0, |channels| channels.len());
        usize::try_from(*channel).map_or(true, |channel| channel >= count)
    })?;
    Some(format!("{} has no channel {channel}.", label(show, Part::Fixture(id))))
}

/// The lines that do not work, with their numbers from 1.
fn mistakes(show: &Show, script: &Script) -> Vec<(usize, String)> {
    if script.language() == ScriptLanguage::JavaScript {
        // Only a run shows them, and then the engine tells.
        return Vec::new();
    }
    let wrong: BTreeSet<_> = script.wrong_lines().into_iter().collect();
    let lines = (1..).zip(script.text().lines());
    let found = lines.filter_map(|(number, line)| {
        let why = match wrong.contains(&number) {
            true if line.trim_start().starts_with("jump:") => "There is no such label.".into(),
            true if line.trim_start().starts_with("Engine.") => {
                "This script is in the language of QLC+ 4, not in JavaScript.".into()
            }
            true => "This is no command, or something in it is wrong. See `describe`.".into(),
            false => mistake(show, line)?,
        };
        Some((number, format!("Line {number}, `{line}`: {why}")))
    });
    found.collect()
}

pub fn mistakes_of(show: &Show, script: &Script) -> Vec<String> {
    mistakes(show, script).into_iter().map(|(_, mistake)| mistake).collect()
}

/// Puts numbers where the line names something in braces.
fn with_numbers(draft: &Draft, line: &str) -> Result<String, String> {
    let start = line.trim_start();
    let named = NAMING.iter().find_map(|(command, is_fixture)| {
        let name = start.strip_prefix(command)?.strip_prefix(":{")?;
        Some((command, is_fixture, name))
    });
    let Some((command, is_fixture, rest)) = named else { return Ok(line.into()) };
    let (name, rest) = rest.split_once('}').ok_or("The } is missing.")?;
    let number = match is_fixture {
        true => draft.fixture(name)?.0,
        false => draft.function(name)?.0,
    };
    Ok(format!("{command}:{number}{rest}"))
}

/// The script with a new text. Fails with every mistake in a line that was not there before.
pub fn rewritten(draft: &Draft, old: &Script, text: &str) -> Result<Script, String> {
    if old.language() == ScriptLanguage::JavaScript {
        return Ok(Script::java_script(text));
    }
    let (mut lines, mut wrong) = (Vec::new(), BTreeMap::new());
    // The same lines as in the script, where a lone carriage return ends one, too.
    let text = Script::unix_lines(text);
    for (number, line) in (1..).zip(text.lines()) {
        lines.push(with_numbers(draft, line).unwrap_or_else(|error| {
            wrong.insert(number, format!("Line {number}, `{line}`: {error}"));
            // So that it is not wrong for another reason as well.
            String::new()
        }));
    }
    let script = Script::new(&lines.join("\n"));
    let known: BTreeSet<_> = old.text().lines().collect();
    for (number, mistake) in mistakes(&draft.show, &script) {
        if !known.contains(lines[number - 1].as_str()) {
            wrong.insert(number, mistake);
        }
    }
    if wrong.is_empty() {
        return Ok(script);
    }
    let count = wrong.len();
    let mut told: Vec<_> = wrong.into_values().take(MOST_MISTAKES).collect();
    if count > told.len() {
        told.push(format!("There are {} more.", count - told.len()));
    }
    Err(told.join("\n"))
}

/// What the numbers in it stand for, and what does not work.
pub fn info(show: &Show, script: &Script) -> Value {
    let functions = script.functions().filter(|id| show.functions.contains_key(id));
    let fixtures = script.fixtures().filter(|id| show.fixtures.contains_key(id));
    let parts = functions.map(Part::Function).chain(fixtures.map(Part::Fixture));
    let names: BTreeSet<_> = parts.map(|part| label(show, part)).collect();
    let language = match script.language() {
        ScriptLanguage::Commands => "QLC+ 4",
        ScriptLanguage::JavaScript => "JavaScript",
    };
    json!({ "language": language, "names": names, "mistakes": mistakes_of(show, script) })
}
