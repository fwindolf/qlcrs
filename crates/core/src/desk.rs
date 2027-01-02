use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::clock::ClockRun;
use crate::console::{Elsewhere, GrandMaster, Solo, console_pages};
use crate::cue::{CueState, Playing};
use crate::dial::Dial;
use crate::matrix_widget::use_matrix;
use crate::pad::Pad;
use crate::playback::{Playback, RunEvent};
use crate::profile::Handling;
use crate::triggers::{BarSignal, TriggersRun};
use crate::{
    AudioTriggers, Button, ButtonAction, ClickAndGo, Clock, ClockAction, ClockKind, ClockState,
    Colour, Console, Control, CueAction, CueList, DialAction, FOREVER, FixtureId, Frame,
    FunctionId, Level, Levels, Listener, ListenerId, LiveAction, MatrixAction, MatrixSetting,
    MatrixState, MatrixWidget, PadAction, PadState, Show, SideFader, Signal, Slider, SliderDrives,
    SpeedDial, Trigger, TriggersState, Widget, WidgetId, WidgetKind, XyPad,
};

/// Uses the console, with the mouse, a key or a controller. Like a [`LiveAction`], it is not an
/// edit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeskAction {
    /// Presses a button, or the flash button of a slider.
    Press(WidgetId),
    Release(WidgetId),
    /// Moves a slider, or sets how much of the input audio triggers get, in percent.
    Move(WidgetId, u8),
    /// Picks a colour, 0xRRGGBB, for a slider with a colour picker.
    Pick(WidgetId, u32),
    /// Lets a slider follow its channels again.
    LetGo(WidgetId),
    /// Turns a frame and everything in it on or off, or audio triggers.
    Enable(WidgetId, bool),
    /// Opens a page of a frame.
    Turn(WidgetId, u16),
    /// Uses a speed dial.
    Dial(WidgetId, DialAction),
    /// Uses a cue list.
    Cue(WidgetId, CueAction),
    /// Uses an XY pad.
    Pad(WidgetId, PadAction),
    /// Uses a clock.
    Clock(WidgetId, ClockAction),
    /// Changes the matrix of a matrix widget. [`Self::Move`] is for its fader.
    Matrix(WidgetId, MatrixAction),
    /// Opens a page of the console, see [`Widget::is_page`].
    OpenPage(WidgetId),
    /// A button or fader of a controller was used. Like in QLC+ 5, it only counts on the open page, or opens
    /// another one.
    Input {
        universe: u16,
        channel: u32,
        value: u8,
    },
    /// In the notation of [`Trigger::key`].
    Key {
        key: String,
        down: bool,
        /// The page of the console that is shown where the key was pressed. Without it, the open one counts.
        /// Like in QLC+ 5, pressing the key only counts there. Letting go ends what it was pressed on.
        page: Option<WidgetId>,
    },
}

/// What a widget shows right now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetState {
    Frame {
        enabled: bool,
        page: u16,
        /// Whether this page of the console is open. Always true for frames that are no page.
        #[serde(default)]
        open: bool,
    },
    Button(ButtonState),
    Slider {
        value: u8,
        /// It was moved, so it no longer follows its channels.
        holds: bool,
        /// The colour that was picked, 0xRRGGBB.
        colour: Option<u32>,
    },
    SpeedDial {
        /// In milliseconds. Can be [`FOREVER`](crate::FOREVER).
        time: u32,
        /// How often the time is doubled, or halved if it is negative.
        doublings: i8,
        /// Its functions have got its time. Until then, the dial only shows it.
        applied: bool,
    },
    CueList(CueState),
    XyPad(PadState),
    Clock(ClockState),
    AudioTriggers(TriggersState),
    Matrix(MatrixState),
}

impl WidgetState {
    /// Whether a widget that only one of two consoles has gets this state again after the other one was in use.
    /// Everything else follows what plays, or begins anew.
    pub fn comes_back(&self, widget: &Widget) -> bool {
        match (self, &widget.kind) {
            (Self::Frame { .. }, WidgetKind::Frame(_)) => true,
            (Self::Slider { .. }, WidgetKind::Slider(slider)) => {
                matches!(slider.drives, SliderDrives::Level(_) | SliderDrives::Submaster { .. })
            }
            _ => false,
        }
    }
}

/// Lets the console open as it was left, like QLC+ does when it saves. A file of QLC+ 5 would lose what QLCrs does
/// not know of its speed dials and XY pads, so these stay as they are there.
pub fn leave_console(console: &mut Console, desk: &DeskState, for_qlc5: bool) {
    for (id, widget) in console {
        match (&mut widget.kind, desk.get(id)) {
            (WidgetKind::Slider(slider), Some(&WidgetState::Slider { value: now, .. })) => {
                match &mut slider.drives {
                    // One that follows its channels would hold them when QLC+ 5 opens the file.
                    SliderDrives::Level(level) if level.follows.is_none() => level.value = now,
                    SliderDrives::Submaster { value } => *value = now,
                    _ => {}
                }
            }
            (WidgetKind::XyPad(pad), Some(WidgetState::XyPad(now))) if !for_qlc5 => {
                // The file only has whole numbers.
                pad.position.x = now.position.x.trunc();
                pad.position.y = now.position.y.trunc();
                pad.range = now.range;
            }
            (WidgetKind::Frame(frame), Some(&WidgetState::Frame { enabled, page, .. })) => {
                frame.enabled = enabled;
                if let Some(pages) = &mut frame.pages {
                    pages.first = page;
                }
            }
            (WidgetKind::SpeedDial(dial), Some(&WidgetState::SpeedDial { time, .. }))
                if !for_qlc5 =>
            {
                dial.time = time;
            }
            (WidgetKind::Clock(clock), Some(WidgetState::Clock(now))) => {
                clock.enabled = now.enabled
            }
            _ => {}
        }
    }
}

/// What the widgets of the console that is not in use will show as soon as it is. `fresh` is what they show in a
/// show that was just opened, `left` how those were left that are only in that one, and `plays` tells which
/// functions run.
pub fn desk_after_change_over(
    show: &Show,
    fresh: &DeskState,
    now: &DeskState,
    left: &DeskState,
    plays: impl Fn(FunctionId) -> bool,
) -> DeskState {
    let Some(spare) = &show.spare else { return DeskState::new() };
    let mut desk = fresh.clone();
    for (id, widget) in &spare.widgets {
        let state = match show.console.get(id) {
            Some(old) if goes_on(old, widget) => now.get(id),
            Some(_) => None,
            None => left.get(id).filter(|state| state.comes_back(widget)),
        };
        if let Some(state) = state {
            desk.insert(*id, state.clone());
        } else if let WidgetKind::Button(button) = &widget.kind
            && let ButtonAction::Toggle { function: Some(function), .. } = button.action
            && plays(function)
        {
            desk.insert(*id, WidgetState::Button(ButtonState::Elsewhere));
        }
    }
    desk
}

/// Whether the widget keeps its state when it is changed like this.
fn goes_on(old: &Widget, new: &Widget) -> bool {
    match (&old.kind, &new.kind) {
        (WidgetKind::Frame(_), WidgetKind::Frame(_)) => true,
        (WidgetKind::Button(old), WidgetKind::Button(new)) => old.action.does_same(&new.action),
        (WidgetKind::Slider(old), WidgetKind::Slider(new)) => {
            std::mem::discriminant(&old.drives) == std::mem::discriminant(&new.drives)
        }
        (old, new) => old == new,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonState {
    #[default]
    Off,
    On,
    /// Its function runs, but something else started it.
    Elsewhere,
}

/// The state of every widget that has one.
pub type DeskState = BTreeMap<WidgetId, WidgetState>;

/// How a button of a controller has to be lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeskLight {
    pub universe: u16,
    pub channel: u32,
    pub signal: Signal,
}

/// What an encoder or a relative control of a controller does to a widget.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Turn {
    universe: u16,
    channel: u32,
    /// Whether it is a relative control, which returns to the middle, and not an encoder.
    returns: bool,
    /// What it sent last.
    input: u8,
    /// The direction of the last step.
    up: bool,
    /// Where it has moved the widget.
    at: f64,
    /// What the widget got last.
    sent: u8,
    /// Where the widget was after that.
    before: u8,
}

impl Turn {
    fn source(&self) -> (u16, u32) {
        (self.universe, self.channel)
    }

    /// Takes the next value of an encoder.
    fn take(&mut self, value: u8) {
        match value.cmp(&self.input) {
            Ordering::Greater => self.up = true,
            Ordering::Less => self.up = false,
            Ordering::Equal => {}
        }
        self.input = value;
    }

    /// Goes on from where something else has moved the widget.
    fn follow(&mut self, shown: u8) {
        if shown != self.before {
            self.at = f64::from(shown);
            self.before = shown;
            self.sent = shown;
        }
    }
}

/// Relative controls move their widgets this often, in milliseconds.
const TURN_INTERVAL: i64 = 50;
/// What a relative control sends in the middle.
const REST: u8 = 127;

/// A fader of a controller that is this close to a slider catches it.
const CATCH_DISTANCE: i16 = 4;

/// Whether a fader that moves from one value to the other reaches or passes this one.
fn has_reached(goal: u8, last: u8, new: u8) -> bool {
    let distance = |value: u8| i16::from(value) - i16::from(goal);
    let (last, new) = (distance(last), distance(new));
    !(last < -CATCH_DISTANCE && new < -CATCH_DISTANCE
        || last > CATCH_DISTANCE && new > CATCH_DISTANCE)
}

/// Whether the control moves something in this widget, and does not press it.
fn is_fader(kind: &WidgetKind, is_used: &dyn Fn(&Trigger) -> bool) -> bool {
    match kind {
        WidgetKind::Slider(slider) => is_used(&slider.trigger),
        WidgetKind::CueList(list) => {
            list.side_fader != SideFader::None
                && !cue_buttons(list).iter().any(|(trigger, _)| is_used(trigger))
        }
        WidgetKind::SpeedDial(dial) => is_used(&dial.fader) && !is_used(&dial.tap),
        WidgetKind::AudioTriggers(triggers) => is_used(&triggers.volume),
        WidgetKind::Matrix(matrix) => {
            let mut controls = matrix.controls.iter();
            is_used(&matrix.fader)
                || controls.any(|control| {
                    is_used(&control.trigger) && matches!(control.sets, MatrixSetting::Knob(..))
                })
        }
        WidgetKind::XyPad(pad) => {
            [&pad.pan, &pad.tilt, &pad.width, &pad.height].into_iter().any(is_used)
        }
        WidgetKind::Label | WidgetKind::Frame(_) | WidgetKind::Button(_) | WidgetKind::Clock(_) => {
            false
        }
    }
}

/// The console with what is needed in every tick already looked up.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    /// With the lights of the input profiles, where a control has none of its own.
    pub console: Console,
    /// The controls whose values are not taken as they are, by universe and channel.
    handling: BTreeMap<(u16, u32), Handling>,
    /// The buttons and sliders of each function.
    by_function: BTreeMap<FunctionId, Vec<WidgetId>>,
    /// Sliders that follow their channels.
    followers: Vec<WidgetId>,
    blackouts: Vec<WidgetId>,
    /// Speed dials that a controller taps, so its button has to blink.
    blinking: Vec<WidgetId>,
    all_cue_lists: Vec<WidgetId>,
    pads: Vec<WidgetId>,
    clocks: Vec<WidgetId>,
    triggers: Vec<WidgetId>,
    /// Sliders that are the grand master.
    masters: Vec<WidgetId>,
    pub grand_master: GrandMaster,
    /// The widgets of the console that is not in use.
    spare: BTreeSet<WidgetId>,
}

impl Layout {
    pub fn has_clocks(&self) -> bool {
        !self.clocks.is_empty()
    }

    pub fn new(show: &Show) -> Self {
        let mut layout = Self {
            console: show.console.clone(),
            grand_master: show.grand_master,
            spare: show.spare.iter().flat_map(|spare| spare.widgets.keys().copied()).collect(),
            ..Self::default()
        };
        let profiles = show.universes.iter().filter_map(|(&id, universe)| {
            Some((id, show.profiles.get(universe.profile.as_ref()?)?))
        });
        let profiles = BTreeMap::from_iter(profiles);
        if !profiles.is_empty() {
            for trigger in layout.console.values_mut().flat_map(Widget::triggers_mut) {
                if let Some(control) = &mut trigger.control
                    && let Some(profile) = profiles.get(&control.universe)
                {
                    control.feedback = profile.feedback(control);
                }
            }
        }
        for (id, profile) in profiles {
            let handling = profile.handling();
            layout.handling.extend(handling.map(|(channel, handling)| ((id, channel), handling)));
        }
        let console = &show.console;
        for (&id, widget) in console {
            if let Some(function) = widget.function() {
                layout.by_function.entry(function).or_default().push(id);
            }
            if level_of(console, id).is_some_and(|level| level.follows.is_some()) {
                layout.followers.push(id);
            }
            if let WidgetKind::Button(Button { action: ButtonAction::Blackout, .. }) = widget.kind {
                layout.blackouts.push(id);
            }
            if let WidgetKind::Slider(Slider { drives: SliderDrives::GrandMaster, .. }) =
                widget.kind
            {
                layout.masters.push(id);
            }
            if let WidgetKind::CueList(_) = widget.kind {
                layout.all_cue_lists.push(id);
            }
            if let WidgetKind::Clock(_) = widget.kind {
                layout.clocks.push(id);
            }
            if let WidgetKind::AudioTriggers(_) = widget.kind {
                layout.triggers.push(id);
            }
            if let WidgetKind::XyPad(_) = widget.kind {
                layout.pads.push(id);
            }
            if let WidgetKind::SpeedDial(SpeedDial {
                tap: Trigger { control: Some(_), .. }, ..
            }) = widget.kind
            {
                layout.blinking.push(id);
            }
        }
        layout
    }

    fn toggles(&self, function: FunctionId) -> impl Iterator<Item = WidgetId> {
        self.users(function, |kind| {
            matches!(kind, WidgetKind::Button(button)
                if matches!(button.action, ButtonAction::Toggle { .. }))
        })
    }

    fn sliders(&self, function: FunctionId) -> impl Iterator<Item = WidgetId> {
        self.users(function, |kind| matches!(kind, WidgetKind::Slider(_)))
    }

    /// The functions that cue lists play.
    pub fn cued_functions(&self) -> impl Iterator<Item = FunctionId> {
        self.all_cue_lists.iter().filter_map(|id| self.console.get(id)?.function())
    }

    fn cue_lists(&self, function: FunctionId) -> impl Iterator<Item = WidgetId> {
        self.users(function, |kind| matches!(kind, WidgetKind::CueList(_)))
    }

    fn matrices(&self, function: FunctionId) -> impl Iterator<Item = WidgetId> {
        self.users(function, |kind| matches!(kind, WidgetKind::Matrix(_)))
    }

    fn users(
        &self,
        function: FunctionId,
        is_wanted: fn(&WidgetKind) -> bool,
    ) -> impl Iterator<Item = WidgetId> {
        let widgets = self.by_function.get(&function).into_iter().flatten().copied();
        widgets.filter(move |id| is_wanted(&self.console[id].kind))
    }
}

/// The console in use. It works without a window, so controllers do too.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Desk {
    state: DeskState,
    /// How widgets were left that are only in the console that is not in use, see [`WidgetState::comes_back`].
    #[serde(default)]
    resting: DeskState,
    /// By frame: the values of the submasters in it.
    submasters: BTreeMap<WidgetId, BTreeMap<WidgetId, u8>>,
    /// By frame: what the submasters around it made of its level when it was last on.
    reached: BTreeMap<WidgetId, f64>,
    /// Function sliders that were moved since the last tick.
    moved: BTreeSet<WidgetId>,
    /// The level of its function that a slider has taken note of.
    seen: BTreeMap<WidgetId, f64>,
    /// Where sliders were before they were flashed.
    before_flash: BTreeMap<WidgetId, u8>,
    /// Which clients hold each button or slider that flashes. Controllers are not among them: like in QLC+,
    /// letting go of a flash ends it, so the mouse still can when a controller never does.
    #[serde(skip)]
    flashed_by: BTreeMap<WidgetId, BTreeSet<u64>>,
    /// What the fader of the controller sent last.
    last_input: BTreeMap<WidgetId, u8>,
    /// Where faders are that moved without the show, see [`Self::keep_out`]. Without a widget, it is the
    /// grand master.
    #[serde(skip)]
    kept_out: BTreeMap<(Option<WidgetId>, (u16, u32)), u8>,
    /// The values of the channels that a slider follows.
    followed: BTreeMap<WidgetId, u8>,
    dials: BTreeMap<WidgetId, Dial>,
    #[serde(default)]
    pads: BTreeMap<WidgetId, Pad>,
    #[serde(default)]
    clocks: BTreeMap<WidgetId, ClockRun>,
    #[serde(default)]
    triggers: BTreeMap<WidgetId, TriggersRun>,
    /// What the controls for the buttons of cue lists, clocks and audio triggers sent last, see [`Self::is_press`].
    #[serde(default)]
    pressed: BTreeMap<WidgetId, [u8; 4]>,
    /// Counts what clients and controllers do.
    #[serde(skip)]
    actions: u32,
    /// The functions that buttons have started since the last tick, and with which action.
    #[serde(skip)]
    fresh: BTreeMap<FunctionId, u32>,
    /// Those of them that a later action has stopped again in a solo frame. That they have started must not
    /// stop what was pressed after them. In QLC+ it does, and it must when one control presses both buttons.
    #[serde(skip)]
    overtaken: BTreeSet<FunctionId>,
    /// What each key that is down was pressed on, because the page can change meanwhile. Each client has
    /// a keyboard of its own.
    #[serde(skip)]
    held_keys: BTreeMap<(Option<u64>, String), BTreeSet<WidgetId>>,
    /// The same for the controls of controllers, by universe and channel.
    #[serde(skip)]
    held_controls: BTreeMap<(u16, u32), BTreeSet<WidgetId>>,
    /// The encoders and relative controls that were used.
    #[serde(default)]
    turns: BTreeMap<WidgetId, Vec<Turn>>,
    /// The speed dials whose tap button is lit.
    #[serde(skip)]
    lit: BTreeSet<WidgetId>,
    /// What the controllers show. A widget can have several controls, which are counted.
    #[serde(skip)]
    lights: BTreeMap<(WidgetId, usize), DeskLight>,
    /// The faders of controllers that were moved by hand since the last [`Self::take_moved`].
    #[serde(skip)]
    by_hand: BTreeMap<(u16, u32), Signal>,
    /// What the fader of the grand master shows, see [`GrandMaster::control`].
    #[serde(skip)]
    master_light: Option<DeskLight>,
    /// The widgets whose lights may have to change.
    #[serde(skip)]
    stale: BTreeSet<WidgetId>,
    /// The widgets that show something else than at the last [`Self::take_changes`].
    #[serde(skip)]
    changed: BTreeSet<WidgetId>,
    /// The audio triggers whose levels nobody has taken yet, see [`Self::take_levels`].
    #[serde(skip)]
    heard: BTreeSet<WidgetId>,
}

impl Desk {
    pub fn state(&self) -> &DeskState {
        &self.state
    }

    /// `by` is the client that does it, if it is one.
    pub fn act(
        &mut self,
        layout: &Layout,
        playback: &mut Playback,
        by: Option<u64>,
        action: DeskAction,
    ) {
        let console = &layout.console;
        self.actions = self.actions.wrapping_add(1);
        match action {
            DeskAction::Input { universe, channel, value } => {
                self.input(layout, playback, (universe, channel), value);
            }
            DeskAction::Key { key, down, page } => {
                if down {
                    self.press_key(console, playback, by, key, page);
                } else {
                    self.let_go_of_key(console, playback, by, key);
                }
            }
            DeskAction::Enable(id, enabled) if self.triggers.contains_key(&id) => {
                if self.is_usable(console, id) {
                    self.listen(console, playback, id, enabled);
                }
            }
            DeskAction::Enable(id, enabled) => {
                if self.is_reachable(console, id) {
                    self.enable(console, playback, id, enabled);
                }
            }
            DeskAction::OpenPage(id) => self.open(console, id),
            DeskAction::Turn(id, page) => {
                if self.is_reachable(console, id) {
                    self.turn(console, id, page);
                }
            }
            // Whatever was held has to end, also when its frame was turned off in the meantime.
            DeskAction::Release(id) => self.release(console, playback, by, id),
            DeskAction::Press(id)
            | DeskAction::Move(id, _)
            | DeskAction::Pick(id, _)
            | DeskAction::LetGo(id)
            | DeskAction::Dial(id, _)
            | DeskAction::Cue(id, _)
            | DeskAction::Pad(id, _)
            | DeskAction::Clock(id, _)
            | DeskAction::Matrix(id, _)
                if !self.is_usable(console, id) => {}
            DeskAction::Press(id) => self.press(console, playback, by, id),
            DeskAction::Move(id, value) if self.triggers.contains_key(&id) => {
                self.set_input_volume(id, value);
            }
            DeskAction::Move(id, value) => self.slide(console, playback, id, value),
            DeskAction::Pick(id, colour) => {
                if let Some(Level { low, high, .. }) = level_of(console, id) {
                    if let Some(&WidgetState::Slider { value, holds, .. }) = self.state.get(&id) {
                        self.set(id, WidgetState::Slider { value, holds, colour: Some(colour) });
                    }
                    // Halfway is the colour itself. Above it gets lighter, and below darker.
                    self.slide(console, playback, id, scale(128, *low, *high));
                }
            }
            DeskAction::LetGo(id) => self.let_go(playback, id),
            DeskAction::Dial(id, action) => self.dial(console, playback, id, action),
            DeskAction::Cue(id, action) => self.cue(console, playback, id, action),
            DeskAction::Matrix(id, action) => self.change_matrix(console, playback, id, &action),
            DeskAction::Clock(id, action) => self.use_clock(console, playback, id, action),
            DeskAction::Pad(id, action) => {
                self.use_pad(console, id, |own, pad| own.act(id, pad, playback, action));
            }
        }
    }

    /// Hands the levels of moved sliders on, so that they count in this tick.
    pub fn before_tick(&mut self, layout: &Layout, playback: &mut Playback, elapsed_ms: u32) {
        let console = &layout.console;
        let now = playback.now();
        let before = (now - i64::from(elapsed_ms)).div_euclid(TURN_INTERVAL);
        for _ in before..now.div_euclid(TURN_INTERVAL) {
            self.keep_turning(layout, playback);
        }
        for &id in &layout.clocks {
            if let (Some(clock), Some(run)) = (clock(console, id), self.clocks.get_mut(&id)) {
                run.tick(clock, playback, elapsed_ms, playback.is_operating());
                let state = run.state(clock);
                self.set(id, WidgetState::Clock(state));
            }
        }
        self.write_levels(layout, playback);
        for id in self.moved.clone() {
            if self.value(id) > 0 {
                self.pass_level_on(console, playback, id);
            }
        }
    }

    pub fn after_tick(&mut self, layout: &Layout, playback: &mut Playback) {
        let console = &layout.console;
        self.follow_master(layout, playback);
        self.fresh.clear();
        let overtaken = std::mem::take(&mut self.overtaken);
        for event in playback.take_run_events() {
            let playing = match event {
                RunEvent::Started(function) => Some((function, Playing::Running)),
                RunEvent::Ended(function) => Some((function, Playing::Stopped)),
                RunEvent::Step(..) => None,
            };
            if let Some((function, playing)) = playing {
                for id in layout.cue_lists(function) {
                    if let Some(&WidgetState::CueList(state)) = self.state.get(&id) {
                        self.set(id, WidgetState::CueList(CueState { playing, ..state }));
                    }
                }
            }
            match event {
                RunEvent::Started(function) => {
                    for id in layout.toggles(function) {
                        if self.button(id) == ButtonState::Off {
                            self.set_button(id, ButtonState::Elsewhere);
                        }
                        if !overtaken.contains(&function) {
                            self.starting(console, playback, id, Some(function), 1.0);
                        }
                    }
                }
                RunEvent::Ended(function) => {
                    for id in layout.toggles(function) {
                        self.set_button(id, ButtonState::Off);
                    }
                    for id in layout.sliders(function) {
                        if !self.moved.contains(&id) {
                            self.set_value(id, 0);
                            self.seen.remove(&id);
                        }
                    }
                    for id in layout.matrices(function) {
                        self.set_value(id, 0);
                    }
                }
                RunEvent::Step(function, step) => {
                    for id in layout.cue_lists(function) {
                        if let Some(list) = cue_list(console, id)
                            && let Some(&WidgetState::CueList(mut state)) = self.state.get(&id)
                        {
                            state.step_changed(list, playback, step as u32);
                            self.set(id, WidgetState::CueList(state));
                        }
                    }
                }
            }
        }
        // Like in QLC+, sliders start and stop functions with the next tick.
        for id in std::mem::take(&mut self.moved) {
            let Some(function) = console.get(&id).and_then(Widget::function) else { continue };
            let value = self.value(id);
            if value > 0 {
                if !playback.is_running(function) {
                    self.pass_level_on(console, playback, id);
                    playback.act(LiveAction::Start(function));
                }
                self.starting(console, playback, id, Some(function), f64::from(value) / 255.0);
            } else if playback.is_running(function) {
                playback.act(LiveAction::Stop(function));
            }
        }
        if !layout.by_function.is_empty() {
            for function in playback.active() {
                let Some(level) = playback.level(function) else { continue };
                for id in layout.sliders(function) {
                    if self.seen.insert(id, level) != Some(level) {
                        self.set_value(id, (level * 255.0).round() as u8);
                    }
                }
            }
        }
        self.follow(layout, playback);
        for &id in &layout.blinking {
            let is_lit = self.dials.get(&id).is_some_and(|dial| dial.blinks(playback.now()));
            if is_lit != self.lit.contains(&id) {
                if is_lit {
                    self.lit.insert(id)
                } else {
                    self.lit.remove(&id)
                };
                self.stale.insert(id);
            }
        }
        for &id in &layout.all_cue_lists {
            // Another cue list may have paused the function.
            if let Some(&WidgetState::CueList(mut state)) = self.state.get(&id)
                && state.playing != Playing::Stopped
                && let Some(function) = console[&id].function()
            {
                let is_paused = playback.is_paused(function);
                state.playing = if is_paused { Playing::Paused } else { Playing::Running };
                self.set(id, WidgetState::CueList(state));
            }
        }
        for &id in &layout.blackouts {
            let on = playback.is_blackout();
            self.set_button(id, if on { ButtonState::On } else { ButtonState::Off });
        }
    }

    /// Adapts to an edited console, or to a new one.
    pub fn change(&mut self, old: &Layout, new: &Layout, playback: &mut Playback) {
        let spare = &new.spare;
        let (old, new) = (&old.console, &new.console);
        let is_same = |id: &WidgetId| match (old.get(id), new.get(id)) {
            (Some(old), Some(new)) => {
                std::mem::discriminant(&old.kind) == std::mem::discriminant(&new.kind)
            }
            _ => false,
        };
        let had = |id: &WidgetId| self.submaster_level(old, *id);
        let levels: BTreeMap<_, _> = old.keys().map(|id| (*id, had(id))).collect();
        self.let_go_of_changed(old, new, playback);
        let left = self.state.extract_if(.., |id, _| !is_same(id));
        let left = left.filter(|(id, state)| {
            !new.contains_key(id) && old.get(id).is_some_and(|widget| state.comes_back(widget))
        });
        self.resting.extend(left);
        let back = self.resting.extract_if(.., |id, state| {
            !old.contains_key(id) && new.get(id).is_some_and(|widget| state.comes_back(widget))
        });
        let back: DeskState = back.collect();
        self.resting.retain(|id, _| spare.contains(id));
        self.state.extend(back.clone());
        self.submasters.clear();
        self.reached.retain(|id, _| is_same(id));
        self.moved.retain(is_same);
        self.seen.retain(|id, _| is_same(id));
        self.before_flash.retain(|id, _| is_same(id));
        self.last_input.retain(|id, _| is_same(id));
        self.kept_out.retain(|(id, _), _| id.as_ref().is_none_or(&is_same));
        self.followed.retain(|id, _| is_same(id));
        self.dials.retain(|id, _| is_same(id));
        self.pads.retain(|id, _| is_same(id));
        self.clocks.retain(|id, _| is_same(id));
        self.triggers.retain(|id, _| is_same(id));
        self.pressed.retain(|id, _| is_same(id));
        self.turns.retain(|id, _| is_same(id));
        self.lights.retain(|(id, _), _| is_same(id));
        self.changed.retain(|id| new.contains_key(id));
        self.heard.retain(|id| is_same(id));
        for (&id, widget) in new {
            let state = match &widget.kind {
                WidgetKind::Label => continue,
                WidgetKind::Button(button) => {
                    let had = old.get(&id).and_then(|old| match &old.kind {
                        WidgetKind::Button(button) => Some(&button.action),
                        _ => None,
                    });
                    WidgetState::Button(match (had, &button.action) {
                        (Some(old), new) if old.does_same(new) => self.button(id),
                        (_, ButtonAction::Toggle { function: Some(function), .. })
                            if playback.is_running(*function) =>
                        {
                            ButtonState::Elsewhere
                        }
                        _ => ButtonState::Off,
                    })
                }
                WidgetKind::Frame(frame) => {
                    let last = frame.pages.as_ref().map_or(0, |p| p.pages.len().saturating_sub(1));
                    match self.state.get(&id) {
                        Some(&WidgetState::Frame { enabled, page, open }) => WidgetState::Frame {
                            enabled,
                            page: page.min(last as u16),
                            // A frame that becomes a page does not open itself.
                            open: open && old.get(&id).is_some_and(Widget::is_page),
                        },
                        _ => WidgetState::Frame {
                            enabled: frame.enabled
                                && frames_above(new, id).all(|(_, frame)| frame.enabled),
                            page: frame.pages.as_ref().map_or(0, |pages| pages.first),
                            open: false,
                        },
                    }
                }
                WidgetKind::Slider(slider) => {
                    let (low, high, first) = match &slider.drives {
                        SliderDrives::Level(level) => (level.low, level.high, level.value),
                        SliderDrives::Function { .. } => (0, 255, 0),
                        SliderDrives::Submaster { value } => (0, 255, *value),
                        SliderDrives::GrandMaster => (0, 255, playback.grand_master()),
                    };
                    let drove = old.get(&id).and_then(|old| match &old.kind {
                        WidgetKind::Slider(old) => Some(std::mem::discriminant(&old.drives)),
                        _ => None,
                    });
                    let does_same = back.contains_key(&id)
                        || drove == Some(std::mem::discriminant(&slider.drives));
                    match self.state.get(&id).filter(|_| does_same) {
                        Some(&WidgetState::Slider { value, holds, colour }) => {
                            WidgetState::Slider { value: value.clamp(low, high), holds, colour }
                        }
                        _ => WidgetState::Slider { value: first, holds: false, colour: None },
                    }
                }
                WidgetKind::SpeedDial(dial) => {
                    let now = playback.now();
                    let had = old.get(&id).and_then(speed_dial).map(|old| old.time);
                    let own = self.dials.entry(id).or_insert_with(|| Dial::new(dial.time, now));
                    if had.is_some_and(|had| had != dial.time) {
                        own.set(dial.time, now);
                        own.applied = false;
                    }
                    own.state()
                }
                WidgetKind::Clock(new) => {
                    let run = self.clocks.entry(id).or_insert_with(|| ClockRun::new(new));
                    if let Some(old) = clock(old, id) {
                        run.change(old, new, playback);
                    }
                    WidgetState::Clock(run.state(new))
                }
                WidgetKind::AudioTriggers(new) => {
                    let run = self.triggers.entry(id).or_default();
                    if let Some(old) = audio_triggers(old, id).filter(|old| *old != new) {
                        run.change(old, new);
                        // The next tick takes the channels that it has now.
                        run.holds = false;
                        playback.release_slider(id);
                    }
                    WidgetState::AudioTriggers(run.state)
                }
                WidgetKind::Matrix(matrix) => {
                    let is_same = old.get(&id).is_some_and(|old| old.function() == matrix.function);
                    let value = if is_same { self.value(id) } else { 0 };
                    WidgetState::Matrix(MatrixState::new(matrix, playback, value))
                }
                WidgetKind::XyPad(pad) => {
                    let own = self.pads.entry(id).or_insert_with(|| Pad::new(pad));
                    if let Some(old) = xy_pad(old, id) {
                        own.change(old, pad);
                    }
                    WidgetState::XyPad(own.state())
                }
                WidgetKind::CueList(list) => {
                    let had = cue_list(old, id);
                    let is_same = had.is_some_and(|had| {
                        had.function == list.function && had.side_fader == list.side_fader
                    });
                    let mut state = match self.state.get(&id) {
                        Some(WidgetState::CueList(state)) if is_same => *state,
                        _ => CueState::new(list),
                    };
                    if !is_same
                        && let Some(function) = list.function
                        && let Some(step) = playback.current_step(function)
                    {
                        state.step_changed(list, playback, step as u32);
                    }
                    WidgetState::CueList(state)
                }
            };
            self.set(id, state);
        }
        self.open_one(new);
        // Their controls or places may be others now.
        self.stale.extend(new.keys());
        for (&id, widget) in new {
            let Some(parent) = widget.parent else { continue };
            if let WidgetKind::Slider(Slider { drives: SliderDrives::Submaster { .. }, .. }) =
                widget.kind
            {
                let value = self.value(id);
                self.submasters.entry(parent).or_default().insert(id, value);
            }
        }
        self.reach(new, new.keys().copied().collect());
        for id in old.keys().filter(|id| !new.contains_key(id)) {
            playback.release_slider(*id);
            playback.release_pad(*id);
        }
        // Of several sliders with the same channel, the one that is drawn last wins, like in QLC+.
        let mut widgets = Vec::from_iter(new);
        widgets.sort_by_key(|(_, widget)| widget.layer);
        for (&id, _) in widgets {
            let Some(level) = level_of(new, id) else { continue };
            let is_new = level_of(old, id) != Some(level);
            if is_new {
                playback.release_slider(id);
            }
            let holds = matches!(self.state[&id], WidgetState::Slider { holds: true, .. });
            if is_new && (level.follows.is_none() || holds) {
                self.write(new, playback, id);
            }
        }
        for (id, before) in levels {
            if new.contains_key(&id) && self.submaster_level(new, id) != before {
                self.dim_widget(new, playback, id);
            }
        }
    }

    /// Ends what is held with buttons and sliders that are gone or do something else now.
    fn let_go_of_changed(&mut self, old: &Console, new: &Console, playback: &mut Playback) {
        for (&id, widget) in old {
            let Some(function) = widget.function() else { continue };
            if let WidgetKind::Button(Button { action, .. }) = &widget.kind {
                let still_same = new.get(&id).is_some_and(|new| {
                    matches!(&new.kind, WidgetKind::Button(new) if new.action.does_same(action))
                });
                if !still_same {
                    self.end_flash(old, playback, id);
                }
            }
            let still_slides = new.get(&id).is_some_and(|new| {
                matches!(new.kind, WidgetKind::Slider(_)) && new.function() == Some(function)
            });
            if !still_slides && let Some(value) = self.before_flash.remove(&id) {
                self.flashed_by.remove(&id);
                playback.act(if value == 0 {
                    LiveAction::Stop(function)
                } else {
                    let level = f64::from(value) / 255.0 * self.submaster_level(old, id);
                    LiveAction::Level(function, level)
                });
            }
        }
    }

    /// Nobody holds anything any more, and no controller shows anything.
    pub fn restarted(&mut self, console: &Console, playback: &mut Playback) {
        // Otherwise the next press would not count. A fader that rests above 0 and is used as a button
        // counts as pressed once more instead.
        self.pressed.clear();
        // Older versions did not keep which page was open.
        self.open_one(console);
        for turn in self.turns.values_mut().flatten().filter(|turn| turn.returns) {
            turn.input = REST;
        }
        // The controllers do not know what they showed before.
        self.stale.extend(console.keys());
        for (&id, widget) in console {
            let is_flash = matches!(&widget.kind, WidgetKind::Button(button)
                if matches!(button.action, ButtonAction::Flash { .. }));
            if is_flash || self.before_flash.contains_key(&id) {
                self.end_flash(console, playback, id);
            }
        }
    }

    /// Cue lists go on with the cue that they had. Their functions are about to start.
    pub fn go_on(&mut self, console: &Console, playback: &mut Playback, saved: &DeskState) {
        for (&id, state) in saved {
            if let WidgetState::CueList(CueState {
                playing: Playing::Running | Playing::Paused,
                ..
            }) = state
                && let Some(list) = cue_list(console, id)
                && let Some(WidgetState::CueList(state)) = self.state.get(&id)
            {
                state.go_on(list, playback);
            }
            // The level of the function is back by itself.
            if let WidgetState::Matrix(MatrixState { value, .. }) = state
                && *value > 0
                && let Some(MatrixWidget { function: Some(function), .. }) =
                    matrix_widget(console, id)
                && playback.is_running(*function)
            {
                self.set_value(id, *value);
            }
        }
    }

    /// Puts frames and sliders where they were in another version of the show. Buttons and the
    /// sliders of functions follow their functions.
    pub fn take_over(&mut self, console: &Console, playback: &mut Playback, saved: &DeskState) {
        // Turning a frame on or off does the same to the frames in it, so those come later.
        let mut frames: Vec<_> = saved.iter().collect();
        frames.sort_by_key(|(id, _)| frames_above(console, **id).count());
        for (&id, state) in frames {
            if let WidgetState::Frame { enabled, page, open } = *state
                && let Some(&WidgetState::Frame { enabled: now, .. }) = self.state.get(&id)
            {
                self.turn(console, id, page);
                if open {
                    self.open(console, id);
                }
                if enabled != now {
                    self.enable(console, playback, id, enabled);
                }
            }
        }
        for (&id, state) in saved {
            if let WidgetState::CueList(saved) = state
                && let Some(list) = cue_list(console, id)
                && let Some(&WidgetState::CueList(mut state)) = self.state.get(&id)
            {
                (state.selected, state.current) = (saved.selected, saved.current);
                (state.fader, state.current_on_top) = (saved.fader, saved.current_on_top);
                state.fit(list, playback);
                self.set(id, WidgetState::CueList(state));
            }
            if let WidgetState::SpeedDial { time, doublings, applied: true } = *state
                && let Some(dial) = self.dials.get_mut(&id)
            {
                dial.set(time, playback.now());
                dial.doublings = doublings;
                self.apply_dial(console, playback, id);
            }
            if let WidgetState::Clock(saved) = *state
                && let (Some(clock), Some(run)) = (clock(console, id), self.clocks.get_mut(&id))
            {
                run.take_over(saved);
                let state = run.state(clock);
                self.set(id, WidgetState::Clock(state));
            }
            if let WidgetState::AudioTriggers(saved) = *state
                && self.triggers.contains_key(&id)
            {
                self.set_input_volume(id, saved.volume);
                self.listen(console, playback, id, saved.enabled);
            }
            if let WidgetState::XyPad(saved) = *state {
                self.use_pad(console, id, |own, pad| own.take_over(id, pad, playback, saved));
            }
            let WidgetState::Slider { value, holds, colour } = *state else { continue };
            let Some(WidgetKind::Slider(slider)) = console.get(&id).map(|widget| &widget.kind)
            else {
                continue;
            };
            let moves = match &slider.drives {
                SliderDrives::Level(level) => level.follows.is_none() || holds,
                SliderDrives::Submaster { .. } => true,
                // The playback knows where it was.
                SliderDrives::Function { .. } | SliderDrives::GrandMaster => false,
            };
            if !moves {
                continue;
            }
            if let Some(&WidgetState::Slider { value, holds, .. }) = self.state.get(&id) {
                self.set(id, WidgetState::Slider { value, holds, colour });
            }
            // Also on pages that are not open, because their levels count there too.
            self.slide(console, playback, id, value);
        }
    }

    /// The widgets that show something else than at the last call.
    pub fn take_changes(&mut self) -> DeskState {
        let changed = std::mem::take(&mut self.changed);
        changed.into_iter().filter_map(|id| Some((id, self.state.get(&id)?.clone()))).collect()
    }

    /// The lights that have changed since the last call.
    pub fn take_lights(&mut self, layout: &Layout, master: u8) -> Vec<DeskLight> {
        let console = &layout.console;
        let mut changed = Vec::new();
        let light = layout.grand_master.control.map(|(universe, channel)| {
            let signal = Signal { value: master, variant: None };
            DeskLight { universe, channel, signal }
        });
        if light != self.master_light {
            changed.extend(light);
            self.master_light = light;
        }
        for id in std::mem::take(&mut self.stale) {
            let lights = self.lights_of(console, id);
            self.lights.retain(|(other, part), _| {
                *other != id || lights.iter().any(|(wanted, _)| wanted == part)
            });
            for (part, light) in lights {
                if self.lights.insert((id, part), light) != Some(light) {
                    changed.push(light);
                }
            }
        }
        changed
    }

    /// Where faders of controllers stand that were moved by hand since the last call.
    pub fn take_moved(&mut self) -> Vec<DeskLight> {
        let light = |((universe, channel), signal)| DeskLight { universe, channel, signal };
        std::mem::take(&mut self.by_hand).into_iter().map(light).collect()
    }

    /// Sends all lights of the universe again, for example because its controller is a new one.
    pub fn forget_lights(&mut self, universe: u16) {
        let forgotten = self.lights.extract_if(.., |_, light| light.universe == universe);
        self.stale.extend(forgotten.map(|((id, _), _)| id));
        self.master_light.take_if(|light| light.universe == universe);
    }

    /// The lights that belong to a widget, which are none as long as it cannot be used.
    fn lights_of(&self, console: &Console, id: WidgetId) -> Vec<(usize, DeskLight)> {
        let (Some(widget), Some(state)) = (console.get(&id), self.state.get(&id)) else {
            return Vec::new();
        };
        let light = |part, trigger: &Trigger, signal: &dyn Fn(&Control) -> Signal| {
            let control = trigger.control.as_ref()?;
            let Control { universe, channel, .. } = *control;
            let Signal { value, variant } = signal(control);
            let signal = Signal { value, variant: variant.or(control.feedback.on.variant) };
            Some((part, DeskLight { universe, channel, signal }))
        };
        // QLC+ only has different variants for the states of buttons.
        let on_off = |on: bool| {
            move |Control { feedback, .. }: &Control| Signal {
                value: if on { feedback.on.value } else { feedback.off.value },
                variant: feedback.on.variant,
            }
        };
        let is_usable = match widget.kind {
            WidgetKind::Frame(_) => self.is_reachable(console, id),
            _ => self.is_usable(console, id),
        };
        let lights = match (&widget.kind, state) {
            (WidgetKind::Frame(frame), WidgetState::Frame { open: false, .. }) => {
                vec![light(0, &frame.enable, &on_off(false))]
            }
            _ if !is_usable || !self.is_open(console, id) => vec![],
            (WidgetKind::Frame(frame), &WidgetState::Frame { enabled, page, .. }) => {
                let pages = frame.pages.iter().flat_map(|pages| &pages.pages);
                let pages = pages.enumerate().map(|(number, shortcut)| {
                    light(1 + number, &shortcut.open, &on_off(number == usize::from(page)))
                });
                let mut lights = vec![light(0, &frame.enable, &on_off(enabled))];
                lights.extend(pages);
                if let Some(pages) = &frame.pages {
                    // Controllers with a display show the number.
                    let number = |Control { feedback, .. }: &Control| Signal {
                        value: u8::try_from(page).unwrap_or(u8::MAX),
                        variant: feedback.on.variant,
                    };
                    let first = 1 + pages.pages.len();
                    lights.push(light(first, &pages.next, &number));
                    lights.push(light(first + 1, &pages.previous, &number));
                }
                lights
            }
            (WidgetKind::Button(button), WidgetState::Button(state)) => {
                vec![light(0, &button.trigger, &|Control { feedback, .. }| match state {
                    ButtonState::Off => feedback.off,
                    ButtonState::On => feedback.on,
                    ButtonState::Elsewhere => feedback.elsewhere,
                })]
            }
            (WidgetKind::SpeedDial(dial), &WidgetState::SpeedDial { time, .. }) => {
                let raw = |value| {
                    move |Control { feedback, .. }: &Control| Signal {
                        value,
                        variant: feedback.on.variant,
                    }
                };
                let (from, to) = dial.range;
                let place = u64::from(time.saturating_sub(from)) * 255;
                let place = place.checked_div(u64::from(to.saturating_sub(from))).unwrap_or(0);
                let place = if time == FOREVER { 0 } else { place.min(255) as u8 };
                let tapped = if self.lit.contains(&id) { 255 } else { 0 };
                let presets = dial.presets.iter().enumerate().map(|(number, preset)| {
                    light(2 + number, &preset.trigger, &on_off(preset.time == time))
                });
                let own = [light(0, &dial.fader, &raw(place)), light(1, &dial.tap, &raw(tapped))];
                own.into_iter().chain(presets).collect()
            }
            (WidgetKind::Clock(clock), WidgetState::Clock(state)) => {
                let (plays, is_reset) = match clock.kind {
                    ClockKind::TimeOfDay => (state.enabled, false),
                    ClockKind::Stopwatch => (state.running, state.seconds == 0),
                    ClockKind::Countdown(from) => (state.running, state.seconds == from),
                };
                vec![
                    light(0, &clock.play, &on_off(plays)),
                    light(1, &clock.reset, &on_off(is_reset)),
                ]
            }
            (WidgetKind::AudioTriggers(triggers), WidgetState::AudioTriggers(state)) => {
                let value = (u32::from(state.volume) * 255 / 100) as u8;
                let volume = |_: &Control| Signal { value, variant: None };
                vec![
                    light(0, &triggers.volume, &volume),
                    light(1, &triggers.toggle, &on_off(state.enabled)),
                ]
            }
            (WidgetKind::Matrix(matrix), WidgetState::Matrix(state)) => {
                let raw = |value| move |_: &Control| Signal { value, variant: None };
                let controls = (0..).zip(&matrix.controls).map(|(number, control)| {
                    let part = 1 + usize::from(number);
                    match control.sets {
                        MatrixSetting::Knob(index, colour) => {
                            light(part, &control.trigger, &raw(state.knob(index, colour)))
                        }
                        _ => light(part, &control.trigger, &on_off(state.on.contains(&number))),
                    }
                });
                let fader = light(0, &matrix.fader, &raw(state.value));
                std::iter::once(fader).chain(controls).collect()
            }
            (WidgetKind::XyPad(pad), WidgetState::XyPad(state)) => {
                let place = |at: f64| {
                    let value = (at as u32 * 255 / 256) as u8;
                    move |_: &Control| Signal { value, variant: None }
                };
                let y = state.position.y;
                let y = if pad.inverted { 256.0 - 1.0 / 256.0 - y } else { y };
                let presets = pad.presets.iter().enumerate().map(|(number, preset)| {
                    let on = [state.active, state.heads].contains(&Some(number as u16));
                    light(2 + number, &preset.trigger, &on_off(on))
                });
                let own =
                    [light(0, &pad.pan, &place(state.position.x)), light(1, &pad.tilt, &place(y))];
                own.into_iter().chain(presets).collect()
            }
            (WidgetKind::CueList(list), WidgetState::CueList(state)) => {
                let part = u32::from(state.fader) * 255 / u32::from(list.side_fader.top());
                let fader = |_: &Control| Signal { value: part as u8, variant: None };
                let runs = state.playing != Playing::Stopped;
                vec![light(0, &list.fader, &fader), light(1, &list.play, &on_off(runs))]
            }
            (WidgetKind::Slider(slider), &WidgetState::Slider { value: position, holds, .. }) => {
                let (low, high) = slider.range();
                let from_start = if slider.inverted { high - position } else { position - low };
                let part = u32::from(from_start) * 255;
                let part = part.checked_div(u32::from(high - low)).unwrap_or(0) as u8;
                let own = light(0, &slider.trigger, &|_| Signal { value: part, variant: None });
                let reset = match &slider.drives {
                    SliderDrives::Level(level) => level.follows.as_ref(),
                    _ => None,
                };
                vec![own, reset.and_then(|reset| light(1, reset, &on_off(holds)))]
            }
            _ => vec![],
        };
        lights.into_iter().flatten().collect()
    }

    /// Whether every frame around the widget is on its page.
    fn is_reachable(&self, console: &Console, id: WidgetId) -> bool {
        let mut inner = id;
        frames_above(console, id).all(|(outer, frame)| {
            let page = console[&inner].page;
            inner = outer;
            frame.pages.is_none()
                || matches!(self.state.get(&outer), Some(WidgetState::Frame { page: open, .. }) if *open == page)
        })
    }

    /// Whether the page of the console with the widget is open.
    fn is_open(&self, console: &Console, id: WidgetId) -> bool {
        let page = page_of(console, id);
        !matches!(self.state.get(&page), Some(WidgetState::Frame { open: false, .. }))
    }

    fn is_usable(&self, console: &Console, id: WidgetId) -> bool {
        self.is_reachable(console, id) && self.is_enabled(console, id)
    }

    fn is_enabled(&self, console: &Console, id: WidgetId) -> bool {
        let parent = console.get(&id).and_then(|widget| widget.parent);
        !parent.is_some_and(|parent| {
            matches!(self.state.get(&parent), Some(WidgetState::Frame { enabled: false, .. }))
        })
    }

    fn button(&self, id: WidgetId) -> ButtonState {
        match self.state.get(&id) {
            Some(WidgetState::Button(state)) => *state,
            _ => ButtonState::Off,
        }
    }

    fn set(&mut self, id: WidgetId, state: WidgetState) {
        if self.state.get(&id) != Some(&state) {
            self.state.insert(id, state);
            self.stale.insert(id);
            self.changed.insert(id);
        }
    }

    fn set_button(&mut self, id: WidgetId, state: ButtonState) {
        self.set(id, WidgetState::Button(state));
    }

    fn value(&self, id: WidgetId) -> u8 {
        match self.state.get(&id) {
            Some(WidgetState::Slider { value, .. }) => *value,
            Some(WidgetState::Matrix(state)) => state.value,
            _ => 0,
        }
    }

    fn set_value(&mut self, id: WidgetId, new: u8) {
        if let Some(&WidgetState::Slider { holds, colour, .. }) = self.state.get(&id) {
            self.set(id, WidgetState::Slider { value: new, holds, colour });
        } else if let Some(WidgetState::Matrix(state)) = self.state.get(&id) {
            self.set(id, WidgetState::Matrix(MatrixState { value: new, ..state.clone() }));
        }
    }

    /// What the submasters make of the level of a widget.
    fn submaster_level(&self, console: &Console, id: WidgetId) -> f64 {
        let Some(frame) = console.get(&id).and_then(|widget| widget.parent) else { return 1.0 };
        let values = self.submasters.get(&frame).into_iter().flat_map(BTreeMap::values);
        let level: f64 = values.map(|&value| f64::from(value) / 255.0).product();
        level * self.reached.get(&frame).unwrap_or(&1.0)
    }

    /// Passes the submasters on to these frames. Like in QLC+, a frame that is off keeps its level.
    fn reach(&mut self, console: &Console, mut widgets: Vec<WidgetId>) {
        let is_on = |id: &WidgetId| {
            matches!(self.state.get(id), Some(WidgetState::Frame { enabled: true, .. }))
        };
        widgets.retain(is_on);
        widgets.sort_by_cached_key(|&id| frames_above(console, id).count());
        for id in widgets {
            self.reached.insert(id, self.submaster_level(console, id));
        }
    }

    fn press(&mut self, console: &Console, playback: &mut Playback, by: Option<u64>, id: WidgetId) {
        if let Some(by) = by
            && !flashed_with(console, id).is_empty()
        {
            self.flashed_by.entry(id).or_default().insert(by);
        }
        let button = match console.get(&id).map(|widget| &widget.kind) {
            Some(WidgetKind::Button(button)) => button,
            Some(WidgetKind::Slider(Slider {
                drives: SliderDrives::Function { flash: Some(_), .. },
                ..
            })) => {
                if !self.before_flash.contains_key(&id) {
                    self.before_flash.insert(id, self.value(id));
                    self.slide(console, playback, id, 255);
                }
                return;
            }
            _ => return,
        };
        let state = self.button(id);
        match button.action {
            ButtonAction::Toggle { function: Some(function), .. } => {
                // In a solo frame, a button takes over the function from a chaser or collection,
                // so that everything else stops.
                let takes_over =
                    solo_above(console, id).is_some() && playback.is_started_by_function(function);
                if state == ButtonState::On && !takes_over {
                    return playback.act(LiveAction::Stop(function));
                }
                self.pass_level_on(console, playback, id);
                playback.act(LiveAction::Start(function));
                self.set_button(id, ButtonState::On);
                self.fresh.insert(function, self.actions);
                self.overtaken.remove(&function);
                self.starting(console, playback, id, Some(function), 1.0);
            }
            ButtonAction::Flash { function: Some(function), force, on_top, .. }
                if state == ButtonState::Off =>
            {
                playback.flash(function, force, on_top);
                for id in buttons_of(console, function) {
                    self.set_button(id, ButtonState::On);
                }
                self.pass_level_on(console, playback, id);
            }
            ButtonAction::Toggle { .. } | ButtonAction::Flash { .. } => {}
            ButtonAction::Blackout => {
                playback.act(LiveAction::Blackout(!playback.is_blackout()));
            }
            ButtonAction::StopAll { fade_out } => {
                playback.act(LiveAction::StopAll { fade_out });
            }
        }
    }

    /// Ends the flash, unless another client holds it too.
    fn release(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        by: Option<u64>,
        id: WidgetId,
    ) {
        if let Some(by) = by {
            if let Some(holders) = self.flashed_by.get_mut(&id) {
                holders.remove(&by);
            }
            let mut holders =
                flashed_with(console, id).into_iter().filter_map(|id| self.flashed_by.get(&id));
            if holders.any(|holders| holders.iter().any(|other| *other != by)) {
                return;
            }
        }
        self.end_flash(console, playback, id);
    }

    /// Lets go of everything that a client holds.
    pub fn let_go_of_client(&mut self, console: &Console, playback: &mut Playback, by: u64) {
        self.held_keys.retain(|(client, _), _| *client != Some(by));
        let held = self.flashed_by.iter().filter(|(_, holders)| holders.contains(&by));
        for id in Vec::from_iter(held.map(|(&id, _)| id)) {
            self.release(console, playback, Some(by), id);
        }
    }

    fn end_flash(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        for id in flashed_with(console, id) {
            self.flashed_by.remove(&id);
        }
        if let Some(value) = self.before_flash.remove(&id) {
            return self.slide(console, playback, id, value);
        }
        if let Some(WidgetKind::Button(button)) = console.get(&id).map(|widget| &widget.kind)
            && let ButtonAction::Flash { function: Some(function), .. } = button.action
            && self.button(id) == ButtonState::On
        {
            playback.end_flash(function);
            for id in buttons_of(console, function) {
                let WidgetKind::Button(button) = &console[&id].kind else { continue };
                let is_toggle = matches!(button.action, ButtonAction::Toggle { .. });
                if !(is_toggle && playback.is_running(function)) {
                    self.set_button(id, ButtonState::Off);
                }
            }
        }
    }

    fn slide(&mut self, console: &Console, playback: &mut Playback, id: WidgetId, new: u8) {
        let Some(widget) = console.get(&id) else { return };
        if let WidgetKind::Matrix(matrix) = &widget.kind {
            return self.slide_matrix(console, playback, id, matrix, new);
        }
        let WidgetKind::Slider(slider) = &widget.kind else { return };
        let (low, high) = slider.range();
        let new = new.clamp(low, high);
        self.set_value(id, new);
        match &slider.drives {
            SliderDrives::Level(level) => {
                if let Some(&WidgetState::Slider { value, colour, .. }) = self.state.get(&id) {
                    let holds = level.follows.is_some();
                    self.set(id, WidgetState::Slider { value, holds, colour });
                }
                self.write(console, playback, id);
            }
            SliderDrives::Function { .. } => {
                self.moved.insert(id);
            }
            SliderDrives::GrandMaster => playback.act(LiveAction::GrandMaster(new)),
            SliderDrives::Submaster { .. } => {
                if let Some(frame) = widget.parent {
                    self.submasters.entry(frame).or_default().insert(id, new);
                    self.dim(console, playback, frame);
                }
            }
        }
    }

    fn follow_master(&mut self, layout: &Layout, playback: &Playback) {
        for &id in &layout.masters {
            self.set_value(id, playback.grand_master());
        }
    }

    /// Applies the submasters to everything in the frame.
    fn dim(&mut self, console: &Console, playback: &mut Playback, frame: WidgetId) {
        let inside = below(console, frame);
        self.reach(console, inside.clone());
        for id in inside {
            if self.is_enabled(console, id) {
                self.dim_widget(console, playback, id);
            }
        }
    }

    fn dim_widget(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        match &console[&id].kind {
            WidgetKind::Button(_) if self.button(id) == ButtonState::On => {
                self.pass_level_on(console, playback, id);
            }
            WidgetKind::CueList(CueList { function: Some(function), .. })
                if playback.is_running(*function) =>
            {
                let level = self.submaster_level(console, id);
                playback.act(LiveAction::Level(*function, level));
            }
            // QLC+ also stops a matrix that something else started if the fader is at 0.
            WidgetKind::Matrix(MatrixWidget { function: Some(function), .. })
                if self.value(id) > 0 && playback.is_running(*function) =>
            {
                self.pass_level_on(console, playback, id);
            }
            WidgetKind::Slider(slider) => match slider.drives {
                SliderDrives::Level(_) => {
                    playback.dim_slider(id, self.submaster_level(console, id));
                }
                SliderDrives::Function { function: Some(function), .. }
                    if self.value(id) > 0 && playback.is_running(function) =>
                {
                    self.pass_level_on(console, playback, id);
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Sets the function of a button or slider to the level that the widget gives it.
    fn pass_level_on(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        let widget = &console[&id];
        let Some(function) = widget.function() else { return };
        let submaster = self.submaster_level(console, id);
        match &widget.kind {
            WidgetKind::Button(button) => match button.action {
                ButtonAction::Toggle { level, .. } => {
                    let level = f64::from(level.unwrap_or(100)) / 100.0 * submaster;
                    playback.act(LiveAction::Level(function, level));
                }
                ButtonAction::Flash { level, .. } => {
                    let level = f64::from(level.unwrap_or(100)) / 100.0 * submaster;
                    playback.dim_flash(function, level);
                }
                _ => {}
            },
            _ => {
                let level = f64::from(self.value(id)) / 255.0 * submaster;
                playback.act(LiveAction::Level(function, level));
                self.seen.insert(id, level);
            }
        }
    }

    /// A widget starts a function, or audio triggers begin to listen, so a solo frame around it stops the
    /// others.
    fn starting(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        starter: WidgetId,
        function: Option<FunctionId>,
        level: f64,
    ) {
        let Some((frame, solo)) = solo_above(console, starter) else { return };
        let rest = if solo.mixing { ((1.0 - level) * 255.0) as u8 } else { 0 };
        for id in below(console, frame).into_iter().filter(|id| *id != starter) {
            let widget = &console[&id];
            if let WidgetKind::AudioTriggers(_) = widget.kind {
                self.listen(console, playback, id, false);
            }
            let Some(other) = widget.function().filter(|other| Some(*other) != function) else {
                continue;
            };
            match &widget.kind {
                WidgetKind::Button(Button { action: ButtonAction::Toggle { .. }, .. }) => {
                    let stops = match (self.button(id), solo.elsewhere) {
                        (ButtonState::On, _) | (_, Elsewhere::Stops) => true,
                        (_, Elsewhere::OnlyStartupStops) => playback.startup() == Some(other),
                        _ => false,
                    };
                    if stops {
                        if self.fresh.get(&other).is_some_and(|action| *action != self.actions) {
                            self.overtaken.insert(other);
                        }
                        playback.act(LiveAction::Stop(other));
                    }
                }
                WidgetKind::CueList(_) => playback.act(LiveAction::Stop(other)),
                WidgetKind::Slider(_) | WidgetKind::Matrix(_) if self.value(id) > rest => {
                    self.set_value(id, rest);
                    self.moved.remove(&id);
                    if playback.is_running(other) {
                        self.pass_level_on(console, playback, id);
                        if rest == 0 {
                            playback.act(LiveAction::Stop(other));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Unlike with a slider, QLC+ starts the matrix right away, and stops it without a fade-out.
    fn slide_matrix(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        matrix: &MatrixWidget,
        new: u8,
    ) {
        let Some(function) = matrix.function else { return };
        self.set_value(id, new);
        if new > 0 {
            self.starting(console, playback, id, Some(function), f64::from(new) / 255.0);
            self.pass_level_on(console, playback, id);
            if !playback.is_running(function) {
                playback.act(LiveAction::Start(function));
            }
        } else if playback.is_running(function) {
            playback.act(LiveAction::Level(function, 0.0));
            playback.act(LiveAction::Stop(function));
        }
    }

    fn change_matrix(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        action: &MatrixAction,
    ) {
        if let Some(matrix) = matrix_widget(console, id) {
            use_matrix(matrix, playback, action);
            // Several widgets can have the same one.
            self.look_at_matrices(console, playback, |other| other.function == matrix.function);
        }
    }

    /// Shows how the matrices of some widgets look now.
    pub fn look_at_matrices(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        is_wanted: impl Fn(&MatrixWidget) -> bool,
    ) {
        for (&id, widget) in console {
            if let WidgetKind::Matrix(matrix) = &widget.kind
                && is_wanted(matrix)
            {
                let state = MatrixState::new(matrix, playback, self.value(id));
                self.set(id, WidgetState::Matrix(state));
            }
        }
    }

    /// Brings the channels of a level slider to its value.
    fn write(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        let Some(level) = level_of(console, id) else { return };
        let Some(&WidgetState::Slider { value: position, holds, colour }) = self.state.get(&id)
        else {
            return;
        };
        let mixed = mix(level, position, colour);
        let values = level.channels.iter().map(|&(fixture, channel)| {
            let colour = playback.colour(fixture, channel);
            let value = mixed.iter().find(|(part, _)| Some(*part) == colour);
            ((fixture, channel), value.map_or(position, |(_, value)| *value))
        });
        let values: Vec<((FixtureId, u16), u8)> = values.collect();
        let submaster = self.submaster_level(console, id);
        playback.hold_slider(id, &values, holds, submaster);
    }

    fn let_go(&mut self, playback: &mut Playback, id: WidgetId) {
        if let Some(&WidgetState::Slider { value, holds: true, colour }) = self.state.get(&id) {
            let value = self.followed.get(&id).copied().unwrap_or(value);
            self.set(id, WidgetState::Slider { value, holds: false, colour });
            playback.release_slider(id);
        }
    }

    fn follow(&mut self, layout: &Layout, playback: &Playback) {
        for &id in &layout.followers {
            let Some(level) = level_of(&layout.console, id) else { continue };
            let mut values =
                level.channels.iter().filter_map(|&(id, channel)| playback.below(id, channel));
            // One slider cannot show different values.
            let Some(first) = values.next().filter(|first| values.all(|other| other == *first))
            else {
                continue;
            };
            let first = first.clamp(level.low, level.high);
            self.followed.insert(id, first);
            if matches!(self.state.get(&id), Some(WidgetState::Slider { holds: false, .. })) {
                self.set_value(id, first);
            }
        }
    }

    fn enable(&mut self, console: &Console, playback: &mut Playback, id: WidgetId, on: bool) {
        for id in std::iter::once(id).chain(below(console, id)) {
            if let Some(&WidgetState::Frame { page, open, .. }) = self.state.get(&id) {
                self.set(id, WidgetState::Frame { enabled: on, page, open });
            }
            self.stale.insert(id);
        }
        self.forget_faders(console);
        if on {
            // The submasters may have moved in the meantime.
            self.reach(console, vec![id]);
            self.dim(console, playback, id);
        }
    }

    fn turn(&mut self, console: &Console, id: WidgetId, new: u16) {
        let pages = console.get(&id).and_then(Widget::frame).and_then(|frame| frame.pages.as_ref());
        let exists = pages.is_some_and(|pages| usize::from(new) < pages.pages.len());
        if let Some(&WidgetState::Frame { enabled, open, .. }) =
            self.state.get(&id).filter(|_| exists)
        {
            self.set(id, WidgetState::Frame { enabled, page: new, open });
            self.stale.extend(below(console, id));
            self.forget_faders(console);
        }
    }

    /// Opens a page of the console and closes the others.
    fn open(&mut self, console: &Console, id: WidgetId) {
        if !console.get(&id).is_some_and(Widget::is_page) {
            return;
        }
        for (&page, _) in console.iter().filter(|(_, widget)| widget.is_page()) {
            if let Some(&WidgetState::Frame { enabled, page: inner, open }) = self.state.get(&page)
                && open != (page == id)
            {
                self.set(page, WidgetState::Frame { enabled, page: inner, open: !open });
                self.stale.extend(below(console, page));
            }
        }
        // Nobody hears when a button there is let go, and then the next press would not count.
        let mut pressed = std::mem::take(&mut self.pressed);
        pressed.retain(|&id, _| self.is_open(console, id));
        self.pressed = pressed;
        self.forget_faders(console);
    }

    /// Makes sure that exactly one page is open: the one that was, or else the first.
    fn open_one(&mut self, console: &Console) {
        for (&id, _) in console.iter().filter(|(_, widget)| !widget.is_page()) {
            if let Some(&WidgetState::Frame { enabled, page, open: false }) = self.state.get(&id) {
                self.set(id, WidgetState::Frame { enabled, page, open: true });
            }
        }
        let pages = console_pages(console);
        let is_open = |id: &&WidgetId| {
            matches!(self.state.get(id), Some(WidgetState::Frame { open: true, .. }))
        };
        if let Some(&page) = pages.iter().find(is_open).or(pages.first()) {
            self.open(console, page);
        }
    }

    /// Goes to the next or the previous page.
    fn leaf(&mut self, console: &Console, id: WidgetId, forward: bool) {
        let Some(pages) = console[&id].frame().and_then(|frame| frame.pages.as_ref()) else {
            return;
        };
        let Some(&WidgetState::Frame { page, .. }) = self.state.get(&id) else { return };
        let new = if forward { pages.after(page) } else { pages.before(page) };
        self.turn(console, id, new.unwrap_or(page));
    }

    fn operate_frame(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        frame: &Frame,
        is_used: &dyn Fn(&Trigger) -> bool,
    ) {
        if is_used(&frame.enable) {
            let is_on =
                matches!(self.state.get(&id), Some(WidgetState::Frame { enabled: true, .. }));
            return self.enable(console, playback, id, !is_on);
        }
        let Some(pages) = &frame.pages else { return };
        if is_used(&pages.previous) {
            self.leaf(console, id, false);
        } else if is_used(&pages.next) {
            self.leaf(console, id, true);
        } else if let Some(page) = pages.pages.iter().position(|page| is_used(&page.open)) {
            self.turn(console, id, page as u16);
        }
    }

    fn dial(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        action: DialAction,
    ) {
        let (Some(widget), Some(state)) =
            (console.get(&id).and_then(speed_dial), self.dials.get_mut(&id))
        else {
            return;
        };
        let now = playback.now();
        let doublings = state.doublings;
        let is_new = match action {
            DialAction::Time(time) => {
                state.set(time, now);
                true
            }
            DialAction::Preset(number) => {
                let Some(preset) = widget.presets.get(usize::from(number)) else { return };
                let back = preset.time == FOREVER && state.forever;
                state.set(if back { state.time } else { preset.time }, now);
                true
            }
            DialAction::Tap => {
                if !state.tap(now) {
                    return;
                }
                true
            }
            DialAction::Double => {
                state.double();
                false
            }
            DialAction::Halve => {
                state.halve();
                false
            }
            DialAction::Reset => {
                state.doublings = 0;
                false
            }
            DialAction::Apply => false,
        };
        if is_new && widget.resets_factor {
            state.doublings = 0;
        }
        if !is_new && action != DialAction::Apply && state.doublings == doublings {
            return;
        }
        self.apply_dial(console, playback, id);
        if action == DialAction::Tap {
            for entry in widget.functions.iter().filter(|entry| entry.duration.is_some()) {
                playback.tap(entry.function);
            }
        }
    }

    /// Sends the time to the functions.
    fn apply_dial(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        let (Some(widget), Some(dial)) =
            (console.get(&id).and_then(speed_dial), self.dials.get_mut(&id))
        else {
            return;
        };
        for entry in &widget.functions {
            if let Some(old) = playback.speed(entry.function) {
                let new = dial.speed(entry, old);
                playback.set_speed(entry.function, new, entry.duration.is_some());
            }
        }
        dial.applied = true;
        let state = dial.state();
        self.set(id, state);
    }

    /// What a key does with a speed dial, or a control that is pressed.
    fn use_dial(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        dial: &SpeedDial,
        is_used: &dyn Fn(&Trigger) -> bool,
        only_first: bool,
    ) {
        let actions = [
            (&dial.tap, DialAction::Tap),
            (&dial.double, DialAction::Double),
            (&dial.halve, DialAction::Halve),
            (&dial.reset, DialAction::Reset),
            (&dial.apply, DialAction::Apply),
        ];
        for (_, action) in actions.into_iter().filter(|(trigger, _)| is_used(trigger)) {
            self.dial(console, playback, id, action);
            if only_first {
                return;
            }
        }
        self.use_presets(console, playback, id, dial, is_used);
    }

    fn use_presets(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        dial: &SpeedDial,
        is_used: &dyn Fn(&Trigger) -> bool,
    ) {
        for (number, preset) in dial.presets.iter().enumerate() {
            if is_used(&preset.trigger) {
                self.dial(console, playback, id, DialAction::Preset(number as u16));
            }
        }
    }

    fn cue(&mut self, console: &Console, playback: &mut Playback, id: WidgetId, action: CueAction) {
        let (Some(list), Some(&WidgetState::CueList(mut state))) =
            (cue_list(console, id), self.state.get(&id))
        else {
            return;
        };
        let level = self.submaster_level(console, id);
        let has_started = state.act(list, playback, level, action);
        self.set(id, WidgetState::CueList(state));
        if has_started && list.function.is_some() {
            self.starting(console, playback, id, list.function, 1.0);
        }
    }

    /// A control of a cue list was used. The buttons may be faders on the controller. Then they
    /// count as pressed when they leave 0, and as released when they are back from further up.
    fn cue_input(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        list: &CueList,
        source: (u16, u32),
        value: u8,
    ) {
        let is_used = |trigger: &Trigger| is_control(trigger, source);
        let Some(number) = cue_buttons(list).iter().position(|(trigger, _)| is_used(trigger))
        else {
            if list.side_fader != SideFader::None {
                let position = scale(value, 0, list.side_fader.top());
                self.cue(console, playback, id, CueAction::Fade(position));
                self.is_there_already(console, id, (source, value));
            }
            return;
        };
        if self.is_press(id, number, value) {
            self.cue(console, playback, id, cue_buttons(list)[number].1);
        }
    }

    /// Whether a fader or button that is used as one of the buttons of a widget is pressed now. It
    /// has to go back to 0 before it counts again.
    fn is_press(&mut self, id: WidgetId, number: usize, value: u8) -> bool {
        const NOISE: u8 = 3;
        let last = &mut self.pressed.entry(id).or_default()[number];
        let is_press = *last == 0 && value > 0;
        if value > NOISE || is_press || *last > NOISE && value == 0 {
            *last = value;
        }
        is_press
    }

    fn use_clock(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        id: WidgetId,
        action: ClockAction,
    ) {
        if let (Some(clock), Some(run)) = (clock(console, id), self.clocks.get_mut(&id)) {
            run.act(clock, playback, action);
            let state = run.state(clock);
            self.set(id, WidgetState::Clock(state));
        }
    }

    fn toggle_listening(&mut self, console: &Console, playback: &mut Playback, id: WidgetId) {
        let is_on = self.triggers.get(&id).is_some_and(|run| run.state.enabled);
        self.listen(console, playback, id, !is_on);
    }

    /// Turns audio triggers on or off. Like in QLC+ 4, they do nothing while the show is designed.
    fn listen(&mut self, console: &Console, playback: &mut Playback, id: WidgetId, on: bool) {
        let Some(run) = self.triggers.get_mut(&id) else { return };
        let on = on && playback.is_operating();
        if run.state.enabled == on {
            return;
        }
        run.enable(on);
        let state = run.state;
        self.heard.insert(id);
        self.set(id, WidgetState::AudioTriggers(state));
        if on {
            self.starting(console, playback, id, None, 1.0);
        }
    }

    fn set_input_volume(&mut self, id: WidgetId, percent: u8) {
        if let Some(run) = self.triggers.get_mut(&id) {
            run.state.volume = percent.min(100);
            let state = run.state;
            self.set(id, WidgetState::AudioTriggers(state));
        }
    }

    /// The show is designed now.
    pub fn stop_listening(&mut self, layout: &Layout, playback: &mut Playback) {
        for &id in &layout.triggers {
            self.listen(&layout.console, playback, id, false);
        }
    }

    /// The audio triggers that need the sound input.
    pub fn listening(&self, layout: &Layout) -> Vec<(ListenerId, Listener)> {
        let listener = |&id: &WidgetId| {
            let triggers = audio_triggers(&layout.console, id)?;
            let AudioTriggers { bands, scale, .. } = *triggers;
            let state = self.triggers.get(&id)?.state;
            let volume =
                f64::from(state.volume) / 100.0 * self.submaster_level(&layout.console, id);
            (state.enabled && self.is_enabled(&layout.console, id))
                .then_some((ListenerId::Widget(id), Listener { bands, scale, volume }))
        };
        layout.triggers.iter().filter_map(listener).collect()
    }

    pub fn hear_levels(
        &mut self,
        layout: &Layout,
        playback: &mut Playback,
        id: WidgetId,
        levels: Levels,
    ) {
        let console = &layout.console;
        let is_enabled = self.is_enabled(console, id);
        let (Some(triggers), Some(run)) = (audio_triggers(console, id), self.triggers.get_mut(&id))
        else {
            return;
        };
        // They can be late.
        let fits = levels.bands.len() == usize::from(triggers.bands);
        if !run.state.enabled || !is_enabled || !fits {
            return;
        }
        let signals = run.hear(id, triggers, playback, levels);
        self.heard.insert(id);
        for signal in signals {
            self.operate_by_ear(console, playback, signal);
        }
    }

    /// Like in QLC+, this works on every page and in frames that are off.
    fn operate_by_ear(&mut self, console: &Console, playback: &mut Playback, signal: BarSignal) {
        let BarSignal { widget: id, value, is_loud, is_quiet, is_beat } = signal;
        match console.get(&id).map(|widget| &widget.kind) {
            Some(WidgetKind::Button(_)) => {
                let is_off = self.button(id) == ButtonState::Off;
                if is_loud && is_off {
                    self.press(console, playback, None, id);
                } else if is_quiet && !is_off {
                    self.press(console, playback, None, id);
                    self.release(console, playback, None, id);
                }
            }
            Some(WidgetKind::Slider(slider)) => {
                let (low, high) = slider.range();
                self.slide(console, playback, id, scale(value, low, high));
            }
            Some(WidgetKind::SpeedDial(_)) if is_beat => {
                self.dial(console, playback, id, DialAction::Tap);
            }
            Some(WidgetKind::CueList(_)) if is_beat => {
                self.cue(console, playback, id, CueAction::Next);
            }
            _ => {}
        }
    }

    /// Like in QLC+, the bars win again with every tick on channels where the latest value counts.
    fn write_levels(&mut self, layout: &Layout, playback: &mut Playback) {
        for &id in &layout.triggers {
            let is_enabled = self.is_enabled(&layout.console, id);
            let (Some(triggers), Some(run)) =
                (audio_triggers(&layout.console, id), self.triggers.get_mut(&id))
            else {
                continue;
            };
            let channels = match run.state.enabled && is_enabled {
                true => run.channels(triggers),
                false => Vec::new(),
            };
            // They would be old when the frame is on again.
            if !is_enabled && *run.levels() != Levels::default() {
                run.forget_levels();
                self.heard.insert(id);
            }
            if !channels.is_empty() {
                playback.hold_slider(id, &channels, false, 1.0);
            } else if run.holds {
                playback.release_slider(id);
            }
            run.holds = !channels.is_empty();
        }
    }

    /// The levels of the audio triggers that are on.
    pub fn levels(&self) -> BTreeMap<WidgetId, Levels> {
        let is_on = self.triggers.iter().filter(|(_, run)| run.state.enabled);
        is_on.map(|(&id, run)| (id, run.levels().clone())).collect()
    }

    /// The levels of audio triggers that are new since the last call.
    pub fn take_levels(&mut self) -> BTreeMap<WidgetId, Levels> {
        let heard = std::mem::take(&mut self.heard).into_iter();
        heard.filter_map(|id| Some((id, self.triggers.get(&id)?.levels().clone()))).collect()
    }

    /// The fader of the controller is where the widget is, so it does not have to be told.
    fn is_there_already(&mut self, console: &Console, id: WidgetId, moved: ((u16, u32), u8)) {
        self.are_there_already(console, id, 0..1, moved);
    }

    /// `moved` is the control that was used, with its value.
    fn are_there_already(
        &mut self,
        console: &Console,
        id: WidgetId,
        faders: Range<usize>,
        (source, value): ((u16, u32), u8),
    ) {
        for (part, light) in self.lights_of(console, id) {
            if !faders.contains(&part) {
                continue;
            }
            self.lights.insert((id, part), light);
            if (light.universe, light.channel) == source {
                // The widget may have rounded it.
                self.by_hand.insert(source, Signal { value, ..light.signal });
            }
        }
    }

    fn use_pad<T: Default>(
        &mut self,
        console: &Console,
        id: WidgetId,
        act: impl FnOnce(&mut Pad, &XyPad) -> T,
    ) -> T {
        let (Some(pad), Some(own)) = (xy_pad(console, id), self.pads.get_mut(&id)) else {
            return T::default();
        };
        let result = act(own, pad);
        let state = own.state();
        self.set(id, WidgetState::XyPad(state));
        result
    }

    /// Between the functions and the faders of a tick.
    pub fn pads_follow(&mut self, layout: &Layout, playback: &mut Playback) {
        for &id in &layout.pads {
            self.use_pad(&layout.console, id, |own, pad| own.follow_functions(id, pad, playback));
        }
    }

    /// Every pad sends its heads where they were, whose channels may be others now.
    pub fn hold_pads(&self, layout: &Layout, playback: &mut Playback) {
        for id in &layout.pads {
            if let (Some(pad), Some(own)) = (xy_pad(&layout.console, *id), self.pads.get(id)) {
                own.write(*id, pad, playback);
            }
        }
    }

    /// The chasers of cue lists may have other steps now.
    pub fn fit_cues(&mut self, layout: &Layout, playback: &Playback) {
        for &id in &layout.all_cue_lists {
            if let Some(list) = cue_list(&layout.console, id)
                && let Some(&WidgetState::CueList(mut state)) = self.state.get(&id)
            {
                state.fit(list, playback);
                self.set(id, WidgetState::CueList(state));
            }
        }
    }

    /// Leaves design or operate mode, after which every list starts from the beginning.
    pub fn deselect_cues(&mut self) {
        let lists = self.state.iter().filter_map(|(&id, state)| match state {
            WidgetState::CueList(state) => Some((id, CueState { selected: None, ..*state })),
            _ => None,
        });
        for (id, state) in Vec::from_iter(lists) {
            self.set(id, WidgetState::CueList(state));
        }
    }

    /// The widgets that react to a control or key right now. One that only appears because of it,
    /// on another page, does not.
    fn listeners<'a>(
        &self,
        console: &'a Console,
        is_used: &dyn Fn(&Trigger) -> bool,
    ) -> Vec<(WidgetId, &'a WidgetKind)> {
        let widgets =
            console.iter().filter(|(id, widget)| self.hears(console, **id, widget, is_used));
        let mut widgets = Vec::from_iter(widgets);
        // The last one decides about what they share, like in QLC+.
        widgets.sort_by_key(|(_, widget)| widget.layer);
        widgets.into_iter().map(|(&id, widget)| (id, &widget.kind)).collect()
    }

    fn hears(
        &self,
        console: &Console,
        id: WidgetId,
        widget: &Widget,
        is_used: &dyn Fn(&Trigger) -> bool,
    ) -> bool {
        if widget.frame().is_some() {
            return self.is_reachable(console, id);
        }
        widget.triggers().into_iter().any(is_used) && self.is_usable(console, id)
    }

    fn input(&mut self, layout: &Layout, playback: &mut Playback, source: (u16, u32), value: u8) {
        let console = &layout.console;
        if layout.grand_master.control == Some(source)
            && self.is_back((None, source), Some(playback.grand_master()), value)
        {
            playback.act(LiveAction::GrandMaster(value));
            self.follow_master(layout, playback);
            // The fader is there already.
            let (universe, channel) = source;
            let light = DeskLight { universe, channel, signal: Signal { value, variant: None } };
            self.master_light = Some(light);
            self.by_hand.insert(source, light.signal);
        }
        let is_used = |trigger: &Trigger| is_control(trigger, source);
        if let Some(page) = page_opened_by(console, &is_used) {
            if value > 0 {
                self.open(console, page);
            }
            return;
        }
        let held = self.held_controls.remove(&source).unwrap_or_default();
        for (id, kind) in self.listeners(console, &is_used) {
            let can_hold = match kind {
                WidgetKind::Button(_) => true,
                WidgetKind::Slider(slider) => !is_used(&slider.trigger),
                _ => false,
            };
            if !self.is_open(console, id) {
                match layout.handling.get(&source) {
                    // Letting go also ends what was pressed on a page that is closed now.
                    None if held.contains(&id) && value == 0 => {
                        self.hear(console, playback, (id, kind), source, 0);
                    }
                    None if held.contains(&id) => {
                        self.held_controls.entry(source).or_default().insert(id);
                    }
                    // It may be back in the middle when the page opens again.
                    Some(Handling::Relative { .. }) => {
                        self.turn_of(id, source, true).input = value;
                    }
                    _ => {}
                }
                continue;
            }
            let at = (Some(id), source);
            if layout.handling.contains_key(&source) {
                // Its values are no places any more.
                self.kept_out.remove(&at);
            } else if self.kept_out.contains_key(&at) {
                let shown = match kind {
                    WidgetKind::XyPad(pad) => {
                        self.pads.get(&id).and_then(|own| own.fader_at(pad, &is_used))
                    }
                    _ => self.light_at(console, id, source),
                };
                if !self.is_back(at, shown, value) {
                    continue;
                }
            }
            match layout.handling.get(&source) {
                None => {
                    if can_hold && value > 0 {
                        self.held_controls.entry(source).or_default().insert(id);
                    }
                    self.hear(console, playback, (id, kind), source, value);
                }
                Some(Handling::ExtraPress) => {
                    self.hear(console, playback, (id, kind), source, 255);
                    self.hear(console, playback, (id, kind), source, 0);
                }
                Some(&Handling::Encoder { step }) => {
                    let shown = self.shown(console, id, source);
                    let turn = self.turn_of(id, source, false);
                    // Like QLC+ 5. In 4.14.3, the value is compared with where the widget is instead of with
                    // the value before, so an encoder that repeats its value gets stuck there.
                    turn.take(value);
                    turn.follow(shown);
                    let step = f64::from(if turn.up { step } else { -step });
                    turn.at = (turn.at + step).clamp(0.0, 255.0);
                    let value = turn.at as u8;
                    self.hear(console, playback, (id, kind), source, value);
                    let shown = self.shown(console, id, source);
                    self.turn_of(id, source, false).before = shown;
                }
                Some(Handling::Relative { .. }) => {
                    self.turn_of(id, source, true).input = value;
                }
            }
        }
    }

    fn turn_of(&mut self, id: WidgetId, source: (u16, u32), returns: bool) -> &mut Turn {
        let turns = self.turns.entry(id).or_default();
        let is_same = |turn: &Turn| turn.source() == source && turn.returns == returns;
        let index = turns.iter().position(is_same).unwrap_or_else(|| {
            let (universe, channel) = source;
            let input = if returns { REST } else { 0 };
            let turn =
                Turn { universe, channel, returns, input, up: true, at: 0.0, sent: 0, before: 0 };
            turns.push(turn);
            turns.len() - 1
        });
        &mut turns[index]
    }

    /// Moves everything whose relative control is not in the middle.
    fn keep_turning(&mut self, layout: &Layout, playback: &mut Playback) {
        let console = &layout.console;
        let ids = Vec::from_iter(self.turns.keys().copied());
        for id in ids {
            let mut turns = self.turns.remove(&id).unwrap_or_default();
            // The profile or the control of the widget may have changed.
            turns.retain(|turn| match layout.handling.get(&turn.source()) {
                Some(Handling::Relative { .. }) => turn.returns,
                Some(Handling::Encoder { .. }) => !turn.returns,
                Some(Handling::ExtraPress) | None => false,
            });
            let Some(widget) = console.get(&id) else { continue };
            for turn in &mut turns {
                let source = turn.source();
                let shown = self.shown(console, id, source);
                // Out of reach, it stays where it is, and goes on from there afterwards. Like in QLC+, a
                // control that is let go meanwhile goes on too, as the widget did not hear of it.
                let is_used = |trigger: &Trigger| is_control(trigger, source);
                if !self.is_open(console, id) || !self.hears(console, id, widget, &is_used) {
                    turn.at = f64::from(shown);
                    turn.before = shown;
                    continue;
                }
                turn.follow(shown);
                let Some(&Handling::Relative { sensitivity }) = layout.handling.get(&source) else {
                    continue;
                };
                let distance = f64::from(turn.input) - f64::from(REST);
                turn.at = (turn.at + distance / f64::from(sensitivity)).clamp(0.0, 255.0);
                if distance != 0.0 && turn.at as u8 != turn.sent {
                    turn.sent = turn.at as u8;
                    self.hear(console, playback, (id, &widget.kind), source, turn.sent);
                    turn.before = self.shown(console, id, source);
                }
            }
            if !turns.is_empty() {
                self.turns.insert(id, turns);
            }
        }
    }

    /// The value that a control of a widget has right now.
    fn shown(&self, console: &Console, id: WidgetId, source: (u16, u32)) -> u8 {
        self.light_at(console, id, source).unwrap_or(0)
    }

    fn light_at(&self, console: &Console, id: WidgetId, source: (u16, u32)) -> Option<u8> {
        let lights = self.lights_of(console, id).into_iter().map(|(_, light)| light);
        let mut own = lights.filter(|light| (light.universe, light.channel) == source);
        own.next().map(|light| light.signal.value)
    }

    /// Takes note of a value that must not change anything. What a fader moves would jump to it with the next
    /// one, so the fader has to reach it first.
    pub fn keep_out(&mut self, layout: &Layout, source: (u16, u32), value: u8) {
        if layout.grand_master.control == Some(source) {
            self.kept_out.insert((None, source), value);
        }
        let is_used = |trigger: &Trigger| is_control(trigger, source);
        for (id, kind) in self.listeners(&layout.console, &is_used) {
            match layout.handling.get(&source) {
                None => {}
                Some(Handling::ExtraPress) => continue,
                Some(Handling::Encoder { .. }) => {
                    self.turn_of(id, source, false).take(value);
                    continue;
                }
                // Back in the middle, it must not go on turning.
                Some(Handling::Relative { .. }) => {
                    if value == REST {
                        self.turn_of(id, source, true).input = value;
                    }
                    continue;
                }
            }
            match kind {
                WidgetKind::Slider(slider) if slider.catch && is_used(&slider.trigger) => {
                    // Nobody knows where the fader of a closed page is.
                    if self.is_open(&layout.console, id) {
                        let part = if slider.inverted { 255 - value } else { value };
                        self.last_input.insert(id, part);
                    }
                }
                _ if is_fader(kind, &is_used) => {
                    self.kept_out.insert((Some(id), source), value);
                }
                _ => {}
            }
        }
    }

    /// Whether a control may move this. A fader that moved without the show first has to reach what is shown.
    fn is_back(&mut self, at: (Option<WidgetId>, (u16, u32)), shown: Option<u8>, new: u8) -> bool {
        let Some(last) = self.kept_out.remove(&at) else { return true };
        let is_back = shown.is_none_or(|shown| has_reached(shown, last, new));
        if !is_back {
            self.kept_out.insert(at, new);
        }
        is_back
    }

    /// One widget gets a value of its control.
    fn hear(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        (id, kind): (WidgetId, &WidgetKind),
        source: (u16, u32),
        value: u8,
    ) {
        let is_used = |trigger: &Trigger| is_control(trigger, source);
        match kind {
            WidgetKind::Label => {}
            WidgetKind::Frame(frame) => {
                if value > 0 {
                    self.operate_frame(console, playback, id, frame, &is_used);
                }
            }
            WidgetKind::CueList(list) => {
                self.cue_input(console, playback, id, list, source, value);
            }
            WidgetKind::Clock(clock) => {
                for (number, (trigger, action)) in clock_buttons(clock).into_iter().enumerate() {
                    if is_used(trigger) && self.is_press(id, number, value) {
                        self.use_clock(console, playback, id, action);
                    }
                }
            }
            WidgetKind::AudioTriggers(triggers) => {
                if is_used(&triggers.volume) {
                    self.set_input_volume(id, scale(value, 0, 100));
                    self.is_there_already(console, id, (source, value));
                } else if self.is_press(id, 0, value) {
                    self.toggle_listening(console, playback, id);
                }
            }
            WidgetKind::Matrix(matrix) if is_used(&matrix.fader) => {
                // Otherwise a fader at 0 would stop a matrix that something else has started.
                if value != self.value(id) {
                    self.slide(console, playback, id, value);
                }
                self.is_there_already(console, id, (source, value));
            }
            WidgetKind::Matrix(matrix) => {
                for (number, control) in (0..).zip(&matrix.controls) {
                    if !is_used(&control.trigger) {
                        continue;
                    }
                    if let MatrixSetting::Knob(..) = control.sets {
                        let action = MatrixAction::Turn(number, value);
                        self.change_matrix(console, playback, id, &action);
                        let part = 1 + usize::from(number);
                        self.are_there_already(console, id, part..part + 1, (source, value));
                    } else if value > 0 {
                        let action = MatrixAction::Press(number);
                        self.change_matrix(console, playback, id, &action);
                    }
                }
            }
            WidgetKind::XyPad(pad) => {
                let is_fader = self
                    .use_pad(console, id, |own, pad| own.input(id, pad, playback, &is_used, value));
                if is_fader {
                    self.are_there_already(console, id, 0..2, (source, value));
                } else if value > 0
                    && let Some(number) =
                        pad.presets.iter().position(|preset| is_used(&preset.trigger))
                {
                    let action = PadAction::Preset(number as u16);
                    self.use_pad(console, id, |own, pad| own.act(id, pad, playback, action));
                }
            }
            WidgetKind::Button(_) if value > 0 => self.press(console, playback, None, id),
            WidgetKind::Button(_) => {
                self.release(console, playback, None, id);
                // Some controllers change the light themselves when a button is released.
                self.lights.remove(&(id, 0));
                self.stale.insert(id);
            }
            WidgetKind::Slider(slider) if is_used(&slider.trigger) => {
                let part = if slider.inverted { 255 - value } else { value };
                if slider.catch && !self.catches(id, part) {
                    return;
                }
                let (low, high) = slider.range();
                self.slide(console, playback, id, scale(part, low, high));
                self.is_there_already(console, id, (source, value));
            }
            WidgetKind::Slider(_) => self.operate_slider(console, playback, None, id, value > 0),
            WidgetKind::SpeedDial(dial) if is_used(&dial.fader) && !is_used(&dial.tap) => {
                let (from, to) = dial.range;
                let span = f64::from(to) - f64::from(from);
                let time = (f64::from(value) * span / 255.0 + f64::from(from)) as u32;
                self.dial(console, playback, id, DialAction::Time(time));
                self.is_there_already(console, id, (source, value));
            }
            // Like in QLC+, a control only does the first thing of a dial that it is for, and
            // a key does all of them.
            WidgetKind::SpeedDial(dial) if value > 0 => {
                self.use_dial(console, playback, id, dial, &is_used, true);
            }
            WidgetKind::SpeedDial(dial)
                if [&dial.tap, &dial.double, &dial.halve, &dial.reset, &dial.apply]
                    .into_iter()
                    .any(is_used) => {}
            // Like in QLC+, letting go of a preset counts too, so one that stops everything
            // only does so while it is held.
            WidgetKind::SpeedDial(dial) => {
                self.use_presets(console, playback, id, dial, &is_used);
            }
        }
    }

    /// Its reset or flash button.
    fn operate_slider(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        by: Option<u64>,
        id: WidgetId,
        down: bool,
    ) {
        if level_of(console, id).is_some() {
            if down {
                self.let_go(playback, id);
            }
        } else if down {
            self.press(console, playback, by, id);
        } else {
            self.release(console, playback, by, id);
        }
    }

    /// A slider that was out of reach has to be caught again.
    fn forget_faders(&mut self, console: &Console) {
        let mut last = std::mem::take(&mut self.last_input);
        last.retain(|&id, _| self.is_usable(console, id) && self.is_open(console, id));
        self.last_input = last;
    }

    /// Whether the fader of the controller has reached or passed the slider.
    fn catches(&mut self, id: WidgetId, new: u8) -> bool {
        let caught =
            self.last_input.get(&id).is_some_and(|&last| has_reached(self.value(id), last, new));
        self.last_input.insert(id, new);
        caught
    }

    fn press_key(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        by: Option<u64>,
        key: String,
        page: Option<WidgetId>,
    ) {
        let is_used = |trigger: &Trigger| trigger.key.as_deref() == Some(&*key);
        let mut held = BTreeSet::new();
        if let Some(page) = page_opened_by(console, &is_used) {
            return self.open(console, page);
        }
        for (id, kind) in self.listeners(console, &is_used) {
            let is_shown = match page {
                Some(page) => page == page_of(console, id),
                None => self.is_open(console, id),
            };
            if !is_shown {
                continue;
            }
            match kind {
                WidgetKind::Label => {}
                WidgetKind::Frame(frame) => {
                    self.operate_frame(console, playback, id, frame, &is_used);
                }
                WidgetKind::CueList(list) => {
                    let mut buttons = cue_buttons(list).into_iter();
                    if let Some((_, action)) = buttons.find(|(trigger, _)| is_used(trigger)) {
                        self.cue(console, playback, id, action);
                    }
                }
                WidgetKind::Clock(clock) => {
                    let mut buttons = clock_buttons(clock).into_iter();
                    if let Some((_, action)) = buttons.find(|(trigger, _)| is_used(trigger)) {
                        self.use_clock(console, playback, id, action);
                    }
                }
                WidgetKind::AudioTriggers(triggers) => {
                    if is_used(&triggers.toggle) {
                        self.toggle_listening(console, playback, id);
                    }
                }
                WidgetKind::Matrix(matrix) => {
                    for (number, control) in (0..).zip(&matrix.controls) {
                        if is_used(&control.trigger) {
                            let action = MatrixAction::Press(number);
                            self.change_matrix(console, playback, id, &action);
                        }
                    }
                }
                WidgetKind::XyPad(pad) => {
                    for (number, preset) in pad.presets.iter().enumerate() {
                        if is_used(&preset.trigger) {
                            let action = PadAction::Preset(number as u16);
                            self.use_pad(console, id, |own, pad| {
                                own.act(id, pad, playback, action)
                            });
                        }
                    }
                }
                WidgetKind::Button(_) => {
                    held.insert(id);
                    self.press(console, playback, by, id);
                }
                WidgetKind::Slider(_) => {
                    held.insert(id);
                    self.operate_slider(console, playback, by, id, true);
                }
                WidgetKind::SpeedDial(dial) => {
                    self.use_dial(console, playback, id, dial, &is_used, false);
                }
            }
        }
        if !held.is_empty() {
            self.held_keys.entry((by, key)).or_default().extend(held);
        }
    }

    fn let_go_of_key(
        &mut self,
        console: &Console,
        playback: &mut Playback,
        by: Option<u64>,
        key: String,
    ) {
        for id in self.held_keys.remove(&(by, key)).unwrap_or_default() {
            match console.get(&id).map(|widget| &widget.kind) {
                Some(WidgetKind::Button(_)) => self.release(console, playback, by, id),
                Some(WidgetKind::Slider(_)) => {
                    self.operate_slider(console, playback, by, id, false);
                }
                _ => {}
            }
        }
    }
}

fn is_control(trigger: &Trigger, source: (u16, u32)) -> bool {
    trigger.control.is_some_and(|control| (control.universe, control.channel) == source)
}

/// The outermost frame around a widget.
fn page_of(console: &Console, id: WidgetId) -> WidgetId {
    frames_above(console, id).last().map_or(id, |(top, _)| top)
}

/// The page of the console that a key or control opens.
fn page_opened_by(console: &Console, is_used: &dyn Fn(&Trigger) -> bool) -> Option<WidgetId> {
    let opens = |id: &WidgetId| console[id].frame().is_some_and(|frame| is_used(&frame.enable));
    console_pages(console).into_iter().find(opens)
}

/// The frames that a widget is in, from the inside out.
fn frames_above(console: &Console, id: WidgetId) -> impl Iterator<Item = (WidgetId, &Frame)> {
    let above = move |id: WidgetId| {
        let parent = console.get(&id)?.parent?;
        Some((parent, console.get(&parent)?.frame()?))
    };
    std::iter::successors(above(id), move |(id, _)| above(*id))
}

/// Everything in a frame, including what is in frames in it.
fn below(console: &Console, frame: WidgetId) -> Vec<WidgetId> {
    let is_inside = |id: &WidgetId| frames_above(console, *id).any(|(above, _)| above == frame);
    console.keys().copied().filter(is_inside).collect()
}

/// The nearest solo frame around a widget.
fn solo_above(console: &Console, id: WidgetId) -> Option<(WidgetId, Solo)> {
    frames_above(console, id).find_map(|(id, frame)| Some((id, frame.solo?)))
}

fn level_of(console: &Console, id: WidgetId) -> Option<&Level> {
    match &console.get(&id)?.kind {
        WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => Some(level),
        _ => None,
    }
}

fn speed_dial(widget: &Widget) -> Option<&SpeedDial> {
    match &widget.kind {
        WidgetKind::SpeedDial(dial) => Some(dial),
        _ => None,
    }
}

fn clock(console: &Console, id: WidgetId) -> Option<&Clock> {
    match &console.get(&id)?.kind {
        WidgetKind::Clock(clock) => Some(clock),
        _ => None,
    }
}

fn audio_triggers(console: &Console, id: WidgetId) -> Option<&AudioTriggers> {
    match &console.get(&id)?.kind {
        WidgetKind::AudioTriggers(triggers) => Some(triggers),
        _ => None,
    }
}

fn matrix_widget(console: &Console, id: WidgetId) -> Option<&MatrixWidget> {
    match &console.get(&id)?.kind {
        WidgetKind::Matrix(matrix) => Some(matrix),
        _ => None,
    }
}

fn clock_buttons(clock: &Clock) -> [(&Trigger, ClockAction); 2] {
    [(&clock.play, ClockAction::Toggle), (&clock.reset, ClockAction::Reset)]
}

fn cue_list(console: &Console, id: WidgetId) -> Option<&CueList> {
    match &console.get(&id)?.kind {
        WidgetKind::CueList(list) => Some(list),
        _ => None,
    }
}

fn xy_pad(console: &Console, id: WidgetId) -> Option<&XyPad> {
    match &console.get(&id)?.kind {
        WidgetKind::XyPad(pad) => Some(pad),
        _ => None,
    }
}

/// If two of them have the same control or key, only the first one counts, like in QLC+.
fn cue_buttons(list: &CueList) -> [(&Trigger, CueAction); 4] {
    [
        (&list.next, CueAction::Next),
        (&list.previous, CueAction::Previous),
        (&list.play, CueAction::Play),
        (&list.stop, CueAction::Stop),
    ]
}

/// The widgets that hold the same flash as this one, with itself. Empty if it does not flash.
fn flashed_with(console: &Console, id: WidgetId) -> Vec<WidgetId> {
    match console.get(&id).map(|widget| &widget.kind) {
        Some(WidgetKind::Button(Button {
            action: ButtonAction::Flash { function: Some(function), .. },
            ..
        })) => buttons_of(console, *function),
        Some(WidgetKind::Slider(Slider {
            drives: SliderDrives::Function { flash: Some(_), .. },
            ..
        })) => vec![id],
        _ => Vec::new(),
    }
}

/// The buttons that toggle or flash a function.
fn buttons_of(console: &Console, function: FunctionId) -> Vec<WidgetId> {
    let is_button = |widget: &Widget| matches!(widget.kind, WidgetKind::Button(_));
    let uses = |widget: &Widget| is_button(widget) && widget.function() == Some(function);
    console.iter().filter(|(_, widget)| uses(widget)).map(|(&id, _)| id).collect()
}

/// From the range of a controller to the range of a slider.
fn scale(value: u8, low: u8, high: u8) -> u8 {
    low + (u32::from(value) * u32::from(high - low) / 255) as u8
}

/// What a level slider gives the channels that mix its colour. Copied from QLC+.
fn mix(level: &Level, value: u8, colour: Option<u32>) -> Vec<(Colour, u8)> {
    let [_, red, green, blue] = colour.unwrap_or(0).to_be_bytes();
    let [red, green, blue] = lighter([red, green, blue], lightness(level, value));
    match level.colour {
        ClickAndGo::Rgb => {
            vec![(Colour::Red, red), (Colour::Green, green), (Colour::Blue, blue)]
        }
        ClickAndGo::Cmy => {
            let max = u32::from(red.max(green).max(blue));
            let part =
                |value: u8| ((max - u32::from(value)) * 255).checked_div(max).unwrap_or(0) as u8;
            vec![
                (Colour::Cyan, part(red)),
                (Colour::Magenta, part(green)),
                (Colour::Yellow, part(blue)),
            ]
        }
        _ => Vec::new(),
    }
}

/// What a level slider makes of its colour, 0xRRGGBB. Black at the bottom, white at the top.
pub fn level_shade(level: &Level, value: u8, colour: u32) -> u32 {
    let [_, parts @ ..] = colour.to_be_bytes();
    let [red, green, blue] = lighter(parts, lightness(level, value));
    u32::from_be_bytes([0, red, green, blue])
}

/// Of the colour of a level slider, in percent. 100 is the colour itself.
fn lightness(level: &Level, value: u8) -> u32 {
    let span = u32::from(level.high.saturating_sub(level.low)).max(1);
    u32::from(value.saturating_sub(level.low)) * 200 / span
}

/// Like `QColor::lighter`: past its brightest, the colour goes on towards white.
fn lighter(colour: [u8; 3], percent: u32) -> [u8; 3] {
    let parts = colour.map(|part| f64::from(part) / 255.0);
    let max = parts.into_iter().fold(0.0, f64::max);
    if max == 0.0 {
        return colour;
    }
    let bright = max * f64::from(percent) / 100.0;
    let white = (bright - 1.0).max(0.0);
    let min = parts.into_iter().fold(1.0, f64::min);
    let saturation = 1.0 - min / max;
    let kept = if saturation > 0.0 { (saturation - white).max(0.0) / saturation } else { 0.0 };
    parts.map(|part| {
        let pale = 1.0 - (1.0 - part / max) * kept;
        (pale * bright.min(1.0) * 255.0).round() as u8
    })
}
