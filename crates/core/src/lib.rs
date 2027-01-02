//! The show document, the commands that change it and the playback that turns it into DMX.
//!
//! This crate does no I/O and reads no clock, so everything in it can be tested directly.

mod abilities;
mod aim;
mod beat;
mod central;
mod channels_group;
mod clock;
mod command;
mod console;
mod cue;
mod definition;
mod desk;
mod dial;
mod dump;
pub mod duration;
mod effects;
mod efx;
mod fixture;
mod font;
mod generic;
mod group;
mod history;
mod java_script;
mod join;
mod layout;
mod look;
mod matrix;
mod matrix_widget;
mod meaning;
mod monitor;
mod pad;
mod palette;
mod part;
mod patch;
mod playback;
mod profile;
mod rdm;
mod remap;
mod rig;
mod runner;
mod scan;
mod scope;
mod script;
mod selection;
mod settings;
mod show;
mod simple_desk;
mod sound;
mod stage;
mod surface;
mod swap;
mod timeline;
mod triggers;
mod universes;

pub use beat::{BeatSource, Beats, Bpm};
pub use central::{CentralColour, CentralColourId, Followers, Wheel, WheelPick, WheelSlot, follow};
pub use channels_group::{ChannelsGroup, ChannelsGroupId, GroupInput};
pub use clock::{ClockAction, ClockState, DayTime};
pub use command::{Command, CommandError};
pub use console::{
    Area, AudioBar, AudioTriggers, BarDrives, Border, Button, ButtonAction, ClickAndGo, Clock,
    ClockEntry, ClockKind, Console, ConsoleSize, Control, CueList, DialFunction, DialPart,
    DialPreset, Elsewhere, FIRST_PRESET, Feedback, Frame, GrandMaster, Level, PadAxis, PadHead,
    PadLights, PadPoint, PadPreset, PadRange, Page, Pages, PlayButtons, PresetAction, SideFader,
    Signal, SkipWhenStopped, Slider, SliderDrives, Solo, SpareConsole, SpeedDial, Style, Trigger,
    Widget, WidgetId, WidgetKind, XyPad, console_pages,
};
pub use cue::{CueAction, CueProgress, CueState, Playing};
pub use definition::{
    ALIAS, CapabilityPreset, CapabilityRow, ChannelPreset, DefProblem, FIXTURE_KINDS, Needs,
    capability_presets, channel_presets,
};
pub use desk::{
    ButtonState, DeskAction, DeskLight, DeskState, WidgetState, desk_after_change_over,
    leave_console, level_shade,
};
pub use dial::{DialAction, Tapping};
pub use dump::Dump;
pub use effects::{EffectNumbers, EffectWish, Effects, WishedPattern};
pub use efx::{Axis, Drives, Efx, EfxFixture, EfxPreview, Shape, Spread, gradient};
pub use fixture::{
    Alias, Capability, ChannelDef, ChannelGroup, Colour, FixtureDef, FixtureMode, Head, Merge,
    Modifier, Physical, Shows,
};
pub use font::QtFont;
pub use generic::{GenericMode, PIXEL_ORDERS};
pub use group::{Cell, Direction, FixtureGroup, GroupHead, GroupId};
pub use history::{History, Left, Purpose, Revision, Task, TaskUndo, UndoError};
pub use java_script::{FunctionAttribute, RunningScript, ScriptAnswer, ScriptRequest, code_of};
pub use join::{Join, Question};
pub use layout::{
    ControlGrid, ControlShape, ControllerCase, ControllerLayout, DeadPart, KeyLight, LayoutProblem,
    LayoutProblems, Paint, PlacedControl, PrintedText, TextSide, TextWeight,
};
pub use look::{FixtureLook, LookLenses, LookPart};
pub use matrix::{
    Matrix, MatrixDrives, MatrixPicture, MatrixPreview, MatrixText, NoSteps, Pattern, PatternRef,
    PatternSource, PictureMotion, Pixels, TextMotion, inks, matrix_steps,
};
pub use matrix_widget::{
    FIRST_MATRIX_CONTROL, MATRIX_COLOURS, MatrixAction, MatrixControl, MatrixPart, MatrixSetting,
    MatrixState, MatrixWidget, Primary,
};
pub use meaning::{Aspect, Likeness, Meaning, Meanings};
pub use monitor::{Backdrop, Monitor};
pub use pad::{Aimed, PadAction, PadState};
pub use palette::{Fan, FanAxis, FanOrder, FanShape, Look, Palette, PaletteId};
pub use part::Part;
pub use patch::{
    DeviceOption, DeviceRef, KnownDevice, Node, OptionKind, Passthrough, Patch, Role, SoundDevices,
    Universe,
};
pub use playback::{
    LiveAction, LiveState, Plan, Playback, Position, RestoredPlayback, SavedPlayback,
};
pub use profile::{ControlKind, InputProfile, InputProtocol, ProfileControl};
pub use rdm::{RdmAnswer, RdmQuestion, Uid};
pub use remap::{Change as RemapChange, ChannelRef, Remap};
pub use rig::{
    Addition, Corner, LeftOut, LeftOutReason, NewFixtures, NewPanel, Obstacle, add_rig,
    change_fixture,
};
pub use scan::RoomScan;
pub use scope::Scope;
pub use script::{Program, Script, ScriptLanguage, milliseconds};
pub use selection::SelectionGroup;
pub use settings::{Press, Setting};
pub use show::{
    Audio, Blend, Chaser, ChaserStep, DefKey, FOREVER, Fixture, FixtureId, Function, FunctionId,
    FunctionKind, RunOrder, Scene, Sequence, SequenceStep, Show, Speed, SpeedSource, Staged,
    StepTimes, Tempo, Timing, UNIVERSE_SIZE, Values, Video, VideoPlace, VideoView, is_address,
};
pub use simple_desk::{
    Cue, CuePlayback, CueStack, CueStackId, DmxChannel, SimpleDeskAction, SimpleDeskState,
};
pub use sound::{
    ChangeKind, LoudnessChange, Sound, SoundId, SoundInfo, SoundSpectrum, VideoInfo, Waveform,
    half_decibels, power_of,
};
pub use stage::{Place, StagePlan, StageView};
pub use surface::{MOST_SURFACES, Surface};
pub use swap::{Halves, Swap};
pub use timeline::{Anchor, GridBeat, Note, NoteTrack, TempoMap, Timeline, TimelineItem, Track};
pub use triggers::{BandScale, Levels, Listener, ListenerId, MOST_BANDS, TriggersState};
