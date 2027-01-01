//! What a browser sends: the commands of QLC+, with `|` between their parts.

use qlcrs_core::{DmxChannel, FunctionId, UNIVERSE_SIZE, WidgetId};

/// Numbers that QLC+ counts from 1 are counted from 0 here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Only our own page asks for it: the whole console now and after every change.
    FollowShow,
    SwitchMode,
    SetChannel(DmxChannel, u8),
    GrandMaster(u8),
    Question(Question),
    SetFunction(FunctionId, bool),
    ResetChannel(DmxChannel),
    ResetUniverse(u16),
    Widget(WidgetId, WidgetCommand),
    AddUser {
        name: String,
        password: String,
        level: i32,
    },
    RemoveUser(String),
    SetUserLevel(String, i32),
}

/// Is answered with the name of the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    IsProjectLoaded,
    FunctionsNumber,
    FunctionsList,
    FunctionType(FunctionId),
    FunctionStatus(FunctionId),
    WidgetsNumber,
    WidgetsList,
    WidgetType(WidgetId),
    WidgetStatus(WidgetId),
    WidgetControls(WidgetId),
    Channels(ChannelRange),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelRange {
    pub universe: u16,
    pub first: u16,
    /// Not more than fit into the universe.
    pub count: u16,
}

/// What it does depends on the kind of widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WidgetCommand {
    Value(u8),
    /// The first and the second button of a cue list.
    Play,
    Stop,
    Next,
    Previous,
    Cue(u32),
    CueNote(u32, String),
    SideFader(u8),
    NextPage,
    PreviousPage,
    Enable(bool),
    ToggleClock,
    ResetClock,
    MatrixFader(u8),
    MatrixPattern(String),
    /// Counted from 0, as 0xRRGGBB.
    MatrixColour(u8, u32),
    MatrixKnob(u32, u8),
    MatrixButton(u32),
}

impl Command {
    /// `None` for what nobody understands, which QLC+ ignores, too.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('|').collect();
        Some(match parts[..] {
            ["QLCRS", "SHOW"] => Self::FollowShow,
            ["QLC+CMD", "opMode", ..] => Self::SwitchMode,
            ["QLC+API", name, ref rest @ ..] => Self::parse_api(name, rest)?,
            ["QLC+AUTH", "ADD_USER", name, password, level, ..] => {
                let (name, password) = (name.into(), password.into());
                Self::AddUser { name, password, level: level.parse().unwrap_or(0) }
            }
            ["QLC+AUTH", "DEL_USER", name, ..] => Self::RemoveUser(name.into()),
            ["QLC+AUTH", "SET_USER_LEVEL", name, level, ..] => {
                Self::SetUserLevel(name.into(), level.parse().unwrap_or(0))
            }
            ["CH", channel, value, ..] => Self::SetChannel(dmx_channel(channel)?, byte(value)?),
            ["GM_VALUE", value, ..] => Self::GrandMaster(byte(value)?),
            [widget, ref rest @ ..] => {
                let command = WidgetCommand::parse(text, rest)?;
                Self::Widget(WidgetId(widget.parse().ok()?), command)
            }
            [] => return None,
        })
    }

    fn parse_api(name: &str, rest: &[&str]) -> Option<Self> {
        let function = || Some(FunctionId(rest.first()?.parse().ok()?));
        let widget = || Some(WidgetId(rest.first()?.parse().ok()?));
        Some(Self::Question(match name {
            "isProjectLoaded" => Question::IsProjectLoaded,
            "getFunctionsNumber" => Question::FunctionsNumber,
            "getFunctionsList" => Question::FunctionsList,
            "getFunctionType" => Question::FunctionType(function()?),
            "getFunctionStatus" => Question::FunctionStatus(function()?),
            "setFunctionStatus" => {
                let runs = rest.get(1)?.parse::<u32>().ok()? != 0;
                return Some(Self::SetFunction(function()?, runs));
            }
            "getWidgetsNumber" => Question::WidgetsNumber,
            "getWidgetsList" => Question::WidgetsList,
            "getWidgetType" => Question::WidgetType(widget()?),
            "getWidgetStatus" => Question::WidgetStatus(widget()?),
            "getWidgetSubIdList" => Question::WidgetControls(widget()?),
            "getChannelsValues" => Question::Channels(ChannelRange::parse(rest)?),
            "sdResetChannel" => return Some(Self::ResetChannel(dmx_channel(rest.first()?)?)),
            "sdResetUniverse" => return Some(Self::ResetUniverse(from_one(rest.first()?)?)),
            _ => return None,
        }))
    }
}

impl ChannelRange {
    /// The universe, the first channel and how many, which is 1 if it is missing.
    fn parse(parts: &[&str]) -> Option<Self> {
        let size = UNIVERSE_SIZE as u16;
        let first = from_one(parts.get(1)?)?;
        let count = parts.get(2).map_or(Some(1), |count| count.parse().ok())?;
        let left = size.checked_sub(first)?;
        Some(Self { universe: from_one(parts.first()?)?, first, count: left.min(count) })
    }
}

impl WidgetCommand {
    fn parse(text: &str, parts: &[&str]) -> Option<Self> {
        let number = |at: usize| parts.get(at)?.parse::<u32>().ok();
        Some(match *parts.first()? {
            "PLAY" => Self::Play,
            "STOP" => Self::Stop,
            "NEXT" => Self::Next,
            "PREV" => Self::Previous,
            "STEP" => Self::Cue(number(1)?),
            // The note can have the character that separates the parts.
            "CUE_STEP_NOTE" => Self::CueNote(number(1)?, text.splitn(4, '|').nth(3)?.into()),
            "CUE_SIDECHANGE" => Self::SideFader(byte(parts.get(1)?)?),
            "NEXT_PG" => Self::NextPage,
            "PREV_PG" => Self::PreviousPage,
            // In spite of its name, 1 enables. The message about the state says the opposite.
            "FRAME_DISABLE" => Self::Enable(*parts.get(1)? == "1"),
            "S" => Self::ToggleClock,
            "R" => Self::ResetClock,
            "MATRIX_SLIDER_CHANGE" => Self::MatrixFader(byte(parts.get(1)?)?),
            "MATRIX_COMBO_CHANGE" => Self::MatrixPattern((*parts.get(1)?).into()),
            "MATRIX_COLOR_CHANGE" => {
                let index = parts.get(1)?.strip_prefix("COLOR_")?.parse::<u8>().ok()?;
                // Some pages also send how opaque it is.
                let colour = parts.get(2)?.parse::<i64>().ok()? & 0xff_ffff;
                Self::MatrixColour(index.checked_sub(1)?, colour as u32)
            }
            "MATRIX_KNOB" => Self::MatrixKnob(number(1)?, byte(parts.get(2)?)?),
            "MATRIX_PUSHBUTTON" => Self::MatrixButton(number(1)?),
            value => Self::Value(byte(value)?),
        })
    }
}

/// A number that is too high counts as the highest one. QLC+ makes 0 out of 256.
fn byte(text: &str) -> Option<u8> {
    Some(text.parse::<i64>().ok()?.clamp(0, 255) as u8)
}

fn from_one(text: &str) -> Option<u16> {
    text.parse::<u16>().ok()?.checked_sub(1)
}

/// The channels of all universes are counted through.
fn dmx_channel(text: &str) -> Option<DmxChannel> {
    text.parse::<u32>().ok()?.checked_sub(1).map(DmxChannel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_the_commands_of_qlc() {
        let widget = |command| Command::Widget(WidgetId(7), command);
        let range = |first, count| ChannelRange { universe: 1, first, count };
        for (text, command) in [
            ("QLC+CMD|opMode", Command::SwitchMode),
            ("CH|513|300", Command::SetChannel(DmxChannel(512), 255)),
            ("GM_VALUE|128", Command::GrandMaster(128)),
            ("QLC+API|setFunctionStatus|3|1", Command::SetFunction(FunctionId(3), true)),
            ("QLC+API|getChannelsValues|2|10", Command::Question(Question::Channels(range(9, 1)))),
            (
                "QLC+API|getChannelsValues|2|511|32",
                Command::Question(Question::Channels(range(510, 2))),
            ),
            ("QLC+API|sdResetUniverse|1", Command::ResetUniverse(0)),
            ("7|255", widget(WidgetCommand::Value(255))),
            ("7|STEP|2", widget(WidgetCommand::Cue(2))),
            ("7|CUE_STEP_NOTE|2|a|b", widget(WidgetCommand::CueNote(2, "a|b".into()))),
            ("7|FRAME_DISABLE|1", widget(WidgetCommand::Enable(true))),
            ("7|MATRIX_COLOR_CHANGE|COLOR_2|255", widget(WidgetCommand::MatrixColour(1, 0xff))),
        ] {
            assert_eq!(Command::parse(text), Some(command), "{text}");
        }
    }

    #[test]
    fn ignores_what_makes_no_sense() {
        for text in [
            "",
            "POLL",
            "7",
            "|",
            "CH|0|1",
            "CH|1",
            "7|nonsense",
            "x|255",
            "7|STEP",
            "7|MATRIX_COLOR_CHANGE|COLOR_0|1",
            "QLC+API",
            "QLC+API|getChannelsValues|0|1",
            "QLC+API|getChannelsValues|1|514",
            "QLC+API|getFunctionType|-1",
            "QLC+IO|INPUT|0",
        ] {
            assert_eq!(Command::parse(text), None, "{text}");
        }
    }
}
