//! The lines that the editor writes, in the words of QLC+.

use qlcrs_core::{FunctionId, Script, Show};

use crate::fixtures::Channel;
use crate::shared::duration;
use crate::shared::function_tree::name_of;
use crate::shared::parts::count;

/// A name from the show, which must not end the line.
fn comment(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// One line per function. `command` is `startfunction` or `stopfunction`.
pub fn with_functions(command: &str, functions: &[FunctionId], show: &Show) -> String {
    let named = functions.iter().filter_map(|id| Some((*id, show.functions.get(id)?)));
    named
        .map(|(id, function)| {
            format!("{command}:{} // {}\n", id.0, comment(&name_of(id, function)))
        })
        .collect()
}

/// One line per channel.
pub fn set_fixtures(channels: &[Channel], show: &Show) -> String {
    let lines = channels.iter().filter_map(|&(id, channel)| {
        let fixture = show.fixtures.get(&id)?;
        let name = &show.channels(fixture)?.get(usize::from(channel))?.name;
        let names = comment(&format!("{}, {name}", fixture.name));
        Some(format!("setfixture:{} ch:{channel} val:0 // {names}\n", id.0))
    });
    lines.collect()
}

pub fn blackout(on: bool) -> String {
    format!("blackout:{}\n", if on { "on" } else { "off" })
}

pub fn wait(ms: u32) -> String {
    format!("wait:{}\n", duration::write(ms))
}

/// Ends at the first space otherwise.
pub fn path(path: &str) -> String {
    if path.contains(' ') { format!("\"{path}\"") } else { path.into() }
}

/// `arguments` are apart by spaces.
pub fn system(program: &str, arguments: &str) -> String {
    let arguments: String =
        arguments.split_whitespace().map(|argument| format!(" arg:{argument}")).collect();
    format!("systemcommand:{}{arguments}\n", path(program))
}

/// What the check of a script says.
pub fn check(text: &str) -> Vec<String> {
    let lines: Vec<_> = text.lines().collect();
    let wrong = Script::new(text).wrong_lines().into_iter();
    let wrong = wrong.map(|line| {
        format!("Syntax error at line {line}:\n{}", lines.get(line - 1).unwrap_or(&""))
    });
    let mut wrong: Vec<_> = wrong.collect();
    match wrong.len() {
        0 => wrong.push("No syntax errors found in the script".into()),
        1 => {}
        // They may not all fit into the window.
        number => wrong.insert(0, count(number, "syntax error")),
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

    use super::{blackout, check, set_fixtures, system, wait, with_functions};

    #[test]
    fn what_is_written_is_right() {
        let text = blackout(true) + &wait(1500) + &system("/a folder/run", "-x  1");
        assert_eq!(
            text,
            "blackout:on\nwait:1s500ms\nsystemcommand:\"/a folder/run\" arg:-x arg:1\n"
        );
        let script = Script::new(&text);
        assert!(script.wrong_lines().is_empty());
        let arguments = vec!["-x".into(), "1".into()];
        let program = Program { name: "/a folder/run".into(), arguments };
        assert_eq!(Vec::from_iter(script.programs()), [&program]);
        assert_eq!(system("run", ""), "systemcommand:run\n");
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
        let text = with_functions("startfunction", &[FunctionId(7)], &show);
        assert_eq!(text, "startfunction:7 // One blackout:on\n");
        let text = set_fixtures(&[(FixtureId(3), 0)], &show);
        assert_eq!(text, "setfixture:3 ch:0 val:0 // Lamp , Red blackout:on\n");
    }

    #[test]
    fn a_check_names_the_lines() {
        assert_eq!(check("wait:1s\nwiat:1s\n"), ["Syntax error at line 2:\nwiat:1s"]);
        assert_eq!(check("a\nb")[0], "2 syntax errors");
        assert_eq!(check("wait:1s"), ["No syntax errors found in the script"]);
    }
}
