//! The lines that the editor writes, in the words of QLC+.

use qlcrs_core::ScriptLanguage::{self, Commands, JavaScript};
use qlcrs_core::{FunctionId, Script, Show};
use qlcrs_patterns::{check_script, check_script_in_program};

use crate::launch::installed;

use crate::fixtures::Channel;
use crate::shared::duration;
use crate::shared::function_tree::name_of;
use crate::shared::parts::count;

/// A name from the show, which must not end the line.
fn comment(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

#[derive(Clone, Copy)]
pub enum Change {
    Start,
    Stop,
}

/// One line per function.
pub fn with_functions(
    language: ScriptLanguage,
    change: Change,
    functions: &[FunctionId],
    show: &Show,
) -> String {
    let (before, after) = match (language, change) {
        (Commands, Change::Start) => ("startfunction:", ""),
        (Commands, Change::Stop) => ("stopfunction:", ""),
        (JavaScript, Change::Start) => ("Engine.startFunction(", ");"),
        (JavaScript, Change::Stop) => ("Engine.stopFunction(", ");"),
    };
    let named = functions.iter().filter_map(|id| Some((*id, show.functions.get(id)?)));
    let lines = named.map(|(id, function)| {
        format!("{before}{}{after} // {}\n", id.0, comment(&name_of(id, function)))
    });
    lines.collect()
}

/// One line per channel.
pub fn set_fixtures(language: ScriptLanguage, channels: &[Channel], show: &Show) -> String {
    let lines = channels.iter().filter_map(|&(id, channel)| {
        let fixture = show.fixtures.get(&id)?;
        let name = &show.channels(fixture)?.get(usize::from(channel))?.name;
        let names = comment(&format!("{}, {name}", fixture.name));
        Some(match language {
            Commands => format!("setfixture:{} ch:{channel} val:0 // {names}\n", id.0),
            JavaScript => format!("Engine.setFixture({}, {channel}, 0); // {names}\n", id.0),
        })
    });
    lines.collect()
}

pub fn blackout(language: ScriptLanguage, on: bool) -> String {
    match language {
        Commands => format!("blackout:{}\n", if on { "on" } else { "off" }),
        JavaScript => format!("Engine.setBlackout({on});\n"),
    }
}

pub fn wait(language: ScriptLanguage, ms: u32) -> String {
    match language {
        Commands => format!("wait:{}\n", duration::write(ms)),
        JavaScript => format!("Engine.waitTime(\"{}\");\n", duration::write(ms)),
    }
}

pub fn random(language: ScriptLanguage, from: u32, to: u32) -> String {
    match language {
        Commands => format!("random({from},{to})"),
        JavaScript => format!("Engine.random({from}, {to})"),
    }
}

pub fn path(language: ScriptLanguage, path: &str) -> String {
    match language {
        // Ends at the first space otherwise.
        Commands if path.contains(' ') => format!("\"{path}\""),
        Commands => path.into(),
        JavaScript => in_quotes(path),
    }
}

/// `arguments` are apart by spaces.
pub fn system(language: ScriptLanguage, program: &str, arguments: &str) -> String {
    let arguments = arguments.split_whitespace();
    match language {
        Commands => {
            let arguments: String = arguments.map(|argument| format!(" arg:{argument}")).collect();
            format!("systemcommand:{}{arguments}\n", path(language, program))
        }
        JavaScript => {
            let program =
                if program.contains(' ') { format!("'{program}'") } else { program.to_owned() };
            let words = Vec::from_iter([program.as_str()].into_iter().chain(arguments));
            format!("Engine.systemCommand({});\n", in_quotes(&words.join(" ")))
        }
    }
}

/// A text in JavaScript.
fn in_quotes(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

const NO_MISTAKES: &str = "No syntax errors found in the script";

/// What the check of a script in JavaScript says, which finds one mistake at a time. Can take a second.
pub fn check_java_script(text: &str) -> Vec<String> {
    // A script that uses too much memory would end this program. In tests, there is no other one.
    let program = installed("qlcrs-script").ok().filter(|program| program.exists());
    let mistake = match program {
        Some(program) => check_script_in_program(&program, text),
        None => check_script(text),
    };
    vec![mistake.unwrap_or_else(|| NO_MISTAKES.into())]
}

/// What the check of a script says.
pub fn check(text: &str) -> Vec<String> {
    let lines: Vec<_> = text.lines().collect();
    let wrong = Script::new(text).wrong_lines().into_iter();
    let wrong = wrong.map(|line| {
        format!("Syntax error at line {line}:\n{}", lines.get(line - 1).unwrap_or(&""))
    });
    let mut wrong: Vec<_> = wrong.collect();
    // Scripts of QLC+ 5, or of its manual, are in the other language.
    let is_other =
        !wrong.is_empty() && lines.iter().any(|it| it.trim_start().starts_with("Engine."));
    match wrong.len() {
        0 => wrong.push(NO_MISTAKES.into()),
        1 => {}
        // They may not all fit into the window.
        number => wrong.insert(0, count(number, "syntax error")),
    }
    if is_other {
        wrong.insert(0, "This script is in the language of QLC+ 4, not in JavaScript.".into());
    }
    wrong
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use qlcrs_core::{
        ChannelDef, Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureMode, Function,
        FunctionId, FunctionKind, Program, Script, Show,
    };

    use super::{
        Change, Commands, JavaScript, NO_MISTAKES, blackout, check, check_java_script, path,
        random, set_fixtures, system, wait, with_functions,
    };

    #[test]
    fn what_is_written_is_right() {
        let text = blackout(Commands, true)
            + &wait(Commands, 1500)
            + &system(Commands, "/a folder/run", "-x  1");
        assert_eq!(
            text,
            "blackout:on\nwait:1s500ms\nsystemcommand:\"/a folder/run\" arg:-x arg:1\n"
        );
        let script = Script::new(&text);
        assert!(script.wrong_lines().is_empty());
        let arguments = vec!["-x".into(), "1".into()];
        let program = Program { name: "/a folder/run".into(), arguments };
        assert_eq!(Vec::from_iter(script.programs()), [&program]);
        assert_eq!(system(Commands, "run", ""), "systemcommand:run\n");
    }

    #[test]
    fn what_is_written_in_javascript_is_right() {
        let text = blackout(JavaScript, true)
            + &wait(JavaScript, 1500)
            + &system(JavaScript, "C:\\a folder\\run", "-x  \"1\"")
            + &random(JavaScript, 0, 9)
            + ";\n"
            + &path(JavaScript, "C:\\new.txt");
        assert_eq!(check_java_script(&text), [NO_MISTAKES], "{text}");
        let arguments = vec!["-x".into(), "\"1\"".into()];
        let program = Program { name: "C:\\a folder\\run".into(), arguments };
        assert_eq!(Vec::from_iter(Script::java_script(&text).programs()), [&program]);
    }

    #[test]
    fn a_name_stays_in_its_line() {
        let function = Function {
            name: "One\nblackout:on".into(),
            folder: String::new(),
            hidden: false,
            speed: Default::default(),
            tempo: Default::default(),
            blend: Default::default(),
            kind: FunctionKind::Script(Script::default()),
        };
        let channel = ChannelDef { name: "Red\rblackout:on".into(), ..ChannelDef::default() };
        let mode = FixtureMode { name: "All".into(), channels: vec![0], ..FixtureMode::default() };
        let def =
            FixtureDef { channels: vec![channel], modes: vec![mode], ..FixtureDef::default() };
        let fixture = Fixture {
            name: "Lamp\n".into(),
            def: DefKey::of(&def),
            mode: "All".into(),
            universe: 0,
            address: 0,
            merge: Default::default(),
            no_fade: Default::default(),
            modifiers: Default::default(),
        };
        let mut show = Show::default();
        let commands = [
            Command::PutDefinition(Arc::new(def)),
            Command::PutFixture(FixtureId(3), fixture),
            Command::PutFunction(FunctionId(7), function),
        ];
        show.apply(&commands).unwrap();
        let text = with_functions(Commands, Change::Start, &[FunctionId(7)], &show);
        assert_eq!(text, "startfunction:7 // One blackout:on\n");
        let text = set_fixtures(Commands, &[(FixtureId(3), 0)], &show);
        assert_eq!(text, "setfixture:3 ch:0 val:0 // Lamp , Red blackout:on\n");
    }

    #[test]
    fn a_check_names_the_lines() {
        assert_eq!(check("wait:1s\nwiat:1s\n"), ["Syntax error at line 2:\nwiat:1s"]);
        assert_eq!(check("a\nb")[0], "2 syntax errors");
        let other = "This script is in the language of QLC+ 4, not in JavaScript.";
        assert_eq!(check("Engine.waitTime(1000);")[0], other);
        assert_eq!(check("wait:1s"), ["No syntax errors found in the script"]);
    }
}
