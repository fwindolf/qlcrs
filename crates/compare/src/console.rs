use std::collections::{BTreeMap, BTreeSet};

use qlcrs_core::{
    Button, ButtonAction, Chaser, Control, CueAction, CueList, DeskAction, DeskLight, DialAction,
    DialFunction, FOREVER, Frame, Function, FunctionId, FunctionKind, MatrixAction, MatrixControl,
    MatrixSetting, PadAction, PadPoint, PadRange, PatternRef, PlayButtons, RunOrder, Show,
    SideFader, Signal, Slider, SliderDrives, Trigger, Widget, WidgetId, WidgetKind, XyPad,
};

use crate::{Error, Step, Timed, any, is_comparable};

/// How many widgets are used per project.
const USES: usize = 150;
/// Ticks between two of them, so that functions still fade. QLC+ repeats the value of a function
/// slider for 5 ticks, and overrides what is done in the meantime.
const PAUSE: usize = 5;
/// How many ticks a flash or blackout lasts.
const HOLD: usize = 6;
/// How many ticks a frame is off.
const OFF: usize = 22;

/// Uses widgets in a random order that is the same in every run. Also returns how many can be used.
pub fn choose_steps(show: &Show, file: &str, qlc4: bool) -> (usize, Vec<Timed>) {
    let ids = unique_ids(file);
    let is_usable = |(id, widget): &(&WidgetId, &Widget)| {
        ids.contains(id) && can_compare(show, **id, widget, qlc4)
    };
    // The reference has no ID for the outermost frame.
    let is_usable =
        |(id, widget): &(&WidgetId, &Widget)| widget.parent.is_some() && is_usable(&(*id, *widget));
    let widgets: Vec<_> = show.console.iter().filter(is_usable).collect();
    let mut steps = Vec::new();
    let mut random = Random(1);
    let mut off_until = BTreeMap::new();
    for use_ in 0..USES * usize::from(!widgets.is_empty()) {
        let at = (use_ + 1) * PAUSE;
        let (&id, widget) = widgets[random.below(widgets.len())];
        let mut add = |after, action| steps.push((at + after, Step::Desk(action)));
        let can_send = |control: &Control| {
            // Everything that listens to it has to be comparable.
            show.console.iter().all(|(other, widget)| {
                let listens = triggers(widget).iter().any(|trigger| {
                    trigger.control.is_some_and(|other| {
                        (other.universe, other.channel) == (control.universe, control.channel)
                    })
                });
                !listens || widgets.iter().any(|(id, _)| *id == other)
            })
        };
        let control = trigger(widget).and_then(|trigger| trigger.control).filter(can_send);
        let input = |value| {
            let control = control?;
            let (universe, channel) = (control.universe, control.channel);
            Some(DeskAction::Input { universe, channel, value })
        };
        match &widget.kind {
            WidgetKind::Label | WidgetKind::Clock(_) | WidgetKind::AudioTriggers(_) => {}
            WidgetKind::Frame(Frame { pages: Some(pages), .. }) if random.below(4) > 0 => {
                add(0, DeskAction::Turn(id, random.below(pages.pages.len()) as u16));
            }
            WidgetKind::Frame(_) => {
                // Turning on a frame inside one that is off confuses the submasters of QLC+.
                let above = |id: &WidgetId| show.console.get(id)?.parent;
                let mut frames = std::iter::successors(above(&id), above);
                if frames.any(|frame| off_until.get(&frame).is_some_and(|until| *until + OFF > at))
                {
                    continue;
                }
                off_until.insert(id, at + OFF);
                add(0, DeskAction::Enable(id, false));
                add(OFF, DeskAction::Enable(id, true));
            }
            WidgetKind::Button(button) => {
                add(0, input(127).unwrap_or(DeskAction::Press(id)));
                add(HOLD, input(0).unwrap_or(DeskAction::Release(id)));
                if button.action == ButtonAction::Blackout {
                    add(2 * HOLD + 1, DeskAction::Press(id));
                }
            }
            WidgetKind::SpeedDial(dial) => {
                // Doubling an endless time gives nonsense in QLC+.
                let is_endless = dial.presets.iter().any(|preset| preset.time == FOREVER);
                let factors = [&dial.double, &dial.halve];
                let mut controls = triggers(widget);
                controls.retain(|trigger| !is_endless || !factors.contains(trigger));
                let controls: Vec<_> = controls
                    .iter()
                    .filter_map(|trigger| trigger.control)
                    .filter(can_send)
                    .collect();
                if !controls.is_empty() && random.below(3) == 0 {
                    let Control { universe, channel, .. } = controls[random.below(controls.len())];
                    let value = [127, 255, random.below(256) as u8][random.below(3)];
                    add(0, DeskAction::Input { universe, channel, value });
                    add(HOLD, DeskAction::Input { universe, channel, value: 0 });
                    continue;
                }
                let presets = dial.presets.len();
                let action = match random.below(10) {
                    0 if !is_endless => DialAction::Double,
                    1 if !is_endless => DialAction::Halve,
                    2 => DialAction::Reset,
                    3 => DialAction::Apply,
                    4 | 5 if presets > 0 => DialAction::Preset(random.below(presets) as u16),
                    6..8 => DialAction::Tap,
                    _ => DialAction::Time([0, 40, 100, 500, 2000][random.below(5)]),
                };
                add(0, DeskAction::Dial(id, action));
                if action == DialAction::Tap {
                    // The next one comes soon, so that both count.
                    add([2, 7, 30][random.below(3)], DeskAction::Dial(id, action));
                }
            }
            WidgetKind::CueList(list) => {
                let crossfades = list.side_fader == SideFader::Crossfade;
                // In QLC+, the crossfader starts cues while the list pauses, and a cue that is skipped
                // to in the middle of a crossfade shows at full.
                let controls = if crossfades { vec![&list.fader] } else { triggers(widget) };
                let controls: Vec<_> = controls
                    .into_iter()
                    .filter_map(|trigger| trigger.control)
                    .filter(can_send)
                    .filter(|_| !crossfades || !cannot_fade(show, list))
                    .collect();
                if !controls.is_empty() && random.below(3) == 0 {
                    let Control { universe, channel, .. } = controls[random.below(controls.len())];
                    let value = [127, 255, random.below(256) as u8][random.below(3)];
                    add(0, DeskAction::Input { universe, channel, value });
                    add(HOLD, DeskAction::Input { universe, channel, value: 0 });
                    continue;
                }
                let count = steps_of(show, list).map_or(0, |(count, _)| count);
                let cue = random.below(count.max(1)) as u32;
                let top = usize::from(list.side_fader.top());
                let action = match random.below(12) {
                    0..2 => CueAction::Play,
                    2 => CueAction::Stop,
                    3..5 => CueAction::Next,
                    5 => CueAction::Previous,
                    6 => CueAction::Select(cue),
                    7 => CueAction::Cue(cue),
                    8 => CueAction::Fade([0, top as u8][random.below(2)]),
                    _ => CueAction::Fade(random.below(top + 1) as u8),
                };
                let action = match (action, list.buttons) {
                    (CueAction::Play, PlayButtons::PlayPause) if crossfades => CueAction::Cue(cue),
                    (CueAction::Stop, PlayButtons::PlayStop) if crossfades => CueAction::Play,
                    (CueAction::Fade(_), _) if crossfades && cannot_fade(show, list) => {
                        CueAction::Next
                    }
                    _ => action,
                };
                let skips = matches!(
                    action,
                    CueAction::Next
                        | CueAction::Previous
                        | CueAction::Cue(_)
                        | CueAction::Select(_)
                );
                if skips && crossfades && !cannot_fade(show, list) {
                    let end = [0, top as u8][random.below(2)];
                    add(0, DeskAction::Cue(id, CueAction::Fade(end)));
                    add(2, DeskAction::Cue(id, action));
                } else {
                    add(0, DeskAction::Cue(id, action));
                }
            }
            WidgetKind::Matrix(matrix) => {
                // See `differs_on_purpose`.
                let is_text = |sets: &MatrixSetting| {
                    matches!(sets, MatrixSetting::Pattern(PatternRef::Text(_), _))
                };
                let setting = |trigger: &Trigger| {
                    let mut controls = matrix.controls.iter();
                    controls.find(|control| control.trigger == *trigger).map(|own| &own.sets)
                };
                let controls = triggers(widget).into_iter().filter_map(|trigger| {
                    let sets = setting(trigger);
                    let is_button =
                        sets.is_some_and(|sets| !matches!(sets, MatrixSetting::Knob(..)));
                    if sets.is_some_and(is_text) {
                        return None;
                    }
                    Some((trigger.control.filter(can_send)?, is_button))
                });
                let controls: Vec<_> = controls.collect();
                let value = [0, 255, random.below(256) as u8][random.below(3)];
                if !controls.is_empty() && random.below(3) == 0 {
                    let (Control { universe, channel, .. }, is_button) =
                        controls[random.below(controls.len())];
                    // QLC+ presses a button again when it is let go. QLCrs does not.
                    let value = if is_button { value.max(1) } else { value };
                    add(0, DeskAction::Input { universe, channel, value });
                    continue;
                }
                let colour = (random.0 >> 40) as u32;
                let action = match random.below(8) {
                    0 => MatrixAction::Colour(random.below(5) as u8, Some(colour)),
                    1..5 if !matrix.controls.is_empty() => {
                        let number = random.below(matrix.controls.len());
                        match matrix.controls[number].sets {
                            MatrixSetting::Knob(..) => MatrixAction::Turn(number as u16, value),
                            ref sets if is_text(sets) => continue,
                            _ => MatrixAction::Press(number as u16),
                        }
                    }
                    _ => {
                        add(0, DeskAction::Move(id, value));
                        continue;
                    }
                };
                add(0, DeskAction::Matrix(id, action));
            }
            WidgetKind::XyPad(pad) => {
                let controls = triggers(widget).into_iter().filter_map(|trigger| trigger.control);
                let controls: Vec<_> = controls.filter(can_send).collect();
                if !controls.is_empty() && random.below(3) == 0 {
                    let Control { universe, channel, .. } = controls[random.below(controls.len())];
                    let value = [0, 255, random.below(256) as u8][random.below(3)];
                    add(0, DeskAction::Input { universe, channel, value });
                    continue;
                }
                let mut place = || [0, 0x8000, 0xffff, random.below(0x10000)][random.below(4)];
                let (x, y) = (place() as f64 / 256.0, place() as f64 / 256.0);
                let mut limits = || {
                    let (a, b) = (random.below(257) as u16, random.below(257) as u16);
                    (a.min(b), a.max(b))
                };
                let range = PadRange { x: limits(), y: limits() };
                let named = named_presets(pad);
                let action = match random.below(8) {
                    0 => PadAction::Narrow(range),
                    1..4 if !named.is_empty() => {
                        PadAction::Preset(named[random.below(named.len())])
                    }
                    _ => PadAction::Move(PadPoint { x, y }),
                };
                add(0, DeskAction::Pad(id, action));
            }
            WidgetKind::Slider(_) => {
                let value = [0, 255, random.below(256) as u8][random.below(3)];
                add(0, input(value).unwrap_or(DeskAction::Move(id, value)));
            }
        }
    }
    steps.sort_by_key(|(at, _)| *at);
    (widgets.len(), steps)
}

/// The IDs that only one widget has. The two programs give the others different new ones.
fn unique_ids(file: &str) -> BTreeSet<WidgetId> {
    let console = file.split_once("<VirtualConsole").map_or("", |(_, console)| console);
    let mut ids = BTreeMap::new();
    for tag in console.split('<') {
        let tag = tag.split('>').next().unwrap_or_default();
        let is_widget = tag.contains(" Caption=\"");
        let id =
            tag.split_once(" ID=\"").and_then(|(_, rest)| rest.split('"').next()?.parse().ok());
        if let Some(id) = id.filter(|_| is_widget) {
            *ids.entry(WidgetId(id)).or_insert(0) += 1;
        }
    }
    ids.into_iter().filter(|(_, count)| *count == 1).map(|(id, _)| id).collect()
}

/// Whether QLC+ cannot crossfade the cues: some that follow each other are the same function, or
/// one is a collection, which it does not dim.
fn cannot_fade(show: &Show, list: &CueList) -> bool {
    match list.function.and_then(|id| show.functions.get(&id)).map(|function| &function.kind) {
        Some(FunctionKind::Chaser(Chaser { steps, .. })) => {
            let next = steps.iter().cycle().skip(1);
            let is_collection = |id| {
                let kind = show.functions.get(&id).map(|function| &function.kind);
                matches!(kind, Some(FunctionKind::Collection(_)))
            };
            steps.iter().zip(next).any(|(step, next)| step.function == next.function)
                || steps.iter().any(|step| is_collection(step.function))
        }
        _ => true,
    }
}

fn can_compare(show: &Show, id: WidgetId, widget: &Widget, qlc4: bool) -> bool {
    let function = widget.function();
    match &widget.kind {
        // The reference would wait for real seconds, or for a microphone.
        WidgetKind::Label | WidgetKind::Clock(_) | WidgetKind::AudioTriggers(_) => false,
        WidgetKind::SpeedDial(dial) => {
            // QLC+ 4 differs in effects and matrices with fades, see `differs_on_purpose`.
            let fades = |entry: &DialFunction| entry.fade_in.is_some() || entry.fade_out.is_some();
            dial.functions.iter().all(|entry| {
                let is_changed = |Function { speed, kind, .. }: &Function| {
                    matches!(kind, FunctionKind::Efx(_) | FunctionKind::Matrix(_))
                        && (fades(entry) || speed.fade_in > 0 || speed.fade_out > 0)
                };
                is_comparable(show, entry.function, qlc4)
                    && !(qlc4 && any(show, entry.function, &is_changed))
            })
        }
        WidgetKind::Matrix(_) => function.is_some_and(|id| is_comparable(show, id, qlc4)),
        WidgetKind::XyPad(pad) => {
            !starts_elsewhere(pad)
                && widget.functions().all(|function| is_comparable(show, function, qlc4))
        }
        WidgetKind::CueList(list) => {
            // Without a next cue, the crossfader of QLC+ dims the current one twice.
            let steps = steps_of(show, list);
            // A chaser without steps runs for one tick in QLC+.
            let has_steps = steps.is_some_and(|(count, _)| count > 0);
            let ends = steps.is_some_and(|(_, order)| order == RunOrder::Once);
            has_steps
                && function.is_some_and(|id| is_comparable(show, id, qlc4))
                && !(ends && list.side_fader == SideFader::Crossfade)
        }
        WidgetKind::Frame(_) => !shares_functions(show, id),
        WidgetKind::Button(Button { action, .. }) => match action {
            // The reference would wait for its own ticks.
            ButtonAction::StopAll { .. } => false,
            ButtonAction::Blackout => true,
            ButtonAction::Toggle { .. } => function.is_some_and(|id| is_comparable(show, id, qlc4)),
            // In QLC+, the flash of a scene that runs does nothing, and then the scene starts anew.
            ButtonAction::Flash { .. } => {
                function.is_some_and(|id| is_comparable(show, id, qlc4) && !can_run(show, id))
            }
        },
        // See "waits for its controller" in the README of `tools/reference`.
        WidgetKind::Slider(Slider { inverted: true, catch: true, .. }) => false,
        WidgetKind::Slider(slider) => match &slider.drives {
            // QLC+ sets the level after the steps of the same tick, which shows when a dial makes
            // steps short.
            SliderDrives::Function { .. } => {
                let has_steps = |function: &Function| {
                    matches!(function.kind, FunctionKind::Chaser(_) | FunctionKind::Sequence(_))
                };
                let has_dial = |id| {
                    any(show, id, &has_steps)
                        && show.console.values().any(|widget| match &widget.kind {
                            WidgetKind::SpeedDial(dial) => {
                                dial.functions.iter().any(|entry| entry.function == id)
                            }
                            _ => false,
                        })
                };
                function.is_some_and(|id| is_comparable(show, id, qlc4) && !has_dial(id))
            }
            // The reference is QLC+ 4, which has no such slider.
            SliderDrives::GrandMaster => false,
            SliderDrives::Level(_) => true,
            SliderDrives::Submaster { .. } => {
                !is_nested(show, id)
                    && !widget.parent.is_some_and(|frame| shares_functions(show, frame))
            }
        },
    }
}

fn steps_of(show: &Show, list: &CueList) -> Option<(usize, RunOrder)> {
    match &show.functions.get(&list.function?)?.kind {
        FunctionKind::Chaser(chaser) => Some((chaser.steps.len(), chaser.timing.order)),
        FunctionKind::Sequence(sequence) => Some((sequence.steps.len(), sequence.timing.order)),
        _ => None,
    }
}

/// Whether anything but a flash button starts the function.
fn can_run(show: &Show, id: FunctionId) -> bool {
    let is_flash = |widget: &Widget| {
        matches!(&widget.kind, WidgetKind::Button(button)
            if matches!(button.action, ButtonAction::Flash { .. }))
    };
    show.functions.values().any(|function| function.children().contains(&id))
        || show.console.values().any(|widget| widget.function() == Some(id) && !is_flash(widget))
}

/// Whether a slider in the frame has a function that other widgets or functions start too. When QLC+ enables or
/// dims the frame, the function gets the level of that slider, even if it is 0.
fn shares_functions(show: &Show, frame: WidgetId) -> bool {
    let is_inside = |id: &WidgetId| {
        let above = |id: &WidgetId| show.console.get(id)?.parent;
        std::iter::successors(above(id), above).any(|above| above == frame)
    };
    show.console.iter().any(|(id, widget)| {
        matches!(widget.kind, WidgetKind::Slider(_))
            && is_inside(id)
            && widget.function().is_some_and(|function| {
                let users = show.console.values().filter(|w| w.function() == Some(function));
                let is_played = |other: &Function| other.children().contains(&function);
                users.count() > 1 || show.functions.values().any(is_played)
            })
    })
}

/// Whether there are other submasters in the frame or in the frames in it. In QLC+, moving one makes
/// it forget the others, or dim everything twice.
fn is_nested(show: &Show, id: WidgetId) -> bool {
    let parent = show.console[&id].parent;
    let is_submaster = |widget: &Widget| {
        matches!(&widget.kind, WidgetKind::Slider(slider)
            if matches!(slider.drives, SliderDrives::Submaster { .. }))
    };
    let is_inside = |widget: &Widget| {
        let above = |id: &WidgetId| show.console.get(id)?.parent;
        std::iter::successors(widget.parent, above).any(|frame| Some(frame) == parent)
    };
    show.console
        .iter()
        .any(|(other, widget)| *other != id && is_submaster(widget) && is_inside(widget))
}

/// Whether a submaster dims the widget.
fn has_submaster(show: &Show, id: WidgetId) -> bool {
    let above = |id: &WidgetId| show.console.get(id)?.parent;
    std::iter::successors(above(&id), above).any(|frame| {
        show.console.values().any(|widget| {
            widget.parent == Some(frame)
                && matches!(&widget.kind, WidgetKind::Slider(slider)
                    if matches!(slider.drives, SliderDrives::Submaster { .. }))
        })
    })
}

/// What the reference program calls it.
pub fn argument(show: &Show, action: &DeskAction) -> Result<String, Error> {
    Ok(match action {
        DeskAction::Press(id) => format!("press:{}", id.0),
        DeskAction::Release(id) => format!("release:{}", id.0),
        DeskAction::Move(id, value) => format!("slide:{}:{value}", id.0),
        DeskAction::Enable(id, on) => format!("enable:{}:{}", id.0, u8::from(*on)),
        DeskAction::Turn(id, page) => format!("page:{}:{page}", id.0),
        DeskAction::Dial(id, action) => match action {
            DialAction::Time(time) => format!("dial:{}:time:{time}", id.0),
            DialAction::Tap => format!("dial:{}:tap", id.0),
            DialAction::Double => format!("dial:{}:double", id.0),
            DialAction::Halve => format!("dial:{}:halve", id.0),
            DialAction::Reset => format!("dial:{}:reset", id.0),
            DialAction::Apply => format!("dial:{}:apply", id.0),
            DialAction::Preset(number) => format!("dial:{}:preset:{number}", id.0),
        },
        DeskAction::Cue(id, action) => match action {
            CueAction::Play => format!("cue:{}:play", id.0),
            CueAction::Stop => format!("cue:{}:stop", id.0),
            CueAction::Next => format!("cue:{}:next", id.0),
            CueAction::Previous => format!("cue:{}:previous", id.0),
            CueAction::Cue(cue) => format!("cue:{}:play:{cue}", id.0),
            CueAction::Select(cue) => format!("cue:{}:select:{cue}", id.0),
            CueAction::Fade(value) => format!("cue:{}:fade:{value}", id.0),
        },
        DeskAction::Matrix(id, action) => match action {
            MatrixAction::Press(number) => format!("matrix:{}:press:{number}", id.0),
            MatrixAction::Turn(number, value) => format!("matrix:{}:turn:{number}:{value}", id.0),
            MatrixAction::Colour(index, colour) => {
                let colour = colour.ok_or("no picker takes a colour away")?;
                format!("matrix:{}:colour:{index}:#{colour:06x}", id.0)
            }
            MatrixAction::Pattern(_) => return Err("the reference has no list of patterns".into()),
        },
        DeskAction::Pad(id, action) => match action {
            PadAction::Move(PadPoint { x, y }) => format!("pad:{}:move:{x}:{y}", id.0),
            PadAction::Narrow(PadRange { x, y }) => {
                format!("pad:{}:area:{}:{}:{}:{}", id.0, x.0, x.1, y.0, y.1)
            }
            PadAction::Preset(number) => {
                let WidgetKind::XyPad(pad) = &show.console[id].kind else { unreachable!() };
                let named = named_presets(pad);
                let place = named.iter().position(|named| named == number);
                format!("pad:{}:preset:{}", id.0, place.ok_or("a preset without a name")?)
            }
        },
        DeskAction::Input { universe, channel, value } => {
            format!("input:{universe}:{channel}:{value}")
        }
        other => return Err(format!("the reference cannot do {other:?}").into()),
    })
}

pub fn read_light(line: &str) -> Result<(isize, DeskLight), Error> {
    let numbers = line.split(' ').map(str::parse).collect::<Result<Vec<isize>, _>>()?;
    let [tick, universe, channel, value, variant] = numbers[..] else {
        return Err(format!("not a light: {line}").into());
    };
    let signal = Signal { value: u8::try_from(value)?, variant: Some(u8::try_from(variant)?) };
    let light =
        DeskLight { universe: u16::try_from(universe)?, channel: u32::try_from(channel)?, signal };
    Ok((tick, light))
}

type Shown = BTreeMap<(u16, u32), (u8, u8)>;

/// A stick that nobody touches.
const STICK_AT_REST: u8 = 127;

/// What the lights of all controllers show in both programs.
pub struct Lights<'a> {
    /// The controls that belong to one widget. With several, the last one to send wins, and the two
    /// programs send in different orders.
    controls: BTreeSet<(u16, u32)>,
    faders: BTreeSet<(u16, u32)>,
    /// The controls for fine values of XY pads, with the fader that they belong to.
    fine: BTreeMap<(u16, u32), (u16, u32)>,
    /// The faders that were moved in this tick.
    moved: Vec<(u16, u32)>,
    /// The sticks that return to the middle.
    relative: BTreeSet<(u16, u32)>,
    /// Those that move their fader on in every tick. QLC+ tells the controller about some of it.
    turning: BTreeSet<(u16, u32)>,
    recorded: std::iter::Peekable<std::slice::Iter<'a, (isize, DeskLight)>>,
    theirs: Shown,
    ours: Shown,
}

impl<'a> Lights<'a> {
    pub fn new(show: &Show, recorded: &'a [(isize, DeskLight)]) -> Self {
        let mut uses = BTreeMap::new();
        for control in show.console.values().flat_map(triggers).filter_map(|t| t.control) {
            *uses.entry((control.universe, control.channel)).or_insert(0) += 1;
        }
        for (&id, widget) in &show.console {
            // In QLC+, function sliders jump to the level that submasters leave them, but not always.
            if matches!(&widget.kind, WidgetKind::Slider(_))
                && widget.function().is_some()
                && has_submaster(show, id)
                && let Some(control) = trigger(widget).and_then(|trigger| trigger.control)
            {
                uses.remove(&(control.universe, control.channel));
            }
            // QLC+ does not tell the controller when a cue moves the side fader.
            if let WidgetKind::CueList(CueList { side_fader: SideFader::Steps, fader, .. }) =
                &widget.kind
                && let Some(control) = fader.control
            {
                uses.remove(&(control.universe, control.channel));
            }
            // It also ignores which values were chosen for the light of the play button.
            if let WidgetKind::CueList(CueList {
                play: Trigger { control: Some(control), .. }, ..
            }) = &widget.kind
                && (control.feedback.off.value, control.feedback.on.value) != (0, 255)
            {
                uses.remove(&(control.universe, control.channel));
            }
            // QLC+ leaves the light of a preset on that is turned off, and never lights one that chooses
            // heads.
            if let WidgetKind::XyPad(pad) = &widget.kind {
                let presets = pad.presets.iter().map(|preset| &preset.trigger);
                let both = [&pad.pan, &pad.tilt];
                let presets = presets.chain(both.into_iter().filter(|_| starts_elsewhere(pad)));
                let others = [&pad.pan_fine, &pad.tilt_fine, &pad.width, &pad.height];
                for control in presets.chain(others).filter_map(|trigger| trigger.control) {
                    uses.remove(&(control.universe, control.channel));
                }
            }
            // QLC+ tells the number of the page only to the button that was used.
            if let WidgetKind::Frame(Frame { pages: Some(pages), .. }) = &widget.kind {
                let turns = [&pages.next, &pages.previous];
                for control in turns.into_iter().filter_map(|trigger| trigger.control) {
                    uses.remove(&(control.universe, control.channel));
                }
            }
            // Without the matrix, for example because its script is missing, there is nothing to show.
            if let WidgetKind::Matrix(matrix) = &widget.kind
                && matrix.function.is_none_or(|function| !show.functions.contains_key(&function))
            {
                for control in triggers(widget).into_iter().filter_map(|trigger| trigger.control) {
                    uses.remove(&(control.universe, control.channel));
                }
            }
            // The lights of the tap button and of the fader follow timers in QLC+.
            if let WidgetKind::SpeedDial(dial) = &widget.kind {
                for control in [&dial.fader, &dial.tap].into_iter().filter_map(|t| t.control) {
                    uses.remove(&(control.universe, control.channel));
                }
            }
            // The reference does not let sliders follow before they are used.
            if let WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) =
                &widget.kind
                && level.follows.is_some()
                && let Some(control) = trigger(widget).and_then(|trigger| trigger.control)
            {
                uses.remove(&(control.universe, control.channel));
            }
        }
        let is_slider = |widget: &&Widget| {
            matches!(widget.kind, WidgetKind::Slider(_) | WidgetKind::CueList(_))
        };
        let faders = show.console.values().filter(is_slider).filter_map(trigger);
        let pads = show.console.values().filter_map(|widget| match &widget.kind {
            WidgetKind::XyPad(pad) => Some([&pad.pan, &pad.tilt]),
            _ => None,
        });
        let matrices = show.console.values().filter_map(|widget| match &widget.kind {
            WidgetKind::Matrix(matrix) => Some(matrix),
            _ => None,
        });
        let knobs = matrices.flat_map(|matrix| {
            let is_knob = |own: &&MatrixControl| matches!(own.sets, MatrixSetting::Knob(..));
            let knobs = matrix.controls.iter().filter(is_knob).map(|own| &own.trigger);
            knobs.chain([&matrix.fader])
        });
        let faders =
            faders.chain(pads.flatten()).chain(knobs).filter_map(|trigger| trigger.control);
        let at =
            |trigger: &Trigger| trigger.control.map(|control| (control.universe, control.channel));
        let fine = show.console.values().filter_map(|widget| match &widget.kind {
            WidgetKind::XyPad(pad) => {
                Some([(&pad.pan_fine, &pad.pan), (&pad.tilt_fine, &pad.tilt)])
            }
            _ => None,
        });
        let fine = fine.flatten().filter_map(|(fine, coarse)| at(fine).zip(at(coarse)));
        let controls = uses.into_iter().filter(|(_, count)| *count == 1);
        let profiles = show.universes.iter().filter_map(|(id, universe)| {
            Some((*id, show.profiles.get(universe.profile.as_ref()?)?))
        });
        let relative = profiles.flat_map(|(universe, profile)| {
            let relative = profile.controls.iter().filter(|(_, control)| control.relative);
            relative.map(move |(&channel, _)| (universe, channel))
        });
        Self {
            controls: controls.map(|(control, _)| control).collect(),
            faders: faders.map(|control| (control.universe, control.channel)).collect(),
            fine: fine.collect(),
            moved: Vec::new(),
            relative: relative.collect(),
            turning: BTreeSet::new(),
            recorded: recorded.iter().peekable(),
            theirs: Shown::new(),
            ours: Shown::new(),
        }
    }

    pub fn take(&mut self, ours: Vec<DeskLight>) {
        self.ours.extend(ours.iter().map(shown));
    }

    /// A moved fader is where it is, whatever it was told before.
    pub fn operated(&mut self, action: &DeskAction) {
        let DeskAction::Input { universe, channel, value } = action else { return };
        let control = (*universe, *channel);
        if self.relative.contains(&control) {
            if *value == STICK_AT_REST {
                self.turning.remove(&control);
            } else {
                self.turning.insert(control);
            }
        }
        let coarse = self.fine.get(&control).copied();
        for (universe, channel) in coarse.into_iter().chain([control]) {
            if self.faders.contains(&(universe, channel)) {
                self.moved.push((universe, channel & 0xffff));
            }
        }
    }

    pub fn compare(&mut self, tick: usize) -> Result<(), Error> {
        while let Some((_, light)) = self.recorded.next_if(|(at, _)| *at <= tick as isize) {
            self.theirs.extend([shown(light)]);
        }
        for fader in self.moved.drain(..).chain(self.turning.iter().copied()) {
            self.theirs.remove(&fader);
        }
        // QLC+ does not light the reset buttons of sliders before they are used.
        let recorded = self.controls.iter().filter_map(|at| Some((at, self.theirs.get(at)?)));
        for (control, theirs) in recorded {
            let ours = self.ours.get(control);
            if ours != Some(theirs) {
                let error =
                    format!("light {control:?} in tick {tick}: QLC+ {theirs:?}, QLCrs {ours:?}");
                return Err(error.into());
            }
        }
        Ok(())
    }
}

fn shown(light: &DeskLight) -> ((u16, u32), (u8, u8)) {
    let DeskLight { universe, channel, signal } = light;
    ((*universe, channel & 0xffff), (signal.value, signal.variant.unwrap_or(0)))
}

fn trigger(widget: &Widget) -> Option<&Trigger> {
    match &widget.kind {
        WidgetKind::Button(button) => Some(&button.trigger),
        WidgetKind::Slider(slider) => Some(&slider.trigger),
        WidgetKind::CueList(list) => Some(&list.fader),
        WidgetKind::Frame(_)
        | WidgetKind::SpeedDial(_)
        | WidgetKind::XyPad(_)
        | WidgetKind::Clock(_)
        | WidgetKind::AudioTriggers(_)
        | WidgetKind::Matrix(_)
        | WidgetKind::Label => None,
    }
}

fn triggers(widget: &Widget) -> Vec<&Trigger> {
    let mut triggers = Vec::from_iter(trigger(widget));
    match &widget.kind {
        WidgetKind::Frame(frame) => {
            triggers.push(&frame.enable);
            if let Some(pages) = &frame.pages {
                triggers.extend([&pages.next, &pages.previous]);
                triggers.extend(pages.pages.iter().map(|page| &page.open));
            }
        }
        WidgetKind::Slider(slider) => match &slider.drives {
            SliderDrives::Level(level) => triggers.extend(&level.follows),
            SliderDrives::Function { flash, .. } => triggers.extend(flash),
            SliderDrives::Submaster { .. } | SliderDrives::GrandMaster => {}
        },
        WidgetKind::SpeedDial(dial) => {
            triggers.extend([&dial.fader, &dial.tap, &dial.double, &dial.halve]);
            triggers.extend([&dial.reset, &dial.apply]);
            triggers.extend(dial.presets.iter().map(|preset| &preset.trigger));
        }
        WidgetKind::CueList(list) => {
            triggers.extend([&list.next, &list.previous, &list.play, &list.stop]);
        }
        WidgetKind::XyPad(pad) => {
            triggers.extend([&pad.pan, &pad.pan_fine, &pad.tilt, &pad.tilt_fine]);
            triggers.extend([&pad.width, &pad.height]);
            triggers.extend(pad.presets.iter().map(|preset| &preset.trigger));
        }
        WidgetKind::Matrix(matrix) => {
            triggers.push(&matrix.fader);
            triggers.extend(matrix.controls.iter().map(|control| &control.trigger));
        }
        WidgetKind::Clock(clock) => triggers.extend([&clock.play, &clock.reset]),
        WidgetKind::AudioTriggers(audio) => triggers.extend([&audio.toggle, &audio.volume]),
        WidgetKind::Button(_) | WidgetKind::Label => {}
    }
    triggers
}

/// QLC+ 4 cannot read the fractions of a place from QLC+ 5, and takes 0.
fn starts_elsewhere(pad: &XyPad) -> bool {
    pad.position.x.fract() != 0.0 || pad.position.y.fract() != 0.0
}

/// The positions of the presets that QLC+ keeps.
fn named_presets(pad: &XyPad) -> Vec<u16> {
    let presets = pad.presets.iter().zip(0..).filter(|(preset, _)| !preset.name.is_empty());
    presets.map(|(_, number)| number).collect()
}

/// SplitMix64.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut random = self.0;
        random = (random ^ random >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        random = (random ^ random >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        random ^= random >> 31;
        (random % limit as u64) as usize
    }
}
