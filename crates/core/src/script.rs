use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::java_script::calls;
use crate::{FOREVER, FixtureId, FunctionId};

/// Commands that run one after the other.
///
/// Like in QLC+ 4, a line that cannot run does nothing, and the script goes on with the next one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Script {
    language: ScriptLanguage,
    text: String,
    /// In JavaScript, one for each call that [`calls`] finds.
    lines: Arc<[Line]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScriptLanguage {
    /// The one of QLC+ 4.
    #[default]
    Commands,
    /// The one of QLC+ 5, whose object `Engine` has the commands.
    JavaScript,
}

#[derive(Serialize, Deserialize)]
struct Written {
    language: ScriptLanguage,
    text: String,
}

/// A program that a script starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// Its name or its path.
    pub name: String,
    pub arguments: Vec<String>,
}

impl Program {
    /// Takes the words of a command apart. Single quotes keep words together.
    pub fn from_command(command: &str) -> Option<Self> {
        let mut words = Vec::new();
        let mut word = None::<String>;
        let mut is_quoted = false;
        for letter in command.chars() {
            if letter == '\'' {
                is_quoted = !is_quoted;
                word.get_or_insert_default();
            } else if letter.is_whitespace() && !is_quoted {
                words.extend(word.take());
            } else {
                word.get_or_insert_default().push(letter);
            }
        }
        let mut words = words.into_iter().chain(word);
        Some(Self { name: words.next()?, arguments: words.collect() })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    /// Where a line names a function or a fixture, in the text.
    pub refers_to: Option<(Target, Range<usize>)>,
    pub instruction: Option<Instruction>,
    pub is_wrong: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Function(FunctionId),
    Fixture(FixtureId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Instruction {
    /// Whether the functions that start from now on stop together with the script.
    StopOnExit(bool),
    Start(FunctionId),
    Stop(FunctionId),
    /// Without a value it changes nothing, but it still ends the tick.
    Blackout(Option<bool>),
    Wait(Number),
    /// QLC+ waits for no key, only for the next tick.
    WaitForKey,
    WaitForStart(FunctionId),
    WaitForStop(FunctionId),
    /// Reads or changes something of the function. Only in JavaScript.
    Look(FunctionId),
    SetChannel {
        fixture: Number,
        channel: Number,
        value: Number,
    },
    Run(Program),
    /// Goes on after this line.
    Jump(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Number {
    Fixed(u32),
    /// Both can come up.
    Random(u32, u32),
}

impl Script {
    /// The text with `\n` at the end of each line, whatever it had there.
    pub fn unix_lines(text: &str) -> String {
        text.replace("\r\n", "\n").replace("\n\r", "\n").replace('\r', "\n")
    }

    pub fn new(text: &str) -> Self {
        let text = Self::unix_lines(text);
        // QLC+ does not save empty lines at the end.
        let text = text.trim_end_matches('\n').to_owned();
        let mut at = 0;
        let tokens = Vec::from_iter(text.split('\n').map(|line| {
            let tokens = Tokens::of(line, at);
            at += line.len() + 1;
            tokens
        }));
        let mut labels = BTreeMap::new();
        for (number, tokens) in tokens.iter().enumerate() {
            if let Some(Token { keyword: "label", value, .. }) = tokens.all.first() {
                labels.insert(*value, number);
            }
        }
        let lines = tokens.iter().map(|tokens| tokens.line(&labels)).collect();
        Self { language: ScriptLanguage::Commands, text, lines }
    }

    /// A script of QLC+ 5.
    pub fn java_script(text: &str) -> Self {
        let text = Self::unix_lines(text);
        let text = text.trim_end_matches('\n').to_owned();
        Self { language: ScriptLanguage::JavaScript, lines: calls(&text).into(), text }
    }

    pub fn of(language: ScriptLanguage, text: &str) -> Self {
        match language {
            ScriptLanguage::Commands => Self::new(text),
            ScriptLanguage::JavaScript => Self::java_script(text),
        }
    }

    pub fn language(&self) -> ScriptLanguage {
        self.language
    }

    /// Whether it can start programs that [`Self::programs`] does not know.
    pub fn hides_programs(&self) -> bool {
        self.language == ScriptLanguage::JavaScript && self.text.contains("systemCommand")
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The lines with a mistake, counted from 1. What comes before the mistake in the line still runs,
    /// if it is a command.
    pub fn wrong_lines(&self) -> Vec<usize> {
        let lines = self.lines.iter().enumerate();
        lines.filter(|(_, line)| line.is_wrong).map(|(index, _)| index + 1).collect()
    }

    pub fn programs(&self) -> impl Iterator<Item = &Program> {
        self.instructions().filter_map(|instruction| match instruction {
            Instruction::Run(program) => Some(program),
            _ => None,
        })
    }

    /// The functions that it starts. Some may not exist, and it can also start itself.
    pub fn starts(&self) -> impl Iterator<Item = FunctionId> {
        self.instructions().filter_map(|instruction| match instruction {
            Instruction::Start(id) => Some(*id),
            _ => None,
        })
    }

    /// All functions that it names, also those that it only stops or waits for.
    pub fn functions(&self) -> impl Iterator<Item = FunctionId> {
        self.lines.iter().filter_map(|line| match line.refers_to {
            Some((Target::Function(id), _)) => Some(id),
            _ => None,
        })
    }

    pub fn fixtures(&self) -> impl Iterator<Item = FixtureId> {
        self.lines.iter().filter_map(|line| match line.refers_to {
            Some((Target::Fixture(id), _)) => Some(id),
            _ => None,
        })
    }

    /// The channels that it sets, as far as they are not random.
    pub fn channels(&self) -> impl Iterator<Item = (FixtureId, u32)> {
        self.instructions().filter_map(|instruction| match instruction {
            Instruction::SetChannel { fixture, channel, .. } => {
                Some((FixtureId(fixture.fixed()?), channel.fixed()?))
            }
            _ => None,
        })
    }

    pub fn is_random(&self) -> bool {
        let is_random = |number: &Number| matches!(number, Number::Random(..));
        let draws = self.language == ScriptLanguage::JavaScript && self.text.contains("random");
        draws
            || self.instructions().any(|instruction| match instruction {
                Instruction::Wait(time) => is_random(time),
                Instruction::SetChannel { fixture, channel, value } => {
                    [fixture, channel, value].into_iter().any(is_random)
                }
                _ => false,
            })
    }

    /// The same script for a show that has other numbers for its functions and fixtures.
    pub fn renumbered(
        &self,
        function: impl Fn(FunctionId) -> FunctionId,
        fixture: impl Fn(FixtureId) -> FixtureId,
    ) -> Self {
        let mut text = self.text.clone();
        for (target, range) in self.lines.iter().rev().filter_map(|line| line.refers_to.clone()) {
            let (old, new) = match target {
                Target::Function(id) => (id.0, function(id).0),
                Target::Fixture(id) => (id.0, fixture(id).0),
            };
            if old != new {
                text.replace_range(range, &new.to_string());
            }
        }
        Self::of(self.language, &text)
    }

    /// How long all waits take together, at most. What repeats in JavaScript counts once.
    pub(crate) fn length_ms(&self) -> u32 {
        let waits = self.instructions().map(|instruction| match instruction {
            Instruction::Wait(Number::Fixed(time) | Number::Random(_, time)) => *time,
            _ => 0,
        });
        waits.fold(0, u32::saturating_add).min(FOREVER)
    }

    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    pub(crate) fn instruction(&self, line: usize) -> Option<&Instruction> {
        self.lines[line].instruction.as_ref()
    }

    fn instructions(&self) -> impl Iterator<Item = &Instruction> {
        self.lines.iter().filter_map(|line| line.instruction.as_ref())
    }
}

impl From<Written> for Script {
    fn from(Written { language, text }: Written) -> Self {
        Self::of(language, &text)
    }
}

impl From<Script> for Written {
    fn from(Script { language, text, .. }: Script) -> Self {
        Self { language, text }
    }
}

impl Instruction {
    /// What it names.
    pub fn target(&self) -> Option<Target> {
        match self {
            Self::Start(id)
            | Self::Stop(id)
            | Self::WaitForStart(id)
            | Self::WaitForStop(id)
            | Self::Look(id) => Some(Target::Function(*id)),
            Self::SetChannel { fixture, .. } => {
                fixture.fixed().map(|id| Target::Fixture(FixtureId(id)))
            }
            Self::StopOnExit(_)
            | Self::Blackout(_)
            | Self::Wait(_)
            | Self::WaitForKey
            | Self::Run(_)
            | Self::Jump(_) => None,
        }
    }
}

impl Number {
    fn of(text: &str) -> Option<Self> {
        if !text.starts_with("random") {
            return Some(Self::Fixed(milliseconds(text)));
        }
        let limits = text.replace("random(", "").replace(')', "");
        let mut limits = limits.split(',').map(milliseconds);
        let (one, other) = (limits.next()?, limits.next()?);
        Some(Self::Random(one.min(other), one.max(other)))
    }

    fn fixed(self) -> Option<u32> {
        match self {
            Self::Fixed(number) => Some(number),
            Self::Random(..) => None,
        }
    }
}

/// Reads "1m30s", "1s500ms", "1.5" seconds or a number, the way QLC+ does. It is 0 if it is none of
/// them.
pub fn milliseconds(text: &str) -> u32 {
    if text == "∞" {
        return FOREVER;
    }
    let number = |text: &str| text.trim().parse::<u32>().unwrap_or(0);
    let mut rest = text;
    let mut sum = 0_u32;
    for (unit, length) in [('h', 3_600_000), ('m', 60_000), ('s', 1000)] {
        // "ms" has both letters, but is neither.
        let before = rest.split("ms").next().unwrap_or_default();
        if let Some((count, _)) = before.split_once(unit) {
            sum = sum.wrapping_add(number(count).wrapping_mul(length));
            rest = &rest[count.len() + 1..];
        }
    }
    sum = sum.wrapping_add(match rest.contains('.') {
        true => (rest.trim().parse::<f64>().unwrap_or(0.0) * 1000.0).round() as u32,
        false => number(rest.split("ms").next().unwrap_or_default()),
    });
    if sum > i32::MAX as u32 { FOREVER } else { sum }
}

/// "keyword:value", where the value can be in quotes.
struct Token<'a> {
    keyword: &'a str,
    value: &'a str,
    /// Where the value is in the text of the script.
    range: Range<usize>,
}

/// What a line consists of, up to its first mistake.
struct Tokens<'a> {
    all: Vec<Token<'a>>,
    has_mistake: bool,
}

impl<'a> Tokens<'a> {
    /// `start` is where the line begins in the text of the script.
    fn of(line: &'a str, start: usize) -> Self {
        let mut all: Vec<Token> = Vec::new();
        // The address of a web page is not a comment.
        let comment = line.match_indices("//").find(|(at, _)| !line[..*at].ends_with(':'));
        let (line, has_end) = match comment {
            Some((at, _)) => (&line[..at], false),
            None => (line, true),
        };
        if line.trim().is_empty() {
            return Self { all, has_mistake: false };
        }
        let mut left = 0;
        // The end of the line counts as one more character.
        let length = line.len() + usize::from(has_end);
        while left < length {
            let Some(colon) = line[left..].find(':') else {
                return Self { all, has_mistake: true };
            };
            let keyword = line[left..left + colon].trim();
            left += colon + 1;
            let rest = &line[left..];
            let (from, length) = match rest.strip_prefix('"') {
                // QLC+ looks for the second quote after the first character.
                Some(quoted) => {
                    let first = quoted.chars().next().map_or(0, char::len_utf8);
                    (1, quoted[first..].find('"').map(|end| end + first))
                }
                None => {
                    let end = rest.find(char::is_whitespace);
                    // A comment right after the value takes the end of the line with it.
                    (0, end.or(has_end.then_some(rest.len())))
                }
            };
            let is_known = all.is_empty() || matches!(keyword, "ch" | "val" | "arg");
            let Some(length) = length.filter(|_| is_known) else {
                return Self { all, has_mistake: true };
            };
            let value = &rest[from..from + length];
            let at = start + left + from + (value.len() - value.trim_start().len());
            let value = value.trim();
            all.push(Token { keyword, value, range: at..at + value.len() });
            let end = from + length + from;
            left += end + rest[end..].chars().next().map_or(1, char::len_utf8);
        }
        Self { all, has_mistake: false }
    }

    fn line(&self, labels: &BTreeMap<&str, usize>) -> Line {
        let nothing = Line { refers_to: None, instruction: None, is_wrong: self.has_mistake };
        let Some((Token { keyword, value, range }, others)) = self.all.split_first() else {
            return nothing;
        };
        let function = value.trim().parse().ok().map(FunctionId);
        let instruction = match *keyword {
            "setfixture" => set_channel(value, others),
            "systemcommand" => Some(Instruction::Run(Program {
                name: value.to_string(),
                arguments: others.iter().map(|other| other.value.to_owned()).collect(),
            })),
            // QLC+ takes one more here, and does nothing with it.
            "wait" if others.len() < 2 => {
                Some(Instruction::Wait(Number::of(value).unwrap_or(Number::Fixed(FOREVER))))
            }
            "blackout" => Some(Instruction::Blackout(match *value {
                "on" if others.is_empty() => Some(true),
                "off" if others.is_empty() => Some(false),
                _ => None,
            })),
            _ if !others.is_empty() => None,
            "stoponexit" => {
                let is_off = matches!(*value, "" | "0") || value.eq_ignore_ascii_case("false");
                Some(Instruction::StopOnExit(!is_off))
            }
            "startfunction" => function.map(Instruction::Start),
            "stopfunction" => function.map(Instruction::Stop),
            "waitkey" => Some(Instruction::WaitForKey),
            "waitfunctionstart" => function.map(Instruction::WaitForStart),
            "waitfunctionstop" => function.map(Instruction::WaitForStop),
            "label" => return nothing,
            "jump" => labels.get(value).copied().map(Instruction::Jump),
            _ => None,
        };
        let refers_to = instruction.as_ref().and_then(Instruction::target);
        let is_wrong = self.has_mistake
            || matches!(instruction, None | Some(Instruction::Blackout(None)))
            || *keyword == "wait" && Number::of(value).is_none();
        let refers_to = refers_to.map(|target| (target, range.clone()));
        Line { refers_to, instruction, is_wrong }
    }
}

fn set_channel(fixture: &str, others: &[Token]) -> Option<Instruction> {
    if others.len() > 3 {
        return None;
    }
    let (mut channel, mut value) = (Number::Fixed(0), Number::Fixed(0));
    for other in others {
        match other.keyword {
            "ch" => channel = Number::of(other.value)?,
            "val" => value = Number::of(other.value)?,
            _ => return None,
        }
    }
    Some(Instruction::SetChannel { fixture: Number::of(fixture)?, channel, value })
}

/// Where a script is that runs.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ScriptRun {
    /// The line that comes next.
    pub next: usize,
    /// How much longer it waits. It goes on with the first tick after that.
    pub wait_ms: Option<u32>,
    pub waits_for: Option<Awaited>,
    /// They stop together with the script.
    pub started: Vec<FunctionId>,
    pub stop_on_exit: bool,
}

/// Something that a script waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Awaited {
    Start(FunctionId),
    Stop(FunctionId),
}

impl Awaited {
    pub fn function(self) -> FunctionId {
        match self {
            Self::Start(id) | Self::Stop(id) => id,
        }
    }
}

impl ScriptRun {
    pub fn new() -> Self {
        Self { next: 0, wait_ms: None, waits_for: None, started: Vec::new(), stop_on_exit: true }
    }

    /// Something has started or stopped.
    pub fn notice(&mut self, event: Awaited) {
        if self.waits_for == Some(event) {
            self.waits_for = None;
            if let Awaited::Stop(id) = event {
                self.started.retain(|&other| other != id);
            }
        }
    }

    /// Whether it still waits after this tick.
    pub fn waits(&mut self, elapsed_ms: u32) -> bool {
        self.wait_ms = self.wait_ms.and_then(|left| left.checked_sub(elapsed_ms));
        self.wait_ms.is_some() || self.waits_for.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_like_in_qlc() {
        // From `Function::stringToSpeed` of QLC+ 4.14.3.
        for (text, expected) in [
            ("1000", 1000),
            ("500ms", 500),
            ("1m30s", 90_000),
            ("1h2m3s4ms", 3_723_004),
            ("1m500ms", 60_500),
            ("1.5", 1500),
            ("2s.03", 2030),
            // It does not know fractions of a unit.
            ("1.5s", 0),
            ("∞", FOREVER),
            ("x", 0),
        ] {
            assert_eq!(milliseconds(text), expected, "{text}");
        }
    }

    #[test]
    fn lines_are_read_like_in_qlc() {
        let program = |name: &str, arguments: &[&str]| {
            let arguments = arguments.iter().map(|&argument| argument.into()).collect();
            Some(Instruction::Run(Program { name: name.into(), arguments }))
        };
        let set = |channel, value| {
            let [fixture, channel, value] = [3, channel, value].map(Number::Fixed);
            Some(Instruction::SetChannel { fixture, channel, value })
        };
        let random = Instruction::Wait(Number::Random(1000, 2000));
        for (line, expected, is_wrong) in [
            ("", None, false),
            ("  // startfunction:1", None, false),
            ("startfunction:7 // the red one", Some(Instruction::Start(FunctionId(7))), false),
            ("  startfunction:7", Some(Instruction::Start(FunctionId(7))), false),
            // The end of the line is missing.
            ("startfunction:7// the red one", None, true),
            // The space is a second argument without a colon.
            ("startfunction:7 ", Some(Instruction::Start(FunctionId(7))), true),
            ("startfunction:red", None, true),
            ("startfunction", None, true),
            ("startfunction:7 ch:1", None, true),
            ("wait:\"random(1s,2s)\"", Some(random), false),
            ("setfixture:3 val:255 ch:4", set(4, 255), false),
            ("setfixture:3 ch:4 val:255 time:100", set(4, 255), true),
            ("setfixture:3 arg:4", None, true),
            ("blackout:maybe", Some(Instruction::Blackout(None)), true),
            ("stoponexit:FALSE", Some(Instruction::StopOnExit(false)), false),
            ("stoponexit:yes", Some(Instruction::StopOnExit(true)), false),
            (
                "systemcommand:open arg:http://localhost/x arg:\"two words\"",
                program("open", &["http://localhost/x", "two words"]),
                false,
            ),
            ("systemcommand:\"a b", None, true),
            ("dance:1", None, true),
        ] {
            let script = Script::new(line);
            assert_eq!(script.instruction(0), expected.as_ref(), "{line}");
            assert_eq!(!script.wrong_lines().is_empty(), is_wrong, "{line}");
        }
    }

    #[test]
    fn limits_of_random_numbers_can_come_in_any_order() {
        assert_eq!(Number::of("random(2s,1s)"), Some(Number::Random(1000, 2000)));
    }

    #[test]
    fn jumps_go_to_the_last_label_of_the_name() {
        let script = Script::new("label:a\r\nlabel:a\njump:a\njump:b");
        assert_eq!(script.instruction(2), Some(&Instruction::Jump(1)));
        assert_eq!(script.wrong_lines(), [4]);
    }

    #[test]
    fn other_numbers_change_nothing_else() {
        let script = Script::new(
            "startfunction:1 // not 1\nsetfixture:\"1\" ch:1 val:1\nwait:1\nstopfunction:2",
        );
        let renumbered = script.renumbered(|id| FunctionId(id.0 + 10), |_| FixtureId(5));
        assert_eq!(
            renumbered.text(),
            "startfunction:11 // not 1\nsetfixture:\"5\" ch:1 val:1\nwait:1\nstopfunction:12"
        );
    }
}
