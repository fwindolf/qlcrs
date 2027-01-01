use std::collections::VecDeque;
use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::script::{Awaited, Instruction, Line, Number, Program, milliseconds};
use crate::{FixtureId, FunctionId};

/// How much a script can ask for in one tick. After that, it goes on with the next one.
pub(crate) const MOST_REQUESTS: usize = 1000;
/// How many changes of functions can wait for another one. Until there is room, the script waits as well.
pub(crate) const MOST_QUEUED: usize = 1000;

/// A script in JavaScript that runs. It stops when it is dropped.
pub trait RunningScript: fmt::Debug + Send {
    /// What it asks for next, which it waits for until somebody calls [`Self::answer`].
    fn next(&mut self) -> ScriptRequest;
    fn answer(&mut self, answer: ScriptAnswer);
}

/// What the methods of the object `Engine` ask for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ScriptRequest {
    /// It still calculates.
    Nothing,
    /// It is over, with the reason if that is a mistake.
    End(Option<String>),
    Wait {
        ms: u32,
    },
    StopOnExit(bool),
    Start(FunctionId),
    Stop(FunctionId),
    WaitForStart(FunctionId),
    WaitForStop(FunctionId),
    IsRunning(FunctionId),
    Attribute(FunctionId, FunctionAttribute),
    SetAttribute(FunctionId, FunctionAttribute, f64),
    /// The value of a channel before grand master and blackout.
    Channel {
        universe: u32,
        channel: u32,
    },
    SetChannel {
        fixture: FixtureId,
        channel: u32,
        value: u8,
        fade_ms: u32,
    },
    Blackout(bool),
    Bpm(u32),
    Random(i32, i32),
    Run(Program),
}

/// What can be changed of a function while it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FunctionAttribute {
    Level,
    /// QLCrs cannot change it, or QLC+ does not know it either.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ScriptAnswer {
    /// Whether it worked, or whether it is so.
    Bool(bool),
    Number(f64),
}

/// What happens to functions, which waits while the script waits for one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Queued {
    Start { id: FunctionId, stop_on_exit: bool },
    Stop(FunctionId),
    Wait(Awaited),
}

impl Queued {
    pub fn function(self) -> FunctionId {
        match self {
            Self::Start { id, .. } | Self::Stop(id) => id,
            Self::Wait(awaited) => awaited.function(),
        }
    }
}

/// How far a script in JavaScript has come.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct JavaScriptRun {
    /// `None` before it starts. After a restart of the engine, it starts again.
    #[serde(skip)]
    pub script: Option<Box<dyn RunningScript>>,
    #[serde(skip)]
    pub wait_ms: u32,
    #[serde(skip)]
    pub queue: VecDeque<Queued>,
    #[serde(skip)]
    pub waits_for: Option<Awaited>,
    /// Those that stop with the script.
    pub started: Vec<FunctionId>,
    #[serde(skip, default = "yes")]
    pub stop_on_exit: bool,
    /// Its text is over, but it may still wait for a function or hold channels.
    pub has_ended: bool,
    pub holds_channels: bool,
}

fn yes() -> bool {
    true
}

impl JavaScriptRun {
    pub fn new() -> Self {
        Self {
            script: None,
            wait_ms: 0,
            queue: VecDeque::new(),
            waits_for: None,
            started: Vec::new(),
            stop_on_exit: true,
            has_ended: false,
            holds_channels: false,
        }
    }

    pub fn notice(&mut self, event: Awaited) {
        if self.waits_for == Some(event) {
            self.waits_for = None;
            if let Awaited::Stop(id) = event {
                self.started.retain(|&other| other != id);
            }
        }
    }

    /// Forgets the functions that are gone.
    pub fn retain(&mut self, exists: impl Fn(&FunctionId) -> bool) {
        self.started.retain(&exists);
        self.queue.retain(|queued| exists(&queued.function()));
        self.waits_for = self.waits_for.filter(|awaited| exists(&awaited.function()));
    }
}

/// The calls in a script that have a plain number or text where it matters. Others are only known when the
/// script runs.
pub(crate) fn calls(text: &str) -> Vec<Line> {
    const OBJECT: &str = "Engine.";
    let mut lines = Vec::new();
    for (at, _) in code_of(text).match_indices(OBJECT) {
        let at = at + OBJECT.len();
        let Some((method, arguments)) = text[at..].split_once('(') else { break };
        let number = number_at(text, at + method.len() + 1);
        let function = number.clone().map(|(number, _)| FunctionId(number));
        let instruction = match method.trim_end() {
            "startFunction" => function.map(Instruction::Start),
            "stopFunction" => function.map(Instruction::Stop),
            "waitFunctionStart" => function.map(Instruction::WaitForStart),
            "waitFunctionStop" => function.map(Instruction::WaitForStop),
            "isFunctionRunning" | "getFunctionAttribute" | "setFunctionAttribute" => {
                function.map(Instruction::Look)
            }
            "waitTime" => {
                let time = number.as_ref().map(|(number, _)| *number);
                let time = time.or_else(|| string_at(arguments).map(|text| milliseconds(&text)));
                time.map(|time| Instruction::Wait(Number::Fixed(time)))
            }
            "setFixture" => number.as_ref().map(|(fixture, _)| {
                let channel = arguments.split(',').nth(1).and_then(|text| text.trim().parse().ok());
                Instruction::SetChannel {
                    fixture: Number::Fixed(*fixture),
                    channel: channel.map_or(Number::Random(0, u32::MAX), Number::Fixed),
                    value: Number::Random(0, 255),
                }
            }),
            "systemCommand" => string_at(arguments)
                .and_then(|command| Program::from_command(&command))
                .map(Instruction::Run),
            _ => None,
        };
        let Some(instruction) = instruction else { continue };
        let refers_to = instruction.target().zip(number.map(|(_, range)| range));
        lines.push(Line { refers_to, instruction: Some(instruction), is_wrong: false });
    }
    lines
}

/// The script without its comments and the texts in it. Everything else stays in its place.
pub fn code_of(text: &str) -> String {
    let mut code = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end_of = |start: usize, end: &str| {
            rest[start..].find(end).map_or(rest.len(), |at| start + at + end.len())
        };
        let hidden = match first {
            '/' if rest.starts_with("//") => end_of(2, "\n"),
            '/' if rest.starts_with("/*") => end_of(2, "*/"),
            '"' | '\'' | '`' => {
                let mut is_escaped = false;
                let end = rest[1..].find(|letter| {
                    let ends = !is_escaped && letter == first || first != '`' && letter == '\n';
                    is_escaped = letter == '\\' && !is_escaped;
                    ends
                });
                end.map_or(rest.len(), |end| end + 2)
            }
            _ => 0,
        };
        let taken = hidden.max(first.len_utf8());
        match hidden {
            0 => code.push(first),
            // Spaces for the bytes, so that what follows stays where it was.
            _ => {
                let bytes = rest[..hidden].bytes();
                code.extend(bytes.map(|byte| if byte == b'\n' { '\n' } else { ' ' }));
            }
        }
        rest = &rest[taken..];
    }
    code
}

/// The whole number that is the argument at `start`.
fn number_at(text: &str, start: usize) -> Option<(u32, Range<usize>)> {
    let rest = &text[start..];
    let start = start + (rest.len() - rest.trim_start().len());
    let digits = text[start..].find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len() - start);
    let end = start + digits;
    let is_whole = text[end..].trim_start().starts_with([',', ')']);
    Some((text[start..end].parse().ok().filter(|_| is_whole)?, start..end))
}

/// The text in quotes that is the first argument.
fn string_at(arguments: &str) -> Option<String> {
    let mut rest = arguments.trim_start().chars();
    let quote = rest.next().filter(|first| matches!(first, '"' | '\''))?;
    let mut text = String::new();
    while let Some(next) = rest.next() {
        match next {
            '\n' => return None,
            '\\' if rest.clone().next().is_some_and(|c| c == '\\' || c == quote) => {
                text.extend(rest.next());
            }
            _ if next == quote => return Some(text),
            _ => text.push(next),
        }
    }
    None
}
