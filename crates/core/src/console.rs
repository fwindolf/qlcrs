use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::clock::DAY;
use crate::{
    BandScale, CommandError, FixtureId, FunctionId, MATRIX_COLOURS, MOST_BANDS, MatrixPart,
    MatrixSetting, MatrixWidget, PatternRef, Show,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WidgetId(pub u32);

/// The virtual console: a desk of buttons and faders that the user builds.
///
/// Widgets are kept in one list, so that an edit of one of them does not touch the others.
pub type Console = BTreeMap<WidgetId, Widget>;

/// One element of the console, on the screen and for controllers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widget {
    /// The frame it is in. `None` for the pages of the console itself.
    pub parent: Option<WidgetId>,
    /// The page of its frame on which it can be seen and used.
    #[serde(default)]
    pub page: u16,
    /// Where widgets overlap, the one with the highest layer covers the others.
    #[serde(default)]
    pub layer: u32,
    pub caption: String,
    /// Relative to its frame.
    pub area: Area,
    #[serde(default)]
    pub style: Style,
    pub kind: WidgetKind,
}

/// In pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The room for widgets in pixels. In shows from QLC+ 5, the [`Widget::area`] of each page counts
/// instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleSize {
    pub width: u32,
    pub height: u32,
}

impl Default for ConsoleSize {
    fn default() -> Self {
        Self { width: 1920, height: 1080 }
    }
}

/// The console that is not in use. Nothing in it operates the show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpareConsole {
    pub widgets: Console,
    pub size: ConsoleSize,
    /// Whether it was there before the other one, so that both keep their names.
    pub is_first: bool,
}

/// What the grand master does. Its value is a part of the playback and not of the show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrandMaster {
    /// Changes all channels, and not only those for intensity.
    pub all_channels: bool,
    /// Cuts what is above its value, instead of dimming everything in proportion.
    pub limits: bool,
    /// Up is less.
    pub inverted: bool,
    /// Not shown at the console.
    pub hidden: bool,
    /// The fader of a controller that moves it, by universe and channel.
    pub control: Option<(u16, u32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Border {
    #[default]
    None,
    Sunken,
    Raised,
}

/// Colours are 0xRRGGBB. `None` leaves the choice to the program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub background: Option<u32>,
    pub foreground: Option<u32>,
    /// Path of a picture behind the widget.
    pub picture: Option<String>,
    /// In the notation of Qt, such as `Arial,12,-1,5,50,0,0,0,0,0`.
    pub font: Option<String>,
    #[serde(default)]
    pub border: Border,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetKind {
    Frame(Frame),
    Button(Button),
    Slider(Slider),
    SpeedDial(SpeedDial),
    CueList(CueList),
    XyPad(XyPad),
    Clock(Clock),
    AudioTriggers(AudioTriggers),
    Matrix(MatrixWidget),
    /// Only shows its caption.
    Label,
}

/// What operates a widget besides the mouse.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trigger {
    pub control: Option<Control>,
    /// In the notation of Qt, such as `Ctrl+A`.
    pub key: Option<String>,
}

/// A button or fader of a controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Control {
    pub universe: u16,
    pub channel: u32,
    pub feedback: Feedback,
}

/// What the controller shows for each state of the widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feedback {
    pub off: Signal,
    pub on: Signal,
    /// The function runs, but something else started it.
    pub elsewhere: Signal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signal {
    pub value: u8,
    /// Selects a kind of light, such as blinking. How depends on the device. `None` is the one for
    /// [`Feedback::on`].
    pub variant: Option<u8>,
}

impl Default for Feedback {
    fn default() -> Self {
        let signal = |value| Signal { value, variant: None };
        Self { off: signal(0), on: signal(255), elsewhere: signal(255) }
    }
}

impl Feedback {
    pub fn lights(&self) -> PadLights {
        let Self { off, on, elsewhere } = self;
        PadLights { off: off.variant, on: on.variant, elsewhere: elsewhere.variant }
    }

    /// Keeps the values, which are the colours on most controllers.
    pub fn set_lights(&mut self, lights: PadLights) {
        self.off.variant = lights.off;
        self.on.variant = lights.on;
        self.elsewhere.variant = lights.elsewhere;
    }
}

/// The kinds of light of a pad, such as dim, bright and blinking. See [`Signal::variant`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PadLights {
    pub off: Option<u8>,
    pub on: Option<u8>,
    pub elsewhere: Option<u8>,
}

impl PadLights {
    /// The lights that most buttons have. QLC+ saves them with each button only, so this is how a
    /// show remembers what is usual in it. `None` if no button has a pad.
    /// With `by_layout`, keys with lights of their own do not count.
    pub fn usual(show: &Show, by_layout: bool) -> Option<Self> {
        let mut counts = BTreeMap::<_, usize>::new();
        let pads = show.pads_with_kinds(by_layout).into_iter();
        let pads = pads.filter_map(|id| show.console[&id].pad());
        for lights in pads.map(Feedback::lights) {
            *counts.entry(lights).or_default() += 1;
        }
        // Of equally many, always the same.
        counts.into_iter().rev().max_by_key(|&(_, count)| count).map(|(lights, _)| lights)
    }
}

/// Holds other widgets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub solo: Option<Solo>,
    /// The widgets in a disabled frame do nothing.
    pub enabled: bool,
    pub enable: Trigger,
    pub show_header: bool,
    pub show_enable_button: bool,
    pub collapsed: bool,
    /// The editor may add widgets to it.
    #[serde(default = "yes")]
    pub allows_widgets: bool,
    /// The editor may change its size.
    #[serde(default = "yes")]
    pub allows_resizing: bool,
    /// `None` for a frame without pages.
    pub pages: Option<Pages>,
}

fn yes() -> bool {
    true
}

/// A new frame of QLC+ 4.
impl Default for Frame {
    fn default() -> Self {
        Self {
            solo: None,
            enabled: true,
            enable: Trigger::default(),
            show_header: true,
            show_enable_button: true,
            collapsed: false,
            allows_widgets: true,
            allows_resizing: true,
            pages: None,
        }
    }
}

impl Frame {
    /// The page that it opens with. All widgets of a frame without pages are on page 0.
    pub fn first_page(&self) -> u16 {
        self.pages.as_ref().map_or(0, |pages| pages.first)
    }

    /// A collapsed frame is nothing but its header.
    pub fn has_header(&self) -> bool {
        self.show_header || self.collapsed
    }
}

/// Only one function in the frame runs at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solo {
    /// A slider that starts a function lowers the others by as much as it goes up.
    pub mixing: bool,
    #[serde(default)]
    pub elsewhere: Elsewhere,
}

/// What a solo frame does with functions of its buttons that something else has started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Elsewhere {
    /// They go on, like in QLC+ 4.
    #[default]
    GoesOn,
    /// Only the startup function of the show stops. QLC+ 5 calls this to exclude monitored functions.
    OnlyStartupStops,
    /// They stop, too, which is usual in QLC+ 5.
    Stops,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pages {
    /// The page the frame opens with.
    pub first: u16,
    /// After the last page comes the first one again.
    pub wrap: bool,
    pub next: Trigger,
    pub previous: Trigger,
    /// One for each page.
    pub pages: Vec<Page>,
}

impl Pages {
    /// Where the button for the next page leads. `None` if it does nothing.
    pub fn after(&self, page: u16) -> Option<u16> {
        if page < self.last() { Some(page + 1) } else { self.wrap.then_some(0) }
    }

    /// The same for the button for the previous page.
    pub fn before(&self, page: u16) -> Option<u16> {
        page.checked_sub(1).or(self.wrap.then_some(self.last()))
    }

    fn last(&self) -> u16 {
        // A show has fewer pages than that.
        self.pages.len().saturating_sub(1) as u16
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    pub open: Trigger,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub action: ButtonAction,
    pub trigger: Trigger,
    /// Path of a picture.
    pub icon: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonAction {
    /// Starts the function, or stops it.
    Toggle {
        function: Option<FunctionId>,
        /// The level the function starts with, in percent.
        level: Option<u8>,
    },
    /// Shows the function as long as the button is held.
    Flash {
        function: Option<FunctionId>,
        level: Option<u8>,
        /// Wins against everything else, even where the highest value counts.
        force: bool,
        /// Wins against what starts later.
        on_top: bool,
    },
    Blackout,
    StopAll {
        /// In milliseconds.
        fade_out: u32,
    },
}

impl ButtonAction {
    /// Whether it is the same kind of action for the same function.
    pub(crate) fn does_same(&self, other: &Self) -> bool {
        let function = |action: &Self| match action {
            Self::Toggle { function, .. } | Self::Flash { function, .. } => *function,
            _ => None,
        };
        std::mem::discriminant(self) == std::mem::discriminant(other)
            && function(self) == function(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slider {
    pub drives: SliderDrives,
    pub trigger: Trigger,
    pub knob: bool,
    /// The highest value is at the bottom.
    pub inverted: bool,
    pub percent: bool,
    /// A fader of the controller only takes over once it passes the current value.
    pub catch: bool,
}

impl Slider {
    /// The lowest and the highest value.
    pub fn range(&self) -> (u8, u8) {
        match &self.drives {
            SliderDrives::Level(level) => (level.low, level.high),
            _ => (0, 255),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SliderDrives {
    /// Sets channels directly.
    Level(Level),
    /// Starts a function and sets its level.
    Function {
        function: Option<FunctionId>,
        /// A button at the slider that brings the function to its full level while it is held.
        flash: Option<Trigger>,
    },
    /// The level of all other widgets in the frame.
    Submaster { value: u8 },
    /// The level of everything, like the grand master beside the console. QLC+ 4 does not have it.
    GrandMaster,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    /// The channels as positions in their fixture.
    pub channels: Vec<(FixtureId, u16)>,
    pub low: u8,
    pub high: u8,
    pub value: u8,
    /// The slider follows the channels until it is moved.
    pub follows: Option<Trigger>,
    pub colour: ClickAndGo,
}

/// Shows the time, and can start functions at a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    pub kind: ClockKind,
    /// The functions start at their times. A countdown starts all of them at its end.
    pub enabled: bool,
    pub entries: Vec<ClockEntry>,
    /// Starts and pauses it, see [`ClockAction::Toggle`](crate::ClockAction::Toggle).
    pub play: Trigger,
    pub reset: Trigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockKind {
    TimeOfDay,
    Stopwatch,
    /// From this many seconds.
    Countdown(u32),
}

/// A function that a clock starts. The times are seconds since midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockEntry {
    pub function: FunctionId,
    pub start: u32,
    /// Until then, the function also starts late, for example when the show is opened.
    pub stop: Option<u32>,
    /// From Monday on. None of them means every day.
    pub days: [bool; 7],
    /// Starts again when it ends, until `stop` or midnight.
    pub repeats: bool,
}

/// Sets the speeds of functions, by hand or by tapping the beat.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeedDial {
    /// In milliseconds. Can be [`FOREVER`](crate::FOREVER).
    pub time: u32,
    pub functions: Vec<DialFunction>,
    pub presets: Vec<DialPreset>,
    /// The time at both ends of the fader of a controller.
    pub range: (u32, u32),
    /// Only its control counts.
    pub fader: Trigger,
    pub tap: Trigger,
    pub double: Trigger,
    pub halve: Trigger,
    /// Takes back doubling and halving.
    pub reset: Trigger,
    /// Sends the time to the functions again.
    pub apply: Trigger,
    /// A new time takes back doubling and halving.
    pub resets_factor: bool,
    /// What can be seen of the dial.
    pub parts: BTreeSet<DialPart>,
}

/// What a function gets from a speed dial. `None` leaves the time as it is.
///
/// The factors are in thousandths, and like in QLC+, 62 is a sixteenth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialFunction {
    pub function: FunctionId,
    pub fade_in: Option<u32>,
    pub fade_out: Option<u32>,
    pub duration: Option<u32>,
}

/// A button that sets a time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialPreset {
    pub name: String,
    /// For [`FOREVER`](crate::FOREVER), the second press brings the time before it back.
    pub time: u32,
    pub trigger: Trigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DialPart {
    PlusMinus,
    Dial,
    Tap,
    Hours,
    Minutes,
    Seconds,
    Milliseconds,
    Factor,
    Apply,
}

/// Plays the steps of a chaser as cues, one after the other or by hand.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueList {
    /// A chaser or sequence.
    pub function: Option<FunctionId>,
    pub buttons: PlayButtons,
    pub skip: SkipWhenStopped,
    pub side_fader: SideFader,
    pub play: Trigger,
    pub stop: Trigger,
    pub next: Trigger,
    pub previous: Trigger,
    /// Only its control counts.
    pub fader: Trigger,
}

/// What the two buttons of a cue list do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayButtons {
    /// Play and pause, and stop.
    #[default]
    PlayPause,
    /// Play and stop, and pause.
    PlayStop,
}

/// What the next and the previous button of a cue list do while it does not run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkipWhenStopped {
    /// Next starts with the first cue, and previous with the last one.
    #[default]
    PlayFirst,
    /// Starts with the cue after or before the selected one.
    PlayNext,
    /// Selects the cue after or before the selected one.
    Select,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SideFader {
    #[default]
    None,
    /// Fades from the current cue to the next one.
    Crossfade,
    /// Each position belongs to a cue. The first one is at the top.
    Steps,
}

/// Moves the heads of fixtures with one point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct XyPad {
    /// Heads without pan and tilt stay where they are.
    pub heads: Vec<PadHead>,
    /// Where it is when the show is opened. The heads only follow once it moves.
    pub position: PadPoint,
    /// The area for controllers and effects.
    pub range: PadRange,
    /// Up on the pad is up on stage.
    pub inverted: bool,
    pub presets: Vec<PadPreset>,
    /// Of these, only the controls count. While an effect of a preset runs, pan and tilt set the
    /// start of its area, and width and height the end.
    pub pan: Trigger,
    pub pan_fine: Trigger,
    pub tilt: Trigger,
    pub tilt_fine: Trigger,
    pub width: Trigger,
    pub height: Trigger,
}

/// A place on an XY pad, from 0 to 256, with the origin at the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PadPoint {
    pub x: f64,
    pub y: f64,
}

// Commands with other numbers are refused.
impl Eq for PadPoint {}

/// Where an area of an XY pad starts and ends, from 0 to 256.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadRange {
    pub x: (u16, u16),
    pub y: (u16, u16),
}

impl Default for PadRange {
    fn default() -> Self {
        Self { x: (0, 256), y: (0, 256) }
    }
}

impl PadRange {
    pub fn is_empty(self) -> bool {
        self.x.0 >= self.x.1 || self.y.0 >= self.y.1
    }

    pub(crate) fn ordered(self) -> Self {
        let order = |(from, to): (u16, u16)| (from.min(to).min(256), from.max(to).min(256));
        Self { x: order(self.x), y: order(self.y) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadHead {
    pub fixture: FixtureId,
    pub head: u16,
    pub x: PadAxis,
    pub y: PadAxis,
}

/// How far a head follows an XY pad on one axis, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PadAxis {
    pub low: f64,
    pub high: f64,
    pub reverse: bool,
}

// Commands with other numbers are refused.
impl Eq for PadAxis {}

impl Default for PadAxis {
    fn default() -> Self {
        Self { low: 0.0, high: 1.0, reverse: false }
    }
}

impl PadAxis {
    /// The 16-bit value for a place from 0 to 1. The order of the arithmetic is that of QLC+.
    pub(crate) fn at(self, part: f64) -> u16 {
        let (from, to) = if self.reverse { (self.high, self.low) } else { (self.low, self.high) };
        ((to - from) * 65535.0 * part + from * 65535.0 + 0.5).floor() as u16
    }

    /// The place from 0 to 1 that a 16-bit value belongs to. None if it only has one value.
    fn place_of(self, value: u16) -> Option<f64> {
        let (from, to) = if self.reverse { (self.high, self.low) } else { (self.low, self.high) };
        let part = (f64::from(value) / 65535.0 - from) / (to - from);
        (from != to).then(|| part.clamp(0.0, 1.0))
    }
}

impl PadHead {
    /// The 16-bit values of pan and tilt for a place on the pad.
    pub fn aim(&self, at: PadPoint, inverted: bool) -> (u16, u16) {
        let y = if inverted { 256.0 - at.y } else { at.y };
        (self.x.at(at.x / 256.0), self.y.at(y / 256.0))
    }

    /// The place on the pad that sends the head there.
    pub fn place_of(&self, (pan, tilt): (u16, u16), inverted: bool) -> Option<PadPoint> {
        let (x, y) = (self.x.place_of(pan)?, self.y.place_of(tilt)?);
        Some(PadPoint { x: x * 256.0, y: if inverted { 1.0 - y } else { y } * 256.0 })
    }
}

/// QLC+ numbers the presets of speed dials and XY pads from here on. Their other controls have the numbers below.
pub const FIRST_PRESET: u32 = 16;

/// A button of an XY pad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadPreset {
    pub name: String,
    pub action: PresetAction,
    pub trigger: Trigger,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresetAction {
    Position(PadPoint),
    /// Runs an effect inside the area of the pad.
    Effect(Option<FunctionId>),
    /// Starts a scene, whose heads the pad then moves away from where the scene puts them.
    Scene(Option<FunctionId>),
    /// Moves only these heads from now on.
    Heads(Vec<(FixtureId, u16)>),
}

impl PresetAction {
    pub(crate) fn function(&self) -> Option<FunctionId> {
        match self {
            Self::Effect(function) | Self::Scene(function) => *function,
            Self::Position(_) | Self::Heads(_) => None,
        }
    }
}

/// Acts on how loud the sound input is, as a whole and by frequency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioTriggers {
    /// How many bands of frequencies there are, up to [`MOST_BANDS`].
    pub bands: u8,
    pub scale: BandScale,
    /// Turns it on or off.
    pub toggle: Trigger,
    /// How much of the input counts.
    pub volume: Trigger,
    /// Those that do something: 0 is the volume, and the bands follow from low to high frequencies.
    pub bars: BTreeMap<u8, AudioBar>,
}

/// A new one of QLC+.
impl Default for AudioTriggers {
    fn default() -> Self {
        Self {
            bands: 16,
            scale: BandScale::default(),
            toggle: Trigger::default(),
            volume: Trigger::default(),
            bars: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioBar {
    pub name: String,
    /// Below this value it is quiet.
    pub low: u8,
    /// From this value on it is loud.
    pub high: u8,
    /// Only every so many times that it gets loud count for speed dials and cue lists.
    pub divisor: u16,
    pub drives: BarDrives,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarDrives {
    /// They get the value of the bar.
    Channels(Vec<(FixtureId, u16)>),
    /// Runs from when it gets loud until it is quiet.
    Function(Option<FunctionId>),
    /// Holds a button while it is loud, moves a slider, taps a speed dial or goes to the next cue. Other
    /// widgets do not react, and the widget may not exist.
    Widget(Option<WidgetId>),
}

/// What the button above a level slider offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClickAndGo {
    #[default]
    Nothing,
    /// Shades of the colour that the channels mix.
    Single,
    Rgb,
    Cmy,
    /// The capabilities of the channel, such as gobos.
    Preset,
}

/// The pages of a console in their order, see [`Widget::is_page`].
pub fn console_pages(console: &Console) -> Vec<WidgetId> {
    let mut pages: Vec<_> = console.iter().filter(|(_, widget)| widget.is_page()).collect();
    pages.sort_by_key(|(id, widget)| (widget.layer, **id));
    pages.into_iter().map(|(id, _)| *id).collect()
}

impl Widget {
    pub fn frame(&self) -> Option<&Frame> {
        match &self.kind {
            WidgetKind::Frame(frame) => Some(frame),
            _ => None,
        }
    }

    /// Whether it is a frame around everything. The one of QLC+ 4 has no place of its own, and QLC+ 5
    /// has one for each page of the console.
    pub fn is_page(&self) -> bool {
        let Some(frame) = self.frame().filter(|frame| frame.solo.is_none()) else { return false };
        let is_at_corner = (self.area.x, self.area.y) == (0, 0) && !frame.show_header;
        self.parent.is_none() && (is_at_corner || self.area == Area::default())
    }

    /// Everything that a key or a controller can operate.
    pub fn triggers(&self) -> Vec<&Trigger> {
        match &self.kind {
            WidgetKind::Label => vec![],
            WidgetKind::Frame(frame) => {
                let mut triggers = vec![&frame.enable];
                if let Some(pages) = &frame.pages {
                    triggers.extend([&pages.next, &pages.previous]);
                    triggers.extend(pages.pages.iter().map(|page| &page.open));
                }
                triggers
            }
            WidgetKind::Button(button) => vec![&button.trigger],
            WidgetKind::Slider(slider) => {
                let other = match &slider.drives {
                    SliderDrives::Level(level) => level.follows.as_ref(),
                    SliderDrives::Function { flash, .. } => flash.as_ref(),
                    SliderDrives::Submaster { .. } | SliderDrives::GrandMaster => None,
                };
                [&slider.trigger].into_iter().chain(other).collect()
            }
            WidgetKind::SpeedDial(SpeedDial {
                fader,
                tap,
                double,
                halve,
                reset,
                apply,
                presets,
                ..
            }) => {
                let presets = presets.iter().map(|preset| &preset.trigger);
                [fader, tap, double, halve, reset, apply].into_iter().chain(presets).collect()
            }
            WidgetKind::Clock(clock) => vec![&clock.play, &clock.reset],
            WidgetKind::AudioTriggers(AudioTriggers { toggle, volume, .. }) => vec![toggle, volume],
            WidgetKind::Matrix(MatrixWidget { fader, controls, .. }) => {
                let controls = controls.iter().map(|control| &control.trigger);
                [fader].into_iter().chain(controls).collect()
            }
            WidgetKind::CueList(CueList { play, stop, next, previous, fader, .. }) => {
                vec![fader, next, previous, play, stop]
            }
            WidgetKind::XyPad(XyPad {
                pan,
                pan_fine,
                tilt,
                tilt_fine,
                width,
                height,
                presets,
                ..
            }) => {
                let presets = presets.iter().map(|preset| &preset.trigger);
                [pan, pan_fine, tilt, tilt_fine, width, height].into_iter().chain(presets).collect()
            }
        }
    }

    /// The same as [`Self::triggers`].
    pub(crate) fn triggers_mut(&mut self) -> Vec<&mut Trigger> {
        match &mut self.kind {
            WidgetKind::Label => vec![],
            WidgetKind::Frame(frame) => {
                let mut triggers = vec![&mut frame.enable];
                if let Some(pages) = &mut frame.pages {
                    triggers.extend([&mut pages.next, &mut pages.previous]);
                    triggers.extend(pages.pages.iter_mut().map(|page| &mut page.open));
                }
                triggers
            }
            WidgetKind::Button(button) => vec![&mut button.trigger],
            WidgetKind::Slider(slider) => {
                let other = match &mut slider.drives {
                    SliderDrives::Level(level) => level.follows.as_mut(),
                    SliderDrives::Function { flash, .. } => flash.as_mut(),
                    SliderDrives::Submaster { .. } | SliderDrives::GrandMaster => None,
                };
                [&mut slider.trigger].into_iter().chain(other).collect()
            }
            WidgetKind::SpeedDial(SpeedDial {
                fader,
                tap,
                double,
                halve,
                reset,
                apply,
                presets,
                ..
            }) => {
                let presets = presets.iter_mut().map(|preset| &mut preset.trigger);
                [fader, tap, double, halve, reset, apply].into_iter().chain(presets).collect()
            }
            WidgetKind::Clock(clock) => vec![&mut clock.play, &mut clock.reset],
            WidgetKind::AudioTriggers(AudioTriggers { toggle, volume, .. }) => vec![toggle, volume],
            WidgetKind::Matrix(MatrixWidget { fader, controls, .. }) => {
                let controls = controls.iter_mut().map(|control| &mut control.trigger);
                [fader].into_iter().chain(controls).collect()
            }
            WidgetKind::CueList(CueList { play, stop, next, previous, fader, .. }) => {
                vec![fader, next, previous, play, stop]
            }
            WidgetKind::XyPad(XyPad {
                pan,
                pan_fine,
                tilt,
                tilt_fine,
                width,
                height,
                presets,
                ..
            }) => {
                let presets = presets.iter_mut().map(|preset| &mut preset.trigger);
                [pan, pan_fine, tilt, tilt_fine, width, height].into_iter().chain(presets).collect()
            }
        }
    }

    /// The keys that operate it, in the notation of Qt.
    pub fn keys(&self) -> Vec<String> {
        self.triggers().into_iter().filter_map(|trigger| trigger.key.clone()).collect()
    }

    /// What the pad of a button shows.
    pub fn pad(&self) -> Option<&Feedback> {
        match &self.kind {
            WidgetKind::Button(button) => button.trigger.control.as_ref().map(|c| &c.feedback),
            _ => None,
        }
    }

    pub(crate) fn pad_mut(&mut self) -> Option<&mut Feedback> {
        match &mut self.kind {
            WidgetKind::Button(button) => {
                button.trigger.control.as_mut().map(|control| &mut control.feedback)
            }
            _ => None,
        }
    }

    /// The function that the widget starts.
    pub fn function(&self) -> Option<FunctionId> {
        match &self.kind {
            WidgetKind::Button(button) => match button.action {
                ButtonAction::Toggle { function, .. } | ButtonAction::Flash { function, .. } => {
                    function
                }
                ButtonAction::Blackout | ButtonAction::StopAll { .. } => None,
            },
            WidgetKind::Slider(Slider {
                drives: SliderDrives::Function { function, .. }, ..
            }) => *function,
            WidgetKind::CueList(list) => list.function,
            WidgetKind::Matrix(matrix) => matrix.function,
            _ => None,
        }
    }

    /// Every function that the widget has to do with.
    pub fn functions(&self) -> impl Iterator<Item = FunctionId> {
        let dial = match &self.kind {
            WidgetKind::SpeedDial(dial) => &dial.functions[..],
            _ => &[],
        };
        let presets = match &self.kind {
            WidgetKind::XyPad(pad) => &pad.presets[..],
            _ => &[],
        };
        let clock = match &self.kind {
            WidgetKind::Clock(clock) => &clock.entries[..],
            _ => &[],
        };
        let clock = clock.iter().map(|entry| entry.function);
        let dial = dial.iter().map(|entry| entry.function);
        let presets = presets.iter().filter_map(|preset| preset.action.function());
        let bars = self.bars().filter_map(|bar| match bar.drives {
            BarDrives::Function(function) => function,
            _ => None,
        });
        self.function().into_iter().chain(dial).chain(presets).chain(clock).chain(bars)
    }

    /// Leaves the widget without the function, as QLC+ does when the function is deleted.
    pub(crate) fn remove_function(&mut self, id: FunctionId) {
        if let WidgetKind::SpeedDial(dial) = &mut self.kind {
            dial.functions.retain(|entry| entry.function != id);
        }
        if let WidgetKind::Clock(clock) = &mut self.kind {
            clock.entries.retain(|entry| entry.function != id);
        }
        if let WidgetKind::XyPad(pad) = &mut self.kind {
            for preset in &mut pad.presets {
                if let PresetAction::Effect(function) | PresetAction::Scene(function) =
                    &mut preset.action
                {
                    *function = function.filter(|function| *function != id);
                }
            }
        }
        for bar in self.bars_mut() {
            if let BarDrives::Function(function) = &mut bar.drives {
                *function = function.filter(|function| *function != id);
            }
        }
        if self.function() != Some(id) {
            return;
        }
        match &mut self.kind {
            WidgetKind::Button(button) => match &mut button.action {
                ButtonAction::Toggle { function, .. } | ButtonAction::Flash { function, .. } => {
                    *function = None;
                }
                ButtonAction::Blackout | ButtonAction::StopAll { .. } => {}
            },
            WidgetKind::Slider(Slider {
                drives: SliderDrives::Function { function, .. }, ..
            }) => *function = None,
            WidgetKind::CueList(list) => list.function = None,
            WidgetKind::Matrix(matrix) => matrix.function = None,
            _ => {}
        }
    }

    /// Without the functions and channels that the show does not have, such as a copy from before
    /// they were deleted.
    pub fn only_existing(mut self, show: &Show) -> Self {
        let functions: Vec<_> = self.functions().collect();
        for id in functions.into_iter().filter(|id| !show.functions.contains_key(id)) {
            self.remove_function(id);
        }
        let count = |id| show.fixtures.get(&id).map(|fixture| show.channel_count(fixture));
        self.retain_channels(|&(id, channel)| Some(usize::from(channel)) < count(id));
        let widgets = self.bars().filter_map(|bar| match bar.drives {
            BarDrives::Widget(id) => id,
            _ => None,
        });
        for id in Vec::from_iter(widgets.filter(|id| !show.console.contains_key(id))) {
            self.forget_widget(id);
        }
        if let WidgetKind::XyPad(pad) = &self.kind {
            let mut fixtures: Vec<_> = pad.heads.iter().map(|head| head.fixture).collect();
            for preset in &pad.presets {
                if let PresetAction::Heads(heads) = &preset.action {
                    fixtures.extend(heads.iter().map(|(id, _)| *id));
                }
            }
            for id in fixtures.into_iter().filter(|id| !show.fixtures.contains_key(id)) {
                self.remove_fixture(id);
            }
        }
        self
    }

    /// The names of the scripts that its buttons show.
    pub(crate) fn scripts(&self) -> impl Iterator<Item = &String> {
        let controls = match &self.kind {
            WidgetKind::Matrix(matrix) => &matrix.controls[..],
            _ => &[],
        };
        controls.iter().filter_map(|control| match &control.sets {
            MatrixSetting::Pattern(PatternRef::Script(name), _) => Some(name),
            _ => None,
        })
    }

    fn bars(&self) -> impl Iterator<Item = &AudioBar> {
        let triggers = match &self.kind {
            WidgetKind::AudioTriggers(triggers) => Some(triggers),
            _ => None,
        };
        triggers.into_iter().flat_map(|triggers| triggers.bars.values())
    }

    fn bars_mut(&mut self) -> impl Iterator<Item = &mut AudioBar> {
        let triggers = match &mut self.kind {
            WidgetKind::AudioTriggers(triggers) => Some(triggers),
            _ => None,
        };
        triggers.into_iter().flat_map(|triggers| triggers.bars.values_mut())
    }

    /// Whether it operates another widget.
    pub(crate) fn operates(&self, id: WidgetId) -> bool {
        self.bars().any(|bar| bar.drives == BarDrives::Widget(Some(id)))
    }

    /// Otherwise it would operate the next widget with this ID.
    pub(crate) fn forget_widget(&mut self, id: WidgetId) {
        for bar in self.bars_mut() {
            if bar.drives == BarDrives::Widget(Some(id)) {
                bar.drives = BarDrives::Widget(None);
            }
        }
    }

    pub fn channels(&self) -> impl Iterator<Item = (FixtureId, u16)> {
        let level = match &self.kind {
            WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => {
                &level.channels[..]
            }
            _ => &[],
        };
        let bars = self.bars().flat_map(|bar| match &bar.drives {
            BarDrives::Channels(channels) => &channels[..],
            _ => &[],
        });
        level.iter().chain(bars).copied()
    }

    pub(crate) fn retain_channels(&mut self, stays: impl Fn(&(FixtureId, u16)) -> bool) {
        self.change_channels(|channels| channels.retain(&stays));
    }

    /// Changes each list of channels.
    pub(crate) fn change_channels(&mut self, change: impl Fn(&mut Vec<(FixtureId, u16)>)) {
        if let WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) =
            &mut self.kind
        {
            change(&mut level.channels);
        }
        for bar in self.bars_mut() {
            if let BarDrives::Channels(channels) = &mut bar.drives {
                change(channels);
            }
        }
    }

    pub fn uses_fixture(&self, fixture: FixtureId) -> bool {
        let WidgetKind::XyPad(pad) = &self.kind else {
            return self.channels().any(|(id, _)| id == fixture);
        };
        let is_in = |preset: &PadPreset| match &preset.action {
            PresetAction::Heads(heads) => heads.iter().any(|(id, _)| *id == fixture),
            _ => false,
        };
        pad.heads.iter().any(|head| head.fixture == fixture) || pad.presets.iter().any(is_in)
    }

    pub(crate) fn remove_fixture(&mut self, fixture: FixtureId) {
        self.retain_channels(|(id, _)| *id != fixture);
        if let WidgetKind::XyPad(pad) = &mut self.kind {
            pad.heads.retain(|head| head.fixture != fixture);
            for preset in &mut pad.presets {
                if let PresetAction::Heads(heads) = &mut preset.action {
                    heads.retain(|(id, _)| *id != fixture);
                }
            }
        }
    }
}

/// How many frames can be inside each other. Files with more of them cannot be read.
const MAX_FRAMES: usize = 100;

/// Checks a whole console that did not come widget by widget.
pub(crate) fn check_console(show: &Show) -> Result<(), CommandError> {
    for (&id, widget) in &show.console {
        // Frames that are inside each other in a circle would never end.
        let above = std::iter::successors(widget.parent, |id| show.console.get(id)?.parent);
        if above.take(MAX_FRAMES).count() == MAX_FRAMES {
            return Err(CommandError::TooManyFrames(id));
        }
    }
    show.console.iter().try_for_each(|(id, widget)| check_widget(show, *id, widget))
}

pub(crate) fn check_widget(show: &Show, id: WidgetId, widget: &Widget) -> Result<(), CommandError> {
    let mut above = widget.parent;
    let mut depth = 1;
    while let Some(frame) = above {
        if frame == id {
            return Err(CommandError::InsideItself(id));
        }
        let frame = show.console.get(&frame).ok_or(CommandError::UnknownWidget(frame))?;
        above = frame.parent;
        depth += 1;
    }
    let not_a_frame = |id: &WidgetId| show.console[id].frame().is_none();
    if let Some(parent) = widget.parent.filter(not_a_frame) {
        return Err(CommandError::NotAFrame(parent));
    }
    // Only looks at the whole console if it has to, because one edit can put thousands of widgets.
    let was_frame = show.console.get(&id).is_some_and(|widget| widget.frame().is_some());
    let has_children = was_frame && show.console.values().any(|other| other.parent == Some(id));
    if widget.frame().is_none() && has_children {
        return Err(CommandError::NotAFrame(id));
    }
    // From a widget up to this one, or `None` if it is not inside.
    let steps_up = |inside: &Widget| {
        let mut above = std::iter::successors(inside.parent, |id| show.console.get(id)?.parent);
        above.position(|frame| frame == id).map(|steps| steps + 1)
    };
    if has_children {
        depth += show.console.values().filter_map(steps_up).max().unwrap_or(0);
    }
    if depth > MAX_FRAMES {
        return Err(CommandError::TooManyFrames(id));
    }
    if let WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) = &widget.kind
        && !(level.low..=level.high).contains(&level.value)
    {
        return Err(CommandError::SliderOutOfRange(id));
    }
    if let WidgetKind::Clock(clock) = &widget.kind {
        let is_time =
            |entry: &ClockEntry| entry.start < DAY && entry.stop.is_none_or(|at| at < DAY);
        if !clock.entries.iter().all(is_time) {
            return Err(CommandError::NotATime(id));
        }
    }
    if let WidgetKind::AudioTriggers(triggers) = &widget.kind {
        let last = triggers.bars.keys().next_back();
        if triggers.bands > MOST_BANDS || last.is_some_and(|last| *last > triggers.bands) {
            return Err(CommandError::TooManyBands(id));
        }
    }
    if let WidgetKind::Matrix(matrix) = &widget.kind {
        let controls = matrix.controls.iter().filter_map(|control| match control.sets {
            MatrixSetting::Colour(_, Some(0x100_0000..)) => Some(MATRIX_COLOURS),
            MatrixSetting::Colour(index, _) | MatrixSetting::Knob(index, _) => Some(index),
            MatrixSetting::Pattern(..) => None,
        });
        let parts = matrix.parts.iter().filter_map(|part| match part {
            MatrixPart::Colour(index) => Some(*index),
            _ => None,
        });
        if controls.chain(parts).any(|index| index >= MATRIX_COLOURS) {
            return Err(CommandError::TooManyColours(id));
        }
        let mut scripts = widget.scripts();
        if let Some(name) = scripts.find(|name| !show.scripts.contains_key(*name)) {
            return Err(CommandError::UnknownScript(name.clone()));
        }
    }
    if let WidgetKind::XyPad(pad) = &widget.kind {
        check_pad(show, id, pad)?;
    }
    if let Some(pages) = widget.frame().and_then(|frame| frame.pages.as_ref())
        && usize::from(pages.first) >= pages.pages.len()
    {
        return Err(CommandError::UnknownPage { frame: id, page: pages.first });
    }
    if let Some(function) = widget.functions().find(|id| !show.functions.contains_key(id)) {
        return Err(CommandError::UnknownFunction(function));
    }
    for (id, channel) in widget.channels() {
        let fixture = show.fixtures.get(&id).ok_or(CommandError::UnknownFixture(id))?;
        if usize::from(channel) >= show.channel_count(fixture) {
            return Err(CommandError::UnknownChannel { fixture: id, channel });
        }
    }
    Ok(())
}

fn check_pad(show: &Show, id: WidgetId, pad: &XyPad) -> Result<(), CommandError> {
    let is_inside = |point: &PadPoint| {
        let range = 0.0..=256.0;
        range.contains(&point.x) && range.contains(&point.y)
    };
    let is_valid = |axis: &PadAxis| {
        let range = 0.0..=1.0;
        range.contains(&axis.low) && range.contains(&axis.high)
    };
    let points = pad.presets.iter().filter_map(|preset| match &preset.action {
        PresetAction::Position(point) => Some(point),
        _ => None,
    });
    if !points.chain([&pad.position]).all(is_inside)
        || !pad.heads.iter().all(|head| is_valid(&head.x) && is_valid(&head.y))
        || pad.range != pad.range.ordered()
    {
        return Err(CommandError::PadOutOfRange(id));
    }
    let chosen = pad.presets.iter().flat_map(|preset| match &preset.action {
        PresetAction::Heads(heads) => &heads[..],
        _ => &[],
    });
    let mut fixtures = pad.heads.iter().map(|head| head.fixture).chain(chosen.map(|(id, _)| *id));
    match fixtures.find(|id| !show.fixtures.contains_key(id)) {
        Some(fixture) => Err(CommandError::UnknownFixture(fixture)),
        None => Ok(()),
    }
}
