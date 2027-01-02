use qlcrs_api::IdKind;
use qlcrs_core::{
    Area, Border, Button, ButtonAction, ClickAndGo, Command, Control, CueList, Feedback, Frame,
    Level as SliderLevel, Page, Pages, Part, Show, Signal, Slider, SliderDrives, Solo, Style,
    Trigger, Widget, WidgetId, WidgetKind, console_pages,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::scene::channel_name;
use super::{Fields, fixture_label, label, needed};
use crate::draft::Draft;
use crate::values::{Level, Rgb, from_one, parse, set, split, write};

pub const ADDABLE: [&str; 6] = ["frame", "solo_frame", "button", "slider", "cue_list", "label"];

/// What all widgets have.
const COMMON: [&str; 9] =
    ["caption", "frame", "page", "x", "y", "width", "height", "background", "foreground"];

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CommonFields {
    caption: Option<String>,
    /// The one around it.
    frame: Option<String>,
    page: Option<u32>,
    x: Option<i32>,
    y: Option<i32>,
    width: Option<u32>,
    height: Option<u32>,
    background: Option<Rgb>,
    foreground: Option<Rgb>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FrameFields {
    header: Option<bool>,
    enabled: Option<bool>,
    /// Their names. Without any, the frame has no pages.
    pages: Option<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Toggle,
    Flash,
    Blackout,
    StopAll,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ButtonFields {
    action: Option<Action>,
    function: Option<String>,
    /// In percent.
    level: Option<u8>,
    /// In milliseconds.
    fade_out: Option<u32>,
    key: Option<String>,
    input: Option<InputFields>,
    lights: Option<LightFields>,
}

/// What the pad of a controller shows.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LightFields {
    off: Option<SignalFields>,
    on: Option<SignalFields>,
    elsewhere: Option<SignalFields>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignalFields {
    value: Option<u8>,
    variant: Option<u8>,
}

/// A button or fader of a controller. Both count from 1.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InputFields {
    universe: u32,
    channel: u32,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Level,
    Playback,
    Submaster,
    GrandMaster,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SliderFields {
    mode: Option<Mode>,
    function: Option<String>,
    channels: Option<Vec<ChannelFields>>,
    low: Option<Level>,
    high: Option<Level>,
    value: Option<Level>,
    knob: Option<bool>,
    inverted: Option<bool>,
    percent: Option<bool>,
    key: Option<String>,
    input: Option<InputFields>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelFields {
    fixture: String,
    channel: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CueListFields {
    function: Option<String>,
}

pub fn add(draft: &mut Draft, kind: &str, mut fields: Fields) -> Result<Part, String> {
    let common: CommonFields = parse(split(&mut fields, &COMMON))?;
    // The sizes are those of QLC+.
    let (kind, (width, height)) = match kind {
        "frame" => (WidgetKind::Frame(Frame::default()), (200, 200)),
        "solo_frame" => {
            let solo = Some(Solo::default());
            (WidgetKind::Frame(Frame { solo, ..Frame::default() }), (200, 200))
        }
        "button" => {
            let action = ButtonAction::Toggle { function: None, level: None };
            let button = Button { action, trigger: Trigger::default(), icon: None };
            (WidgetKind::Button(button), (50, 50))
        }
        "slider" => {
            let slider = Slider {
                drives: SliderDrives::Function { function: None, flash: None },
                trigger: Trigger::default(),
                knob: false,
                inverted: false,
                percent: false,
                catch: false,
            };
            (WidgetKind::Slider(slider), (60, 200))
        }
        "cue_list" => (WidgetKind::CueList(CueList::default()), (300, 220)),
        _ => (WidgetKind::Label, (100, 30)),
    };
    let parent = match &common.frame {
        Some(_) => None,
        None => Some(first_page(draft)?),
    };
    let border = match kind {
        WidgetKind::Button(_) | WidgetKind::Label => Border::None,
        _ => Border::Sunken,
    };
    let widget = Widget {
        parent,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area { x: needed(common.x, "x")?, y: needed(common.y, "y")?, width, height },
        style: Style { border, ..Style::default() },
        kind,
    };
    let mut widget = changed(draft, widget, common, fields)?;
    let beside = draft.show.console.values().filter(|other| other.parent == widget.parent);
    widget.layer = beside.map(|other| other.layer.saturating_add(1)).max().unwrap_or(0);
    let id = WidgetId(draft.next_id(IdKind::Widget)?);
    draft.run(vec![Command::PutWidget(id, widget)])?;
    Ok(Part::Widget(id))
}

/// The frame around everything. An empty show gets the one that each project of QLC+ 4 has.
fn first_page(draft: &mut Draft) -> Result<WidgetId, String> {
    if let Some(page) = console_pages(&draft.show.console).first() {
        return Ok(*page);
    }
    let id = WidgetId(draft.next_id(IdKind::Widget)?);
    let page = Widget {
        parent: None,
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::Frame(Frame { show_header: false, ..Frame::default() }),
    };
    draft.run(vec![Command::PutWidget(id, page)])?;
    Ok(id)
}

pub fn change(draft: &mut Draft, id: WidgetId, mut fields: Fields) -> Result<(), String> {
    let common: CommonFields = parse(split(&mut fields, &COMMON))?;
    let widget = draft.show.console[&id].clone();
    let widget = changed(draft, widget, common, fields)?;
    draft.run(vec![Command::PutWidget(id, widget)])
}

fn changed(
    draft: &Draft,
    mut widget: Widget,
    common: CommonFields,
    fields: Fields,
) -> Result<Widget, String> {
    if let Some(frame) = common.frame {
        widget.parent = Some(draft.widget(&frame)?);
    }
    let page = common.page.map(|number| from_one(number, "page")).transpose()?;
    set(&mut widget.page, page);
    set(&mut widget.caption, common.caption);
    set(&mut widget.area.x, common.x);
    set(&mut widget.area.y, common.y);
    set(&mut widget.area.width, common.width);
    set(&mut widget.area.height, common.height);
    set(&mut widget.style.background, common.background.map(|Rgb(colour)| colour));
    set(&mut widget.style.foreground, common.foreground.map(|Rgb(colour)| colour));
    match &mut widget.kind {
        WidgetKind::Frame(frame) => parse::<FrameFields>(fields)?.change(frame),
        WidgetKind::Button(button) => parse::<ButtonFields>(fields)?.change(draft, button)?,
        WidgetKind::Slider(slider) => parse::<SliderFields>(fields)?.change(draft, slider)?,
        WidgetKind::CueList(list) => {
            if let Some(name) = parse::<CueListFields>(fields)?.function {
                list.function = draft.function_or_none(&name)?;
            }
        }
        _ if fields.is_empty() => {}
        _ => return Err(format!("An agent can only change {} here.", COMMON.join(", "))),
    }
    Ok(widget)
}

impl FrameFields {
    fn change(self, frame: &mut Frame) {
        set(&mut frame.show_header, self.header);
        set(&mut frame.enabled, self.enabled);
        let Some(names) = self.pages else { return };
        if names.is_empty() {
            frame.pages = None;
            return;
        }
        let pages = frame.pages.get_or_insert_with(Pages::default);
        pages.pages.resize(names.len(), Page::default());
        for (page, name) in pages.pages.iter_mut().zip(names) {
            page.name = name;
        }
        let last = u16::try_from(pages.pages.len() - 1).unwrap_or(u16::MAX);
        pages.first = pages.first.min(last);
    }
}

impl InputFields {
    fn of(trigger: &Trigger) -> Option<Self> {
        trigger.control.map(|control| Self {
            universe: u32::from(control.universe) + 1,
            channel: control.channel.saturating_add(1),
        })
    }
}

/// The lights of a controller stay as they are.
fn change_trigger(
    trigger: &mut Trigger,
    key: Option<String>,
    input: Option<InputFields>,
) -> Result<(), String> {
    if let Some(key) = key {
        trigger.key = Some(key).filter(|key| !key.is_empty());
    }
    if let Some(input) = input {
        let feedback = trigger.control.map_or_else(Feedback::default, |control| control.feedback);
        let universe = from_one(input.universe, "universe")?;
        let channel = from_one(input.channel, "channel")?;
        trigger.control = Some(Control { universe, channel, feedback });
    }
    Ok(())
}

impl LightFields {
    fn of(Feedback { off, on, elsewhere }: Feedback) -> Self {
        let fields = |Signal { value, variant }| Some(SignalFields { value: Some(value), variant });
        Self { off: fields(off), on: fields(on), elsewhere: fields(elsewhere) }
    }

    fn change(self, feedback: &mut Feedback) {
        let Feedback { off, on, elsewhere } = feedback;
        for (signal, fields) in [(off, self.off), (on, self.on), (elsewhere, self.elsewhere)] {
            let Some(fields) = fields else { continue };
            set(&mut signal.value, fields.value);
            set(&mut signal.variant, fields.variant.map(Some));
        }
    }
}

impl ButtonFields {
    fn change(self, draft: &Draft, button: &mut Button) -> Result<(), String> {
        change_trigger(&mut button.trigger, self.key, self.input)?;
        if let Some(lights) = self.lights {
            let control = button.trigger.control.as_mut();
            lights.change(&mut control.ok_or("`lights` need an `input`.")?.feedback);
        }
        let is_kept = |action| Self::of(button).action == Some(action);
        if let Some(action) = self.action.filter(|action| !is_kept(*action)) {
            let (function, level) = match button.action {
                ButtonAction::Toggle { function, level }
                | ButtonAction::Flash { function, level, .. } => (function, level),
                ButtonAction::Blackout | ButtonAction::StopAll { .. } => (None, None),
            };
            button.action = match action {
                Action::Toggle => ButtonAction::Toggle { function, level },
                Action::Flash => {
                    ButtonAction::Flash { function, level, force: false, on_top: false }
                }
                Action::Blackout => ButtonAction::Blackout,
                Action::StopAll => ButtonAction::StopAll { fade_out: 0 },
            };
        }
        let has_function = self.function.is_some() || self.level.is_some();
        let is_wrong = match button.action {
            ButtonAction::Toggle { .. } | ButtonAction::Flash { .. } => self.fade_out.is_some(),
            ButtonAction::Blackout => has_function || self.fade_out.is_some(),
            ButtonAction::StopAll { .. } => has_function,
        };
        if is_wrong {
            return Err("`function` and `level` are for the actions toggle and flash, and \
                        `fade_out` is for stop_all."
                .into());
        }
        let new = self.function.map(|name| draft.function_or_none(&name)).transpose()?;
        match &mut button.action {
            ButtonAction::Toggle { function, level }
            | ButtonAction::Flash { function, level, .. } => {
                set(function, new);
                set(level, self.level.map(Some));
            }
            ButtonAction::StopAll { fade_out } => set(fade_out, self.fade_out),
            ButtonAction::Blackout => {}
        }
        Ok(())
    }

    /// Without the function, which needs the show for its name.
    fn of(button: &Button) -> Self {
        let (action, level, fade_out) = match button.action {
            ButtonAction::Toggle { level, .. } => (Action::Toggle, level, None),
            ButtonAction::Flash { level, .. } => (Action::Flash, level, None),
            ButtonAction::Blackout => (Action::Blackout, None, None),
            ButtonAction::StopAll { fade_out } => (Action::StopAll, None, Some(fade_out)),
        };
        Self {
            action: Some(action),
            function: None,
            level,
            fade_out,
            key: button.trigger.key.clone(),
            input: InputFields::of(&button.trigger),
            lights: button.trigger.control.map(|control| LightFields::of(control.feedback)),
        }
    }
}

impl SliderFields {
    fn change(self, draft: &Draft, slider: &mut Slider) -> Result<(), String> {
        change_trigger(&mut slider.trigger, self.key, self.input)?;
        set(&mut slider.knob, self.knob);
        set(&mut slider.inverted, self.inverted);
        set(&mut slider.percent, self.percent);
        if let Some(mode) = self.mode.filter(|mode| *mode != Mode::of(slider)) {
            slider.drives = match mode {
                Mode::Level => SliderDrives::Level(SliderLevel {
                    channels: Vec::new(),
                    low: 0,
                    high: 255,
                    value: 0,
                    follows: None,
                    colour: ClickAndGo::default(),
                }),
                Mode::Playback => SliderDrives::Function { function: None, flash: None },
                Mode::Submaster => SliderDrives::Submaster { value: 255 },
                Mode::GrandMaster => SliderDrives::GrandMaster,
            };
        }
        let has_channels = self.channels.is_some() || self.low.is_some() || self.high.is_some();
        let is_wrong = match Mode::of(slider) {
            Mode::Level => self.function.is_some(),
            Mode::Playback => has_channels || self.value.is_some(),
            Mode::Submaster => has_channels || self.function.is_some(),
            Mode::GrandMaster => has_channels || self.function.is_some() || self.value.is_some(),
        };
        if is_wrong {
            return Err(
                "`function` is for the mode playback, `channels`, `low` and `high` are for \
                        level, and `value` is for level and submaster."
                    .into(),
            );
        }
        let value = self.value.map(|level| level.0);
        match &mut slider.drives {
            SliderDrives::Level(level) => {
                if let Some(channels) = self.channels {
                    let channels = channels.iter().map(|ChannelFields { fixture, channel }| {
                        let fixture = draft.fixture(fixture)?;
                        Ok((fixture, draft.channel(fixture, channel)?))
                    });
                    level.channels = channels.collect::<Result<_, String>>()?;
                }
                set(&mut level.low, self.low.map(|level| level.0));
                set(&mut level.high, self.high.map(|level| level.0));
                set(&mut level.value, value);
            }
            SliderDrives::Function { function, .. } => {
                let new = self.function.map(|name| draft.function_or_none(&name)).transpose()?;
                set(function, new);
            }
            SliderDrives::Submaster { value: own } => set(own, value),
            SliderDrives::GrandMaster => {}
        }
        Ok(())
    }

    fn of(show: &Show, slider: &Slider) -> Self {
        let fields = Self {
            mode: Some(Mode::of(slider)),
            knob: Some(slider.knob),
            inverted: Some(slider.inverted),
            percent: Some(slider.percent),
            key: slider.trigger.key.clone(),
            input: InputFields::of(&slider.trigger),
            ..Self::default()
        };
        match &slider.drives {
            SliderDrives::Level(level) => {
                let channels = level.channels.iter().map(|(fixture, channel)| ChannelFields {
                    fixture: fixture_label(show, *fixture),
                    channel: channel_name(show, *fixture, *channel),
                });
                Self {
                    channels: Some(channels.collect()),
                    low: Some(Level(level.low)),
                    high: Some(Level(level.high)),
                    value: Some(Level(level.value)),
                    ..fields
                }
            }
            SliderDrives::Submaster { value } => Self { value: Some(Level(*value)), ..fields },
            SliderDrives::Function { .. } | SliderDrives::GrandMaster => fields,
        }
    }
}

impl Mode {
    fn of(slider: &Slider) -> Self {
        match slider.drives {
            SliderDrives::Level(_) => Self::Level,
            SliderDrives::Function { .. } => Self::Playback,
            SliderDrives::Submaster { .. } => Self::Submaster,
            SliderDrives::GrandMaster => Self::GrandMaster,
        }
    }
}

/// Where it is and what it does, which is enough to plan another layout.
pub fn outline(show: &Show, widget: &Widget) -> Fields {
    const TOLD: [&str; 9] =
        ["frame", "page", "x", "y", "width", "height", "background", "function", "input"];
    let Value::Object(mut fields) = read(show, widget) else { return Fields::default() };
    fields.retain(|name, _| TOLD.contains(&name.as_str()));
    fields
}

pub fn read(show: &Show, widget: &Widget) -> Value {
    let Area { x, y, width, height } = widget.area;
    let mut fields = write(CommonFields {
        caption: Some(widget.caption.clone()),
        frame: widget.parent.map(|id| label(show, Part::Widget(id))),
        page: Some(u32::from(widget.page) + 1),
        x: Some(x),
        y: Some(y),
        width: Some(width),
        height: Some(height),
        background: widget.style.background.map(|colour| Rgb(Some(colour))),
        foreground: widget.style.foreground.map(|colour| Rgb(Some(colour))),
    });
    let function = widget.function().map(|id| label(show, Part::Function(id)));
    let own = match &widget.kind {
        WidgetKind::Frame(frame) => write(FrameFields {
            header: Some(frame.show_header),
            enabled: Some(frame.enabled),
            pages: frame
                .pages
                .as_ref()
                .map(|pages| pages.pages.iter().map(|page| page.name.clone()).collect()),
        }),
        WidgetKind::Button(button) => write(ButtonFields { function, ..ButtonFields::of(button) }),
        WidgetKind::Slider(slider) => {
            write(SliderFields { function, ..SliderFields::of(show, slider) })
        }
        WidgetKind::CueList(_) => write(CueListFields { function }),
        _ => Value::Null,
    };
    if let (Value::Object(fields), Value::Object(mut own)) = (&mut fields, own) {
        fields.append(&mut own);
    }
    fields
}
