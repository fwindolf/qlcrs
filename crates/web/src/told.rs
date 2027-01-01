//! What browsers are told, in the words of QLC+.

use std::collections::BTreeSet;

use qlcrs_api::Snapshot;
use qlcrs_core::{
    ButtonState, ChannelGroup, Colour, CueState, DeskState, DmxChannel, FixtureId, FunctionId,
    FunctionKind, LiveState, MatrixSetting, PatternRef, PlayButtons, Playing, PresetAction, Show,
    SideFader, Slider, Values, WidgetId, WidgetKind, WidgetState,
};

use crate::command::{ChannelRange, Question};

/// QLC+ gives the first control of an animation widget and the first preset of an XY pad these numbers.
pub const FIRST_MATRIX_CONTROL: u32 = 30;
const FIRST_PRESET: u32 = 16;

/// `None` for the values of channels, which the engine has to be asked for, and for what QLC+ does not
/// answer either. `was_loaded` is whether a project was opened since somebody asked last.
pub fn answer(question: &Question, now: &Snapshot, was_loaded: bool) -> Option<String> {
    let show = &now.show;
    let (name, answer) = match question {
        Question::IsProjectLoaded => ("isProjectLoaded", was_loaded.to_string()),
        Question::FunctionsNumber => ("getFunctionsNumber", show.functions.len().to_string()),
        Question::FunctionsList => {
            let all = show.functions.iter();
            ("getFunctionsList", pairs(all.map(|(id, function)| (id.0, function.name.as_str()))))
        }
        Question::FunctionType(id) => {
            let kind = show.functions.get(id).map_or("Undefined", |function| match function.kind {
                FunctionKind::Scene(_) => "Scene",
                FunctionKind::Collection(_) => "Collection",
                FunctionKind::Chaser(_) => "Chaser",
                FunctionKind::Sequence(_) => "Sequence",
                FunctionKind::Efx(_) => "EFX",
                FunctionKind::Matrix(_) => "RGBMatrix",
                FunctionKind::Timeline(_) => "Show",
                FunctionKind::Audio(_) => "Audio",
                FunctionKind::Video(_) => "Video",
                FunctionKind::Script(_) => "Script",
            });
            ("getFunctionType", kind.into())
        }
        Question::FunctionStatus(id) => {
            let status = match show.functions.contains_key(id) {
                true => running(now.live.active.contains(id)),
                false => "Undefined",
            };
            ("getFunctionStatus", status.into())
        }
        // Without the page that holds them all.
        Question::WidgetsNumber => {
            let all = show.console.values().filter(|widget| !widget.is_page());
            ("getWidgetsNumber", all.count().to_string())
        }
        Question::WidgetsList => {
            let all = show.console.iter().filter(|(_, widget)| !widget.is_page());
            ("getWidgetsList", pairs(all.map(|(id, widget)| (id.0, widget.caption.as_str()))))
        }
        Question::WidgetType(id) => {
            let kind = show.console.get(id).map_or("Unknown", |widget| match &widget.kind {
                WidgetKind::Button(_) => "Button",
                WidgetKind::Slider(_) => "Slider",
                WidgetKind::XyPad(_) => "XYPad",
                WidgetKind::Frame(frame) if frame.solo.is_some() => "Solo frame",
                WidgetKind::Frame(_) => "Frame",
                WidgetKind::SpeedDial(_) => "Speed dial",
                WidgetKind::CueList(_) => "Cue list",
                WidgetKind::Label => "Label",
                WidgetKind::AudioTriggers(_) => "Audio Triggers",
                WidgetKind::Matrix(_) => "Animation",
                WidgetKind::Clock(_) => "Clock",
            });
            ("getWidgetType", format!("{}|{kind}", id.0))
        }
        Question::WidgetStatus(id) => {
            let status = match (show.console.contains_key(id), now.desk.get(id)) {
                (false, _) => String::new(),
                (true, state) => format!("{}|{}", id.0, status(state)),
            };
            ("getWidgetStatus", status)
        }
        Question::WidgetControls(id) => {
            let controls = match &show.console.get(id)?.kind {
                WidgetKind::Matrix(widget) => {
                    let names = widget.controls.iter().map(|control| setting(&control.sets));
                    pairs((FIRST_MATRIX_CONTROL..).zip(names))
                }
                WidgetKind::XyPad(pad) => {
                    let names = pad.presets.iter().map(|preset| match preset.action {
                        PresetAction::Position(_) => "Position",
                        PresetAction::Effect(_) => "EFX",
                        PresetAction::Scene(_) => "Scene",
                        PresetAction::Heads(_) => "FixtureGroup",
                    });
                    pairs((FIRST_PRESET..).zip(names))
                }
                _ => String::new(),
            };
            ("getWidgetSubIdList", controls)
        }
        Question::Channels(_) => return None,
    };
    Some(format!("QLC+API|{name}|{answer}"))
}

fn pairs(all: impl Iterator<Item = (u32, impl AsRef<str>)>) -> String {
    let all = all.map(|(id, name)| format!("{id}|{}", name.as_ref()));
    all.collect::<Vec<_>>().join("|")
}

fn running(runs: bool) -> &'static str {
    if runs { "Running" } else { "Stopped" }
}

fn setting(sets: &MatrixSetting) -> String {
    match sets {
        MatrixSetting::Colour(index, Some(_)) => format!("Color{}", index + 1),
        MatrixSetting::Colour(index, None) => format!("ResetColor{}", index + 1),
        MatrixSetting::Knob(index, _) => format!("Color{}Knob", index + 1),
        MatrixSetting::Pattern(PatternRef::Picture(_), _) => "Image".into(),
        MatrixSetting::Pattern(PatternRef::Text(_), _) => "Text".into(),
        MatrixSetting::Pattern(..) => "Animation".into(),
    }
}

fn status(state: Option<&WidgetState>) -> String {
    match state {
        Some(WidgetState::Button(state)) => button(*state).to_string(),
        Some(WidgetState::Slider { value, .. }) => value.to_string(),
        Some(WidgetState::Matrix(state)) => state.value.to_string(),
        Some(WidgetState::CueList(state)) => match state.playing {
            Playing::Stopped => "STOP".into(),
            Playing::Running | Playing::Paused => format!("PLAY|{}|", cue(state)),
        },
        _ => "0".into(),
    }
}

fn button(state: ButtonState) -> u8 {
    match state {
        ButtonState::Off => 0,
        ButtonState::Elsewhere => 127,
        ButtonState::On => 255,
    }
}

/// The cue that is marked in the list.
fn cue(state: &CueState) -> u32 {
    state.selected.unwrap_or(state.current)
}

/// `values` are those of the fixtures, and `held` those of Simple Desk.
pub fn channels(range: ChannelRange, now: &Snapshot, values: &Values) -> String {
    let mut all = Vec::with_capacity(range.count.into());
    for channel in range.first..range.first + range.count {
        let (fixture, position, kind) = match patched(&now.show, range.universe, channel) {
            Some((fixture, position, kind)) => (Some(fixture), position, kind),
            None => (None, 0, String::new()),
        };
        let held = now.simple_desk.values.get(&DmxChannel::new(range.universe, channel));
        let played = || values.get(&fixture?)?.get(&position).copied();
        let value = held.copied().or_else(played).unwrap_or(0);
        all.push(format!("{}|{value}|{kind}", channel + 1));
    }
    format!("QLC+API|getChannelsValues|{}", all.join("|"))
}

/// The fixture at an address, which of its channels that is, and what kind of channel.
fn patched(show: &Show, universe: u16, channel: u16) -> Option<(FixtureId, u16, String)> {
    show.fixtures.iter().find_map(|(&id, fixture)| {
        let position = channel.checked_sub(fixture.address)?;
        let channels = show.channels(fixture).filter(|_| fixture.universe == universe)?;
        let channel = channels.get(usize::from(position))?;
        let kind = match channel.group {
            ChannelGroup::Intensity => format!("0.#{:06X}", channel.colour.map_or(0, rgb)),
            ChannelGroup::Colour => "1".into(),
            ChannelGroup::Gobo => "2".into(),
            ChannelGroup::Speed => "3".into(),
            ChannelGroup::Pan => "4".into(),
            ChannelGroup::Tilt => "5".into(),
            ChannelGroup::Shutter => "6".into(),
            ChannelGroup::Prism => "7".into(),
            ChannelGroup::Beam => "8".into(),
            ChannelGroup::Effect => "9".into(),
            ChannelGroup::Maintenance => "10".into(),
            ChannelGroup::Nothing => i32::MAX.to_string(),
        };
        Some((id, position, kind))
    })
}

/// 0xRRGGBB as pages write it.
pub fn colour(colour: u32) -> String {
    format!("#{colour:06x}")
}

/// The numbers of QLC+ for these colours.
fn rgb(colour: Colour) -> u32 {
    match colour {
        Colour::Red => 0xff_0000,
        Colour::Green => 0x00_ff00,
        Colour::Blue => 0x00_00ff,
        Colour::Cyan => 0x00_ffff,
        Colour::Magenta => 0xff_00ff,
        Colour::Yellow => 0xff_ff00,
        Colour::Amber => 0xff_7e00,
        Colour::White => 0xff_ffff,
        Colour::Uv => 0x94_00d3,
        Colour::Lime => 0xad_ff2f,
        Colour::Indigo => 0x4b_0082,
    }
}

/// What a change of the running functions or the grand master means.
pub fn live(show: &Show, before: &LiveState, after: &LiveState) -> Vec<String> {
    let set = |live: &LiveState| live.active.iter().copied().collect::<BTreeSet<FunctionId>>();
    let (old, new) = (set(before), set(after));
    let function = |id: &FunctionId, runs| format!("FUNCTION|{}|{}", id.0, running(runs));
    let stopped = old.difference(&new).map(|id| function(id, false));
    let mut messages: Vec<_> = stopped.collect();
    messages.extend(new.difference(&old).map(|id| function(id, true)));
    if before.grand_master != after.grand_master {
        messages.push(grand_master(show, after.grand_master));
    }
    messages
}

pub fn grand_master(show: &Show, value: u8) -> String {
    let shown = match show.grand_master.limits {
        true => format!("{value:03}"),
        false => format!("{:02}%", (f64::from(value) / 255.0 * 100.0 + 0.5) as u8),
    };
    format!("GM_VALUE|{value}|{shown}")
}

/// What a change of some widgets means.
pub fn desk(show: &Show, before: &DeskState, changes: &DeskState) -> Vec<String> {
    let mut after = before.clone();
    after.extend(changes.iter().map(|(id, state)| (*id, state.clone())));
    let mut messages = Vec::new();
    for (&id, state) in changes {
        if let Some(kind) = show.console.get(&id).map(|widget| &widget.kind) {
            widget(id, kind, before.get(&id), state, &mut messages);
        }
    }
    let turned = |(id, state): (&WidgetId, &WidgetState)| match (state, before.get(id)) {
        (
            WidgetState::Frame { enabled, .. },
            Some(WidgetState::Frame { enabled: was_enabled, .. }),
        ) => enabled != was_enabled,
        _ => false,
    };
    if changes.iter().any(turned) {
        // A frame takes along what is in it.
        for &id in show.console.keys() {
            let is_off = is_off(show, &after, id);
            if is_off != self::is_off(show, before, id)
                && let Some(name) = off_message(&show.console[&id].kind)
            {
                messages.push(format!("{}|{name}|{}", id.0, u8::from(is_off)));
            }
        }
    }
    messages
}

/// Whether the widget or a frame around it is turned off.
fn is_off(show: &Show, desk: &DeskState, id: WidgetId) -> bool {
    let around = |id: &WidgetId| show.console.get(id)?.parent;
    std::iter::successors(Some(id), around)
        .any(|id| matches!(desk.get(&id), Some(WidgetState::Frame { enabled: false, .. })))
}

fn off_message(kind: &WidgetKind) -> Option<&'static str> {
    match kind {
        WidgetKind::Frame(_) => Some("FRAME_DISABLE"),
        WidgetKind::Button(_) => Some("BUTTON_DISABLE"),
        WidgetKind::Slider(_) => Some("SLIDER_DISABLE"),
        WidgetKind::Label => Some("LABEL_DISABLE"),
        WidgetKind::CueList(_) => Some("CUE_DISABLE"),
        WidgetKind::Clock(_) => Some("CLOCK_DISABLE"),
        // QLC+ says nothing about these.
        WidgetKind::SpeedDial(_)
        | WidgetKind::XyPad(_)
        | WidgetKind::AudioTriggers(_)
        | WidgetKind::Matrix(_) => None,
    }
}

/// Everything about a widget, if there was nothing `before`.
pub fn widget(
    id: WidgetId,
    kind: &WidgetKind,
    before: Option<&WidgetState>,
    state: &WidgetState,
    messages: &mut Vec<String>,
) {
    let id = id.0;
    match (kind, state) {
        (WidgetKind::Frame(_), WidgetState::Frame { page, .. }) => {
            if !matches!(before, Some(WidgetState::Frame { page: old, .. }) if old == page) {
                messages.push(format!("{id}|FRAME|{page}"));
            }
        }
        (WidgetKind::Button(_), WidgetState::Button(state)) => {
            messages.push(format!("{id}|BUTTON|{}", button(*state)));
        }
        (WidgetKind::Slider(slider), WidgetState::Slider { value, .. }) => {
            messages.push(format!("{id}|SLIDER|{value}|{}", shown(slider, *value)));
        }
        (WidgetKind::AudioTriggers(_), WidgetState::AudioTriggers(state)) => {
            let value = if state.enabled { 255 } else { 0 };
            messages.push(format!("{id}|AUDIOTRIGGERS|{value}"));
        }
        (WidgetKind::Clock(_), WidgetState::Clock(state)) => {
            messages.push(format!("{id}|CLOCK|{}", state.seconds));
        }
        (WidgetKind::CueList(list), WidgetState::CueList(state)) => {
            let before = match before {
                Some(WidgetState::CueList(before)) => Some(before),
                _ => None,
            };
            let differs = |part: fn(&CueState) -> u32| before.map(part) != Some(part(state));
            if differs(cue) {
                messages.push(format!("{id}|CUE|{}", cue(state)));
            }
            if before.is_none_or(|before| before.playing != state.playing) {
                messages.push(format!("{id}|CUE_CHANGE|{}", cue_buttons(list.buttons, state)));
            }
            if before.is_none_or(|before| {
                side_fader(list.side_fader, before) != side_fader(list.side_fader, state)
            }) && let Some(text) = side_fader(list.side_fader, state)
            {
                messages.push(format!("{id}|CUE_SIDECHANGE|{text}"));
            }
        }
        (WidgetKind::Matrix(_), WidgetState::Matrix(state)) => {
            let before = match before {
                Some(WidgetState::Matrix(before)) => Some(before),
                _ => None,
            };
            if before.map(|before| before.value) != Some(state.value) {
                messages.push(format!("{id}|MATRIX_SLIDER|{}", state.value));
            }
            for (at, colour) in state.colours.iter().enumerate() {
                if before.and_then(|before| before.colours.get(at)) != Some(colour) {
                    // QLC+ shows a colour that is not used as black.
                    let colour = self::colour(colour.unwrap_or(0));
                    messages.push(format!("{id}|MATRIX_COLOR_{}|{colour}", at + 1));
                }
            }
            if before.map(|before| &before.pattern) != Some(&state.pattern) {
                messages.push(format!("{id}|MATRIX_COMBO|{}", pattern(&state.pattern)));
            }
        }
        // QLC+ does not show these two in a browser.
        (WidgetKind::SpeedDial(_), WidgetState::SpeedDial { .. })
        | (WidgetKind::XyPad(_), WidgetState::XyPad(_)) => {}
        // The engine only sends states that fit.
        _ => {}
    }
}

/// The name in the list of patterns in QLC+.
pub fn pattern(pattern: &PatternRef) -> &str {
    match pattern {
        PatternRef::Plain => "Plain Color",
        PatternRef::Script(name) => name,
        PatternRef::Text(_) => "Text",
        PatternRef::Picture(_) => "Image",
        PatternRef::Sound => "Audio Spectrum",
    }
}

/// What stands above a slider.
pub fn shown(slider: &Slider, value: u8) -> String {
    if !slider.percent {
        return format!("{value:03}");
    }
    let (low, high) = slider.range();
    let part = f32::from(value.saturating_sub(low)) / f32::from(high.saturating_sub(low).max(1));
    // QLC+ does not round it.
    format!("{:03}%", (part * 100.0) as u8)
}

/// The pictures on the two buttons, and whether each of them blinks.
fn cue_buttons(buttons: PlayButtons, state: &CueState) -> String {
    let paused = u8::from(state.playing == Playing::Paused);
    let first = match (buttons, state.playing) {
        (_, Playing::Stopped) | (PlayButtons::PlayPause, Playing::Paused) => "play",
        (PlayButtons::PlayPause, Playing::Running) => "pause",
        (PlayButtons::PlayStop, Playing::Running | Playing::Paused) => "stop",
    };
    match buttons {
        PlayButtons::PlayPause => format!("player_{first}.png|{paused}|player_stop.png|0"),
        PlayButtons::PlayStop => format!("player_{first}.png|0|player_pause.png|{paused}"),
    }
}

/// The text at both ends of the side fader, the cues there, which end has the current cue, where the fader
/// is, and whether it selects cues.
fn side_fader(kind: SideFader, state: &CueState) -> Option<String> {
    let current = format!("#{}", state.current + 1);
    let fader = state.fader;
    Some(match kind {
        SideFader::None => return None,
        SideFader::Crossfade => {
            let next = state.next.map(|next| format!("#{}", next + 1)).unwrap_or_default();
            let (top, bottom) = match state.current_on_top {
                true => (current, next),
                false => (next, current),
            };
            let (up, down) = (fader, 100_u8.saturating_sub(fader));
            format!("{up}%|{down}%|{top}|{bottom}|{}|{fader}|0", u8::from(state.current_on_top))
        }
        SideFader::Steps => {
            format!("{}|||{current}|1|{fader}|1", 255 - fader)
        }
    })
}
