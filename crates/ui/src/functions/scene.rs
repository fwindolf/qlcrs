//! Sets which channels of its fixtures a scene controls, and to which value.

mod band;
mod central;
mod channels;
mod groups;
mod inspector;
mod pads;
mod position;
mod selections;
mod table;
mod tabs;
#[cfg(test)]
mod tests;
mod tiles;
mod tools;
mod wide;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, VirtualListScrollHandle,
    h_flex, h_virtual_list, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    ChannelDef, ChannelsGroupId, Command, FixtureId, Function, FunctionId, FunctionKind, Scene,
    Sequence, Show, Staged, Values,
};
use qlcrs_language::{count, text, tr, translate};

use self::channels::{Aspect, Channel, Ticked};
use self::pads::Pads;
use crate::app;
use crate::functions::central::Wheels;
use crate::functions::inspector::watch_room;
use crate::functions::speeds::{Speeds, SpeedsChanged};
use crate::functions::steps::rules::set_values;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::session::{CopiedChannels, HeadLight, SceneShows, Session};
use crate::settings::{Skin, settings};
use crate::shared::channel_mark::channel_mark;
use crate::shared::fader::{
    Reach, StepTyped, Travel, channel_fader, moved, stepped, typed_keys, value_button,
};
use crate::shared::fixture_picker::pick_fixtures;
use crate::shared::follow::follow_mouse;
use crate::shared::function_tree::name_of;
use crate::shared::head_light::{Dark, Lit, light};
use crate::shared::keys::is_escape;
use crate::shared::marking::Marked;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{address_of, divider, empty, number, switch, tool, toolbar};
use crate::shared::range_picker::{Ranges, has_choice, range_button};
use crate::shared::steady::DRAGS_AFTER;
use crate::theme::{colours, sizes, skin};

actions!(scene_editor, [NextValue, PreviousValue, CancelValue, TakeForAll, NextTab, PreviousTab]);

/// From this width on, the name of the scene has room behind the tools.
const ROOMY: Pixels = px(1100.0);
/// Where the keys work while a value is typed.
const VALUE: &str = "ChannelValue";

pub fn bindings() -> Vec<KeyBinding> {
    // The kit takes Tab for the next control. This is the same place, and what comes later wins.
    let place = format!("{VALUE} > Input");
    let steps = typed_keys(&place);
    let place = Some(place.as_str());
    let keys = [
        KeyBinding::new("tab", NextValue, place),
        KeyBinding::new("shift-tab", PreviousValue, place),
        KeyBinding::new("escape", CancelValue, place),
        // Ctrl reaches as far as with a fader, also together with Shift.
        KeyBinding::new(main_key!("up"), StepTyped { by: 1, reach: Reach::SameType }, place),
        KeyBinding::new(main_key!("down"), StepTyped { by: -1, reach: Reach::SameType }, place),
        KeyBinding::new(
            main_key!("shift-up"),
            StepTyped { by: 1, reach: Reach::AllFixtures },
            place,
        ),
        KeyBinding::new(
            main_key!("shift-down"),
            StepTyped { by: -1, reach: Reach::AllFixtures },
            place,
        ),
        // The field takes Enter with one of these keys only.
        KeyBinding::new(main_key!("shift-enter"), TakeForAll, place),
        // From everywhere on the page, as in QLC+.
        KeyBinding::new("alt-right", NextTab, Some(app::CONTEXT)),
        KeyBinding::new("alt-left", PreviousTab, Some(app::CONTEXT)),
    ];
    keys.into_iter().chain(steps).collect()
}

// In rems, so that everything grows with the text.
const COLUMN: f32 = 3.25;
const STRIP_PADDING: f32 = 0.75;
const STRIP_GAP: f32 = 0.5;
const LOWEST_STRIP: f32 = 17.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// Only in the modern look, where the next one is a table.
    Tiles,
    General,
    Groups,
    Fixtures,
}

/// Where each group of channels stands that has a fader in the scene.
type Groups = Vec<(ChannelsGroupId, u8)>;

/// What a fader moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fader {
    Channel(Channel),
    Group(ChannelsGroupId),
}

impl Fader {
    /// The name of a part of it, for tests and the focus.
    fn key(self, part: &str) -> SharedString {
        match self {
            Self::Channel((fixture, channel)) => format!("{part}-{}-{channel}", fixture.0).into(),
            Self::Group(id) => format!("{part}-group-{}", id.0).into(),
        }
    }
}

/// Whose values the faders set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edited {
    Scene(FunctionId),
    /// Without a step, the values that new steps start with.
    Step {
        sequence: FunctionId,
        step: Option<usize>,
    },
}

pub struct SceneEditor {
    /// See [`Self::leave_inspector`].
    has_inspector_elsewhere: bool,
    /// See [`Self::stand_beside`].
    stands_beside: bool,
    /// It has room for panels of its own.
    is_wide: bool,
    session: Entity<Session>,
    edited: Edited,
    pub name: Entity<NameField>,
    view: View,
    /// Changes of one of them change all of them.
    selected: BTreeSet<FixtureId>,
    /// Selected as soon as they are in the scene.
    awaited: BTreeSet<FixtureId>,
    /// Where a range of selected fixtures starts.
    anchor: Option<FixtureId>,
    /// Channels of one fixture that are selected for copying.
    picked: BTreeSet<Channel>,
    /// The values of channels that were unticked here, for when they are ticked again.
    last: BTreeMap<Channel, u8>,
    /// Those of them that stay although unused channels are hidden, or a second click on the same spot would
    /// untick another one.
    kept: BTreeSet<Channel>,
    drag: Option<Drag>,
    /// The groups that a controller moves, the last one at the end.
    controlled: Vec<(ChannelsGroupId, u8)>,
    /// Takes them when the controller rests.
    resting: Option<Task<()>>,
    /// How far a handle can go, which is the same on all faders.
    travel: Travel,
    /// The same for those of the inspector, which lie flat.
    flat_travel: Travel,
    pads: Pads,
    /// The kinds of channels that the inspector shows although the scene leaves them alone.
    unfolded: BTreeSet<Aspect>,
    /// Edits are on stage at once. Turned off by "Blind" and for shows, as in QLC+.
    is_live: bool,
    /// The scene runs in a show. Once it ends, its light must not stay because somebody edits it.
    runs_in_show: bool,
    is_shown: bool,
    operating: bool,
    /// What lights the heads that the scene points somewhere, or would.
    lit: BTreeMap<FixtureId, Lit>,
    /// The values of a colour that somebody tries out. Only the stage has them.
    tried: Vec<(Channel, u8)>,
    speeds: Entity<Speeds>,
    /// For the central colours that the scene sets.
    wheels: Wheels,
    /// The fader whose value is typed at the moment, and the text that was put there first.
    typing: Option<(Fader, String)>,
    input: Entity<InputState>,
    /// Ends with the editor.
    _escape: Subscription,
    /// The fader that was typed last. It gets the focus back, so that the keyboard goes on there.
    typed: Option<Fader>,
    typed_focus: FocusHandle,
    scroll: VirtualListScrollHandle,
    groups_scroll: ScrollHandle,
    tabs_scroll: VirtualListScrollHandle,
    /// The fixtures in the first tab.
    list: FocusHandle,
    list_scroll: ScrollHandle,
    table_scroll: UniformListScrollHandle,
    tiles_scroll: ScrollHandle,
    /// Until the next frame knows where it is.
    tile_to_show: Rc<Cell<Option<FixtureId>>>,
    band_scroll: ScrollHandle,
    /// Up and down, for windows that are too low for the faders.
    low: ScrollHandle,
}

struct Drag {
    fader: Fader,
    channels: Vec<Channel>,
    reach: Reach,
    /// What is selected if the pointer stays where it is, as with Ctrl in QLC+.
    picks: Option<Channel>,
    /// Lies flat, so that more is to the right.
    is_flat: bool,
    from: Pixels,
    start: f32,
    value: f32,
}

/// Scrolls sideways, and only as far as it takes to see this part.
fn scroll_to(scroll: &ScrollHandle, left: Pixels, width: Pixels) {
    let offset = scroll.offset();
    let x = offset.x.min(scroll.bounds().size.width - left - width).max(-left);
    scroll.set_offset(point(x, offset.y));
}

/// The values with an entry for each fixture, also for those that only palettes set.
fn with_all_fixtures(scene: &Scene) -> Values {
    let mut values = scene.values.clone();
    scene.palette_fixtures.iter().for_each(|id| _ = values.entry(*id).or_default());
    values
}

/// Palettes are for all fixtures of the scene, in the order in which they were added.
fn with_values(mut scene: Scene, values: Values) -> Scene {
    let mut fixtures = scene.palette_fixtures;
    let before = fixtures.clone();
    fixtures.retain(|id| values.contains_key(id));
    if !scene.palettes.is_empty() {
        fixtures.extend(values.keys().filter(|id| !before.contains(id)));
    }
    (scene.values, scene.palette_fixtures) = (values, fixtures);
    scene
}

fn sequence_of(session: &Session, id: FunctionId) -> Option<&Sequence> {
    match &session.draft(id)?.kind {
        FunctionKind::Sequence(sequence) => Some(sequence),
        _ => None,
    }
}

/// In rems, with the gap to the next one.
fn strip_width(columns: usize) -> f32 {
    // The name of a fixture with one channel needs some room, too.
    columns.max(3) as f32 * COLUMN + 2.0 * STRIP_PADDING + STRIP_GAP
}

/// The modern look has a table in place of the list of fixtures.
fn has_table(cx: &App) -> bool {
    skin(cx) == Skin::Modern
}

impl SceneEditor {
    pub fn new(
        session: Entity<Session>,
        edited: Edited,
        is_shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, _, cx| this.follow(cx)).detach();
        cx.subscribe(&session, |this, _, used, cx| this.take_control(used, cx)).detach();
        let speeds = cx.new(|cx| Speeds::for_fades(window, cx));
        cx.subscribe(&speeds, |this, _, _: &SpeedsChanged, cx| this.take_speeds(cx)).detach();
        cx.observe_in(&session, window, |this, _, window, cx| this.show_speeds(window, cx))
            .detach();
        cx.on_release({
            let me = cx.entity_id();
            move |this, cx| {
                this.session.update(cx, |session, cx| session.preview(me, None, cx));
            }
        })
        .detach();
        let operating = session.read(cx).now().live.operating;
        let (Edited::Scene(id) | Edited::Step { sequence: id, .. }) = edited;
        let runs = session.read(cx).is_active(id);
        let named = Named::Function(id);
        let name =
            cx.new(|cx| NameField::new(session.clone(), named, tr!("Scene name"), window, cx));
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { secondary, .. } => {
                let reach = if *secondary { Reach::SameType } else { Reach::Selected };
                this.take_typed(Some(reach), cx);
                window.focus(&this.typed_focus, cx);
            }
            InputEvent::Blur => this.take_typed(None, cx),
            _ => {}
        })
        .detach();
        // Before all shortcuts and whatever has the focus, because the pointer holds the fader.
        let this = cx.weak_entity();
        let escape = cx.intercept_keystrokes({
            move |event, _, cx| {
                if !is_escape(&event.keystroke) {
                    return;
                }
                let cancelled = this.update(cx, |this, cx| {
                    if !std::mem::take(&mut this.picked).is_empty() {
                        cx.notify();
                    }
                    this.cancel_drag(cx)
                });
                if cancelled.unwrap_or(false) {
                    cx.stop_propagation();
                }
            }
        });
        let shows = session.read(cx).scene_tools.shows;
        let mut this = Self {
            has_inspector_elsewhere: false,
            stands_beside: false,
            is_wide: false,
            session,
            edited,
            name,
            view: match shows {
                SceneShows::Tiles if has_table(cx) => View::Tiles,
                SceneShows::Table if has_table(cx) => View::General,
                _ => View::Fixtures,
            },
            selected: BTreeSet::new(),
            awaited: BTreeSet::new(),
            anchor: None,
            picked: BTreeSet::new(),
            kept: BTreeSet::new(),
            last: BTreeMap::new(),
            drag: None,
            controlled: Vec::new(),
            resting: None,
            travel: Rc::new(Cell::new(px(100.0))),
            flat_travel: Rc::new(Cell::new(px(100.0))),
            pads: Pads::default(),
            unfolded: BTreeSet::new(),
            is_live: !operating || runs,
            runs_in_show: operating && runs,
            is_shown,
            operating,
            lit: BTreeMap::new(),
            tried: Vec::new(),
            speeds,
            wheels: Wheels::default(),
            typing: None,
            input,
            _escape: escape,
            typed: None,
            typed_focus: cx.focus_handle().tab_stop(true),
            scroll: VirtualListScrollHandle::new(),
            groups_scroll: ScrollHandle::new(),
            tabs_scroll: VirtualListScrollHandle::new(),
            list: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
            table_scroll: UniformListScrollHandle::new(),
            tiles_scroll: ScrollHandle::new(),
            tile_to_show: Rc::default(),
            band_scroll: ScrollHandle::new(),
            low: ScrollHandle::new(),
        };
        this.wheels.follow(&this.session.read(cx).now().show);
        this.put_on_stage(cx);
        this.show_speeds(window, cx);
        this.arrange(window, cx);
        for room in watch_room(window, cx, Self::arrange) {
            room.detach();
        }
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let operating = self.session.read(cx).now().live.operating;
        if operating != self.operating {
            self.is_live = !operating;
        }
        self.operating = operating;
        let (Edited::Scene(id) | Edited::Step { sequence: id, .. }) = self.edited;
        let runs = operating && self.session.read(cx).is_active(id);
        if std::mem::replace(&mut self.runs_in_show, runs) && operating && !runs {
            self.is_live = false;
        }
        self.wheels.follow(&self.session.read(cx).now().show);
        let fixtures = self.fixtures(cx);
        // What is no longer in the scene is not selected either, or "none" would mean "all".
        if self.awaited.iter().any(|id| fixtures.contains(id)) {
            self.selected = std::mem::take(&mut self.awaited);
        }
        self.selected.retain(|id| fixtures.contains(id));
        self.picked.retain(|(id, _)| fixtures.contains(id));
        self.put_on_stage(cx);
        cx.notify();
    }

    fn put_on_stage(&mut self, cx: &mut Context<Self>) {
        let mut moved = Values::default();
        for &(id, value) in &self.controlled {
            channels::set(&mut moved, &self.moved_by(Fader::Group(id), cx), Some(value));
        }
        if let Some(drag) = self.pulled() {
            channels::set(&mut moved, &drag.channels, Some(drag.value.round() as u8));
        }
        let mut staged = self.values(cx).cloned().map(Staged::from);
        if let Some(Staged { values, light: lights }) = &mut staged {
            for (id, channels) in &moved {
                values.entry(*id).or_default().extend(channels);
            }
            tools::put(values, &self.tried);
            let fixtures = self.fixtures(cx);
            let wanted = self.session.read(cx).head_light;
            self.lit = light(self.show(cx), fixtures, values, wanted.has_colours);
            if wanted.is_on {
                *lights = self.lit.iter().map(|(id, lit)| (*id, lit.values.clone())).collect();
            }
        }
        if self.runs_in_show {
            // It lights the stage itself, perhaps dimmed or below what was started later.
            staged = Some(Staged::from(moved)).filter(|staged| !staged.values.is_empty());
        }
        let staged = staged.filter(|_| self.is_shown && self.is_on_stage(cx));
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, staged.as_ref(), cx));
    }

    fn is_on_stage(&self, cx: &App) -> bool {
        // A running sequence shows its steps itself.
        let runs = match self.edited {
            Edited::Step { sequence, .. } => self.session.read(cx).is_active(sequence),
            Edited::Scene(_) => false,
        };
        self.is_live && !runs
    }

    fn has_light(&self, cx: &App) -> bool {
        self.session.read(cx).head_light.is_on && self.is_on_stage(cx) && !self.runs_in_show
    }

    fn change_light(&mut self, change: impl FnOnce(&mut HeadLight), cx: &mut Context<Self>) {
        self.session.update(cx, |session, _| change(&mut session.head_light));
        self.put_on_stage(cx);
        cx.notify();
    }

    /// Why no head can be lit.
    fn no_light(&self, cx: &App) -> Option<&'static str> {
        if !self.is_live {
            Some(tr!("Light the heads: not while Blind is on"))
        } else if !self.is_on_stage(cx) {
            Some(tr!("Light the heads: not while the sequence runs"))
        } else if self.runs_in_show {
            Some(tr!("Light the heads: not while the scene runs in a show"))
        } else if self.lit.is_empty() {
            Some(tr!("Light the heads: no pan or tilt is set here"))
        } else if self.lit.values().all(|lit| lit.values.is_empty()) {
            Some(tr!("Light the heads: everything else is set here, too"))
        } else {
            None
        }
    }

    /// What comes with the button while it is on, and the button.
    fn light_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wanted = self.session.read(cx).head_light;
        let problem = self.no_light(cx);
        let name =
            problem.unwrap_or(tr!("Light the heads whose position is set here, without saving it"));
        let button = switch("light", QlcIcon::Intensity, name, problem.is_none(), wanted.is_on, cx)
            .child(tr!("Light on"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.change_light(|light| light.is_on = !light.is_on, cx);
            }));
        if !wanted.is_on {
            return vec![button.into_any_element()];
        }
        let colours = Checkbox::new("light-colours")
            .label(tr!("A color for each"))
            .checked(wanted.has_colours)
            .disabled(problem.is_some())
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                this.change_light(|light| light.has_colours = *on, cx);
            }));
        let mut tools = vec![colours.into_any_element()];
        let dark = self.lit.values().filter_map(|lit| lit.dark).collect::<Vec<_>>();
        if problem.is_none() && !dark.is_empty() {
            let why = if dark.contains(&Dark::Set) {
                tr!("Their dimmer, shutter or colors are closed in this scene")
            } else {
                tr!("Their fixture definition does not say what opens the dimmer or shutter")
            };
            let text = tr!(
                "{count} of {heads} may stay dark",
                count = dark.len(),
                heads = count!(self.lit.len(), "{count} head", "{count} heads")
            );
            tools.push(
                div()
                    .id("light-dark")
                    .ml_2()
                    .text_sm()
                    .whitespace_nowrap()
                    .text_color(self::colours(cx).ink_muted)
                    .child(text)
                    .tooltip(move |window, cx| Tooltip::new(why).build(window, cx))
                    .into_any_element(),
            );
        }
        // It is at the right edge, so a second click at the same place switches the light off again.
        tools.push(div().ml_2().child(button).into_any_element());
        tools
    }

    pub fn show_on_stage(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if self.operating && !is_shown && !self.runs_in_show {
            // Coming back must not light anything.
            self.is_live = false;
        }
        self.put_on_stage(cx);
    }

    pub fn go_blind(&mut self, cx: &mut Context<Self>) {
        self.is_live = false;
        self.put_on_stage(cx);
        cx.notify();
    }

    /// Takes a name or value that is still being typed.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.end_control(cx);
        self.take_typed(None, cx);
        self.take_speeds(cx);
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    fn show<'a>(&self, cx: &'a App) -> &'a Arc<Show> {
        &self.session.read(cx).now().show
    }

    /// Shows the values of another step.
    pub fn show_step(&mut self, new: Option<usize>, cx: &mut Context<Self>) {
        let Edited::Step { sequence, step } = self.edited else { return };
        if step != new {
            self.end_control(cx);
            self.take_typed(None, cx);
            self.drag = None;
            self.tried.clear();
            self.kept.clear();
            self.edited = Edited::Step { sequence, step: new };
        }
        self.put_on_stage(cx);
        cx.notify();
    }

    /// The scene, or the hidden one that a sequence writes into.
    fn scene<'a>(&self, cx: &'a App) -> Option<&'a Scene> {
        let session = self.session.read(cx);
        match self.edited {
            Edited::Scene(id) => session.now().show.functions.get(&id)?.scene(),
            Edited::Step { sequence, .. } => {
                session.draft(sequence_of(session, sequence)?.scene)?.scene()
            }
        }
    }

    fn values<'a>(&self, cx: &'a App) -> Option<&'a Values> {
        if let Edited::Step { sequence, step: Some(step) } = self.edited {
            let sequence = sequence_of(self.session.read(cx), sequence)?;
            return sequence.steps.get(step).map(|step| &step.values);
        }
        Some(&self.scene(cx)?.values)
    }

    /// In the order of their addresses.
    fn fixtures(&self, cx: &App) -> Vec<FixtureId> {
        let show = self.show(cx);
        let ids: BTreeSet<_> = self
            .scene(cx)
            .into_iter()
            .flat_map(|scene| scene.values.keys().chain(&scene.palette_fixtures))
            .copied()
            .collect();
        let mut fixtures: Vec<_> = ids
            .into_iter()
            .filter_map(|id| {
                let fixture = show.fixtures.get(&id)?;
                Some((fixture.universe, fixture.address, id))
            })
            .collect();
        fixtures.sort_unstable();
        fixtures.into_iter().map(|(.., id)| id).collect()
    }

    /// The chosen fixtures, or all if none is chosen.
    fn scope(&self, cx: &App) -> Vec<FixtureId> {
        let chosen = self.chosen(cx);
        let mut fixtures = self.fixtures(cx);
        fixtures.retain(|id| chosen.is_empty() || chosen.contains(id));
        fixtures
    }

    /// The groups of channels with a fader here, in the order of the fixtures page.
    fn groups(&self, cx: &App) -> Groups {
        let Some(scene) = self.scene(cx) else { return Vec::new() };
        let level = |id| scene.channels_groups.iter().find(|(known, _)| *known == id);
        let all = self.show(cx).channels_groups.iter();
        all.filter_map(|(id, _)| level(*id).copied()).collect()
    }

    fn change(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Show, &mut Values),
    ) {
        self.end_control(cx);
        let show = self.session.read(cx).ahead();
        let id = match self.edited {
            Edited::Scene(id) => id,
            Edited::Step { .. } => {
                return self.change_groups(what, cx, |show, values, _| change(show, values));
            }
        };
        let Some(function) = show.functions.get(&id) else { return };
        let Some(scene) = function.scene() else { return };
        let mut values = with_all_fixtures(scene);
        let before = values.clone();
        change(&show, &mut values);
        if values == before {
            return;
        }
        let commands = if values.keys().eq(before.keys()) {
            // Channel by channel, so that what others change at the same time stays.
            let changes = channels::changes(&before, &values).map(|((fixture, channel), value)| {
                Command::SetSceneChannel { scene: id, fixture, channel, value }
            });
            changes.collect()
        } else {
            let kind = FunctionKind::Scene(with_values(scene.clone(), values));
            vec![Command::PutFunction(id, Function { kind, ..function.clone() })]
        };
        self.send(tr!("{what} in {name}", what, name = name_of(id, function)), commands, cx);
    }

    /// The same for the groups of channels with a fader here, too.
    fn change_groups(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Show, &mut Values, &mut Groups),
    ) {
        let id = match self.edited {
            Edited::Scene(id) => id,
            Edited::Step { sequence, step } => {
                return self.change_step(sequence, step, what, cx, change);
            }
        };
        let show = self.session.read(cx).ahead();
        let Some(mut function) = show.functions.get(&id).cloned() else { return };
        let FunctionKind::Scene(scene) = &mut function.kind else { return };
        let mut values = with_all_fixtures(scene);
        let before = (values.clone(), scene.channels_groups.clone());
        change(&show, &mut values, &mut scene.channels_groups);
        if values == before.0 && scene.channels_groups == before.1 {
            return;
        }
        *scene = with_values(std::mem::take(scene), values);
        let label = tr!("{what} in {name}", what, name = name_of(id, &function));
        self.send(label, vec![Command::PutFunction(id, function)], cx);
    }

    fn send(&self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        let blind = !self.is_live;
        self.session.update(cx, |session, cx| match blind {
            true => session.edit_blind(label, commands, cx),
            false => session.edit(label, commands, cx),
        });
    }

    fn change_step(
        &mut self,
        id: FunctionId,
        step: Option<usize>,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Show, &mut Values, &mut Groups),
    ) {
        let session = self.session.read(cx);
        let Some(mut function) = session.draft(id).cloned() else { return };
        let name = name_of(id, &function);
        let FunctionKind::Sequence(sequence) = &mut function.kind else { return };
        let Some(mut scene) = session.draft(sequence.scene).cloned() else { return };
        let FunctionKind::Scene(Scene { values: bound, channels_groups, .. }) = &mut scene.kind
        else {
            return;
        };
        let mut values = match step {
            Some(step) => match sequence.steps.get(step) {
                Some(step) => step.values.clone(),
                None => return,
            },
            None => bound.clone(),
        };
        // Also the fixtures without channels, which only the scene knows.
        bound.keys().for_each(|id| _ = values.entry(*id).or_default());
        let before = (values.clone(), channels_groups.clone());
        change(&session.now().show, &mut values, channels_groups);
        if values == before.0 && *channels_groups == before.1 {
            return;
        }
        let label = match step {
            Some(step) => tr!("{what} in step {number} of {name}", what, number = step + 1, name),
            None => tr!("{what} in {name}", what, name),
        };
        let bound_id = sequence.scene;
        set_values(sequence, bound, step, values);
        let commands =
            vec![Command::PutFunction(bound_id, scene), Command::PutFunction(id, function)];
        self.send(label, commands, cx);
    }

    /// The channels that this fader moves.
    fn moved_by(&self, fader: Fader, cx: &App) -> Vec<Channel> {
        match fader {
            Fader::Channel(channel) => self.together(channel, cx),
            Fader::Group(id) => {
                let mut channels = groups::channels_of(self.show(cx), id);
                // Only those of its fixtures that are still in the scene, as in QLC+.
                let fixtures = self.fixtures(cx);
                channels.retain(|(fixture, _)| fixtures.contains(fixture));
                channels
            }
        }
    }

    fn reached(&self, fader: Fader, reach: Reach, cx: &App) -> Vec<Channel> {
        match (fader, reach) {
            (Fader::Channel(channel), Reach::SameType) => {
                channels::on_same_type(self.show(cx), channel, self.fixtures(cx))
            }
            (Fader::Channel(channel), Reach::AllFixtures) => {
                channels::on_each(self.show(cx), channel, self.fixtures(cx))
            }
            (Fader::Channel(_), Reach::Selected) | (Fader::Group(_), _) => self.moved_by(fader, cx),
        }
    }

    /// The channels that change together with this one.
    fn together(&self, channel: Channel, cx: &App) -> Vec<Channel> {
        let chosen = self.chosen(cx);
        match chosen.contains(&channel.0) || chosen.is_empty() && self.is_overview(cx) {
            true => channels::on_each(self.show(cx), channel, self.scope(cx)),
            false => vec![channel],
        }
    }

    /// Keeps the values of channels that are about to be unticked, for ticking them again.
    fn remember(&mut self, channels: &[Channel], cx: &App) {
        for &(fixture, channel) in channels {
            let value = self.values(cx).and_then(|values| values.get(&fixture)?.get(&channel));
            if let Some(&value) = value {
                self.last.insert((fixture, channel), value);
                self.kept.insert((fixture, channel));
            }
        }
    }

    fn tick(&mut self, channels: &[Channel], on: bool, cx: &mut Context<Self>) {
        if on {
            let last = self.last.clone();
            self.change(tr!("Tick channels"), cx, |_, values| {
                channels::tick(values, channels, |channel| last.get(channel).copied());
            });
            return;
        }
        self.remember(channels, cx);
        self.change(tr!("Untick channels"), cx, |_, values| channels::set(values, channels, None));
    }

    fn set(&mut self, fader: Fader, value: u8, reach: Reach, cx: &mut Context<Self>) {
        const WHAT: &str = text!("Change values");
        let channels = self.reached(fader, reach, cx);
        match fader {
            Fader::Channel(_) => self.change(translate(WHAT), cx, |_, values| {
                channels::set(values, &channels, Some(value));
            }),
            Fader::Group(id) => self.change_groups(translate(WHAT), cx, |_, values, groups| {
                channels::set(values, &channels, Some(value));
                groups
                    .iter_mut()
                    .filter(|(known, _)| *known == id)
                    .for_each(|group| group.1 = value);
            }),
        }
    }

    /// What is pulled. A press with Ctrl may still become a click, which changes nothing.
    fn pulled(&self) -> Option<&Drag> {
        self.drag.as_ref().filter(|drag| drag.picks.is_none())
    }

    /// The value of a fader while the pointer or a controller moves it.
    fn held_value(&self, fader: Fader, cx: &App) -> Option<u8> {
        let is_held = |drag: &&Drag| match fader {
            Fader::Channel(channel) => drag.channels.contains(&channel),
            Fader::Group(_) => drag.fader == fader,
        };
        if let Some(drag) = self.pulled().filter(is_held) {
            return Some(drag.value.round() as u8);
        }
        if let Fader::Channel(channel) = fader
            && let Some((_, value)) = self.tried.iter().find(|(tried, _)| *tried == channel)
        {
            return Some(*value);
        }
        let moves = |id: ChannelsGroupId| match fader {
            Fader::Channel(channel) => self.moved_by(Fader::Group(id), cx).contains(&channel),
            Fader::Group(group) => group == id,
        };
        self.controlled.iter().rev().find(|(id, _)| moves(*id)).map(|(_, value)| *value)
    }

    /// What the fader shows: the value, or what it was before the channel was unticked.
    fn value_of(&self, fader: Fader, cx: &App) -> u8 {
        if let Some(value) = self.held_value(fader, cx) {
            return value;
        }
        match fader {
            Fader::Channel(channel) => {
                let set =
                    self.values(cx).and_then(|values| values.get(&channel.0)?.get(&channel.1));
                set.or_else(|| self.last.get(&channel)).copied().unwrap_or(0)
            }
            // Not the level that the scene stores, because the channels can be changed without it.
            Fader::Group(_) => {
                let channels = self.moved_by(fader, cx).into_iter().map(Fader::Channel);
                channels.map(|channel| self.value_of(channel, cx)).max().unwrap_or(0)
            }
        }
    }

    /// The value to read and type, or nothing if the channels of the fader differ.
    fn shown_value(&self, fader: Fader, cx: &App) -> Option<u8> {
        let is_held = self.held_value(fader, cx).is_some();
        let value = self.value_of(fader, cx);
        let is_mixed = match fader {
            Fader::Channel(_) => false,
            Fader::Group(_) => {
                let channels = self.moved_by(fader, cx);
                let values = self.values(cx);
                let ticked = values.map_or(Ticked::None, |all| channels::ticked(all, &channels));
                let same = |channel| self.value_of(Fader::Channel(channel), cx) == value;
                ticked == Ticked::Some || !channels.into_iter().all(same)
            }
        };
        (is_held || !is_mixed).then_some(value)
    }

    fn begin_drag(&mut self, fader: Fader, at: Pixels, reach: Reach, cx: &mut Context<Self>) {
        let value = f32::from(self.value_of(fader, cx));
        let channels = self.reached(fader, reach, cx);
        self.end_control(cx);
        let picks = match (fader, reach) {
            (Fader::Channel(channel), Reach::SameType) => Some(channel),
            _ => None,
        };
        self.drag = Some(Drag {
            fader,
            channels,
            reach,
            picks,
            is_flat: false,
            from: at,
            start: value,
            value,
        });
        cx.notify();
    }

    fn drag_to(&mut self, at: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        if drag.picks.is_some() {
            if (drag.from - at).abs() <= DRAGS_AFTER {
                return;
            }
            // The rest of a quick movement counts.
            drag.from += if at > drag.from { DRAGS_AFTER } else { -DRAGS_AFTER };
            drag.picks = None;
        }
        // Shift says something else with Ctrl, except on a group, which has no others like it.
        let is_channel = matches!(drag.fader, Fader::Channel(_));
        let fine = fine && !(is_channel && drag.reach == Reach::AllFixtures);
        let travel = if drag.is_flat { &self.flat_travel } else { &self.travel };
        let value = moved(drag.value, drag.from - at, travel, fine);
        (drag.value, drag.from) = (value, at);
        self.put_on_stage(cx);
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if let Some(channel) = drag.picks {
            self.pick(channel, cx);
        } else if drag.value.round() != drag.start {
            self.set(drag.fader, drag.value.round() as u8, drag.reach, cx);
        } else {
            self.put_on_stage(cx);
        }
        cx.notify();
    }

    /// Whether a fader was held.
    fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let was_held = self.drag.take().is_some() | self.leave_pad();
        if was_held {
            self.put_on_stage(cx);
            cx.notify();
        }
        was_held
    }

    fn step(&mut self, fader: Fader, key: &str, reach: Reach, cx: &mut Context<Self>) -> bool {
        let Some(value) = stepped(self.value_of(fader, cx), key) else { return false };
        self.set(fader, value, reach, cx);
        true
    }

    fn begin_typing(&mut self, fader: Fader, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.shown_value(fader, cx).map_or_else(String::new, |value| value.to_string());
        self.typing = Some((fader, value.clone()));
        self.typed = Some(fader);
        self.input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    /// Enter says how far it reaches. Without it, only a value that was changed is taken, because
    /// passing by ticks no channel.
    fn take_typed(&mut self, confirmed: Option<Reach>, cx: &mut Context<Self>) {
        let Some((fader, before)) = self.typing.take() else { return };
        let typed = self.input.read(cx).value();
        if let Ok(value) = typed.trim().parse::<u32>().map(|value| value.min(255) as u8)
            && (confirmed.is_some() || typed != before)
        {
            self.set(fader, value, confirmed.unwrap_or(Reach::Selected), cx);
        }
        cx.notify();
    }

    /// Changes the value that is typed right now, at once as in QLC+, and the typing goes on.
    fn step_typed(&mut self, step: StepTyped, window: &mut Window, cx: &mut Context<Self>) {
        let Some((fader, _)) = self.typing else { return };
        let typed = self.input.read(cx).value().trim().parse::<u32>();
        let typed = typed.map_or_else(|_| self.value_of(fader, cx), |typed| typed.min(255) as u8);
        let value = step.from(typed);
        // At the end, as in QLC+, nothing is set.
        if value == typed {
            return;
        }
        self.set(fader, value, step.reach, cx);
        let text = value.to_string();
        self.typing = Some((fader, text.clone()));
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.select_all(window, cx);
        });
    }

    /// Goes on with the channel beside the one that is typed, also into the next fixture.
    fn type_beside(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((fader, _)) = self.typing else { return };
        let all: Vec<_> = match fader {
            Fader::Channel(_) if self.is_overview(cx) => {
                self.inspected(cx).into_iter().map(Fader::Channel).collect()
            }
            Fader::Channel(_) => self
                .fixtures(cx)
                .into_iter()
                .flat_map(|id| self.columns_of(id, cx))
                .map(Fader::Channel)
                .collect(),
            Fader::Group(_) => self.group_ids(cx).into_iter().map(Fader::Group).collect(),
        };
        self.take_typed(None, cx);
        let index = all.iter().position(|other| *other == fader);
        let next = index.and_then(|index| match forward {
            true => all.get(index + 1),
            false => all.get(index.checked_sub(1)?),
        });
        if let Some(&next) = next {
            match next {
                Fader::Channel(channel) if self.is_wide && self.is_overview(cx) => {
                    self.show_in_band(channel, cx);
                }
                _ if self.is_overview(cx) => {}
                _ => self.reveal(next, window.rem_size(), cx),
            }
            self.begin_typing(next, window, cx);
        } else {
            window.focus(&self.typed_focus, cx);
        }
    }

    /// Scrolls to the column of a fader.
    fn reveal(&mut self, fader: Fader, rem: Pixels, cx: &mut Context<Self>) {
        let channel = match fader {
            Fader::Channel(channel) => channel,
            Fader::Group(id) => {
                let index = self.group_ids(cx).iter().position(|other| *other == id).unwrap_or(0);
                let left = rems(index as f32 * groups::COLUMN).to_pixels(rem);
                let width = rems(groups::COLUMN).to_pixels(rem);
                return scroll_to(&self.groups_scroll, left, width);
            }
        };
        let mut before = self.fixtures(cx);
        if self.tab(cx).is_some() {
            self.show_view(View::Fixtures, Some(channel.0), cx);
            before.clear();
        }
        let before = before.into_iter().take_while(|id| *id != channel.0);
        let left: f32 = before.map(|id| strip_width(self.columns_of(id, cx).len())).sum();
        let columns = self.columns_of(channel.0, cx);
        let column = columns.iter().position(|other| *other == channel).unwrap_or(0);
        let left = rems(left + STRIP_PADDING + column as f32 * COLUMN).to_pixels(rem);
        scroll_to(&self.scroll, left, rems(COLUMN).to_pixels(rem));
    }

    fn select(&mut self, id: FixtureId, modifiers: Modifiers, cx: &mut Context<Self>) {
        // Nobody may see them any more, and copying would still take them.
        self.picked.clear();
        let fixtures = self.listed(cx);
        self.marked().click(id, modifiers, &fixtures, cx);
        cx.notify();
    }

    fn marked(&mut self) -> Marked<'_, FixtureId> {
        Marked { selected: &mut self.selected, anchor: &mut self.anchor }
    }

    /// A click on the head of a strip. The second one lets go, because nothing else there does.
    fn select_strip(&mut self, id: FixtureId, modifiers: Modifiers, cx: &mut Context<Self>) {
        let was_only = self.selected == [id].into();
        self.select(id, modifiers, cx);
        if was_only && !modifiers.modified() {
            self.selected.clear();
        }
    }

    /// The keys in the list of fixtures.
    fn press_in_list(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let fixtures = self.listed(cx);
        let Some(shown) = self.marked().press(key, &fixtures, cx) else { return false };
        self.picked.clear();
        let place = |shown| fixtures.iter().position(|id| *id == shown);
        if let Some(row) = shown.and_then(place) {
            self.list_scroll.scroll_to_item(row);
            self.show_in_overview(fixtures[row], cx);
        }
        cx.notify();
        true
    }

    fn add_fixtures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let show = self.show(cx).clone();
        let without = self.fixtures(cx).into_iter().collect();
        pick_fixtures(show, without, window, cx, move |chosen, cx| {
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.change(tr!("Add fixtures"), cx, |_, values| {
                    chosen.iter().for_each(|id| _ = values.entry(*id).or_default());
                });
                // They are in the scene as soon as the engine has answered.
                this.awaited = chosen.into_iter().collect();
            });
        });
    }

    fn remove_fixtures(&mut self, cx: &mut Context<Self>) {
        let selected = std::mem::take(&mut self.selected);
        self.change(tr!("Remove fixtures"), cx, |_, values| {
            values.retain(|id, _| !selected.contains(id));
        });
    }

    /// The selected channels, or else all of the only chosen fixture. What is selected is copied without
    /// the channels that the scene does not control, because nobody can see that on them later.
    fn to_copy(&self, cx: &App) -> Option<Vec<Channel>> {
        if !self.picked.is_empty() {
            let values = self.values(cx)?;
            let is_set = |channel: &Channel| channels::ticked(values, &[*channel]) == Ticked::All;
            return Some(self.picked.iter().copied().filter(is_set).collect());
        }
        let chosen = self.chosen(cx);
        (chosen.len() == 1).then(|| channels::all_of(self.show(cx), chosen))
    }

    /// Selects a channel for copying, or no longer. They are all of one fixture.
    fn pick(&mut self, channel: Channel, cx: &mut Context<Self>) {
        if !self.picked.remove(&channel) {
            self.picked.retain(|(id, _)| *id == channel.0);
            self.picked.insert(channel);
        }
        cx.notify();
    }

    fn copied<'a>(&self, cx: &'a App) -> Option<&'a CopiedChannels> {
        self.session.read(cx).scene_tools.copied.as_ref()
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let (Some(wanted), Some(values)) = (self.to_copy(cx), self.values(cx)) else { return };
        let copied = channels::copied(values, wanted);
        self.session.update(cx, |session, _| session.scene_tools.copied = Some(copied));
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let (Some(copied), to) = (self.copied(cx).cloned(), self.chosen(cx)) else { return };
        self.change(tr!("Paste values"), cx, |show, values| {
            to.iter().for_each(|&to| channels::copy(show, values, &copied, to));
        });
    }

    fn copy_to_all(&mut self, cx: &mut Context<Self>) {
        let Some(wanted) = self.to_copy(cx) else { return };
        let to = self.fixtures(cx);
        self.change(tr!("Copy to all fixtures"), cx, |show, values| {
            let copied = channels::copied(values, wanted);
            to.iter().for_each(|&to| channels::copy(show, values, &copied, to));
        });
    }

    fn tick_all(&mut self, on: bool, cx: &mut Context<Self>) {
        let channels = channels::all_of(self.show(cx), self.scope(cx));
        self.tick(&channels, on, cx);
    }

    fn blind_tool(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let blind = switch("blind", QlcIcon::Blind, tr!("Blind"), true, !self.is_live, cx);
        blind.on_click(cx.listener(|this, _, _, cx| {
            this.is_live = !this.is_live;
            this.put_on_stage(cx);
            cx.notify();
        }))
    }

    fn tools(&self, title: Option<AnyElement>, cx: &mut Context<Self>) -> Div {
        let scope = self.scope(cx);
        // The list of channel groups has buttons like these beside it, as in QLC+.
        let is_overview = self.is_overview(cx);
        let is_list = self.view == View::General && !is_overview;
        let none = scope.is_empty() || is_list && self.selected.is_empty();
        let (copy, copy_to_all) = match self.picked.is_empty() {
            true => (
                tr!("Copy the values of the selected fixture"),
                tr!("Copy the values to all fixtures"),
            ),
            false => (
                tr!("Copy the values of the selected channels"),
                tr!("Copy the values of the selected channels to all fixtures"),
            ),
        };
        let can_copy = self.to_copy(cx).is_some_and(|channels| !channels.is_empty());
        // No line where there is nothing beside it.
        let (speeds, chaser) = (self.speeds_tool(cx), self.chaser_tool(cx));
        let has_speeds = !is_overview || speeds.is_some();
        let has_chaser = !is_overview || chaser.is_some();
        toolbar(cx)
            .child(
                tool("tick-all", QlcIcon::Check, tr!("Enable all channels"), !none)
                    .on_click(cx.listener(|this, _, _, cx| this.tick_all(true, cx))),
            )
            .child(
                tool("untick-all", QlcIcon::Uncheck, tr!("Disable all channels"), !none)
                    .on_click(cx.listener(|this, _, _, cx| this.tick_all(false, cx))),
            )
            .when(!is_overview, |bar| {
                bar.child(divider(cx))
                    .child(
                        tool("previous-tab", QlcIcon::Left, tr!("Previous tab"), true)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_tab(false, cx))),
                    )
                    .child(
                        tool("next-tab", QlcIcon::Right, tr!("Next tab"), true)
                            .on_click(cx.listener(|this, _, _, cx| this.turn_tab(true, cx))),
                    )
            })
            .child(divider(cx))
            .child(
                tool("copy", QlcIcon::Copy, copy, can_copy)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
            .child(
                tool(
                    "paste",
                    QlcIcon::Paste,
                    tr!("Paste values to the selected fixtures"),
                    self.copied(cx).is_some() && !self.chosen(cx).is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.paste(cx))),
            )
            .child(
                tool("copy-to-all", QlcIcon::CopyToAll, copy_to_all, can_copy)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_to_all(cx))),
            )
            .child(divider(cx))
            // The inspector beside the table has these.
            .when(!is_overview, |bar| {
                bar.child(self.colour_tool(cx))
                    .children(self.central_tool(cx))
                    .child(self.position_tool(cx))
                    .child(divider(cx))
            })
            .children(speeds)
            .when(!is_overview, |bar| bar.child(self.tabs_tool(cx)))
            .when(has_speeds, |bar| bar.child(divider(cx)))
            .child(self.blind_tool(cx))
            .when(has_chaser, |bar| bar.child(divider(cx)).children(chaser))
            .children(title)
    }

    /// What is edited. In a narrow window it stands beside the tabs, because the toolbar is full there.
    pub fn title(&self, cx: &App) -> AnyElement {
        match self.edited {
            Edited::Scene(_) => self.name.clone().into_any_element(),
            Edited::Step { step, .. } => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(colours(cx).ink_muted)
                .child(match step {
                    Some(step) => tr!("Values of step {number}", number = step + 1),
                    None => tr!("Values of new steps").into(),
                })
                .into_any_element(),
        }
    }

    /// Ticks one kind of channel for several fixtures at once.
    fn aspects(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let scope = self.scope(cx);
        let title = match self.chosen(cx).is_empty() {
            true => tr!("All fixtures").to_owned(),
            false => self.name_of_all(&scope, cx),
        };
        let this = cx.entity();
        Button::new("aspects")
            .ghost()
            .label(tr!("Channels"))
            .dropdown_caret(true)
            .disabled(scope.is_empty())
            .dropdown_menu(move |menu, _, cx| {
                let editor = this.read(cx);
                let (show, scope) = (editor.show(cx).clone(), editor.scope(cx));
                let values = editor.values(cx).cloned().unwrap_or_default();
                Aspect::ALL.into_iter().fold(menu.label(title.clone()), |menu, aspect| {
                    let found = channels::of_aspect(&show, aspect, scope.iter().copied());
                    if found.is_empty() {
                        return menu;
                    }
                    let ticked = channels::ticked(&values, &found);
                    let (this, on) = (this.clone(), ticked != Ticked::All);
                    let name = match ticked {
                        Ticked::Some => tr!("{name} (some)", name = aspect.name()),
                        _ => aspect.name().into(),
                    };
                    menu.item(PopupMenuItem::new(name).checked(!on).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.tick(&found, on, cx));
                    }))
                })
            })
    }

    fn fixture_tools(&self, cx: &mut Context<Self>) -> [Button; 2] {
        [
            tool("add-fixtures", QlcIcon::Add, tr!("Add fixtures"), true)
                .on_click(cx.listener(|this, _, window, cx| this.add_fixtures(window, cx))),
            tool(
                "remove-fixtures",
                QlcIcon::Remove,
                tr!("Remove the selected fixtures"),
                !self.selected.is_empty(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.remove_fixtures(cx))),
        ]
    }

    fn general(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show = self.show(cx).clone();
        let colours = colours(cx);
        let rows = self.fixtures(cx).into_iter().filter_map(|id| {
            let fixture = show.fixtures.get(&id)?;
            let on = self.selected.contains(&id);
            Some(
                h_flex()
                    .id(("scene-fixture", id.0 as usize))
                    .role(Role::ListBoxOption)
                    .aria_label(fixture.name.clone())
                    .aria_selected(on)
                    .test_support()
                    .h(sizes(cx).row_sm)
                    .px_3()
                    .gap_2()
                    .when(on, |row| row.bg(colours.edit_soft).text_color(colours.edit_ink))
                    .when(!on, |row| row.hover(|style| style.bg(colours.hover)))
                    .child(QlcIcon::of_fixture(&show, fixture).image())
                    .children(self.light_mark(id, cx))
                    .child(div().flex_1().min_w_0().truncate().child(fixture.name.clone()))
                    .child(number(address_of(fixture)).text_sm().text_color(colours.ink_muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.select(id, event.modifiers(), cx);
                    })),
            )
        });
        let rows: Vec<_> = rows.collect();
        let list = match rows.is_empty() {
            true => empty(self.without_fixtures(cx), None, cx).into_any_element(),
            false => v_flex()
                .id("scene-fixtures")
                .role(Role::ListBox)
                .aria_label(tr!("Fixtures"))
                .track_focus(&self.list)
                .tab_index(0)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if this.press_in_list(&event.keystroke, cx) {
                        cx.stop_propagation();
                    }
                }))
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|list| list.border_color(colours.edit_ink))
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .track_scroll(&self.list_scroll)
                .children(rows)
                .into_any_element(),
        };
        let fixtures = h_flex().flex_1().h_full().items_stretch().child(list).child(
            v_flex()
                .p_2()
                .gap_1()
                .border_l_1()
                .border_color(colours.line)
                .children(self.fixture_tools(cx)),
        );
        h_flex().size_full().items_stretch().child(fixtures).children(self.group_list(cx))
    }

    /// The channels of a fixture that have a fader.
    fn columns_of(&self, id: FixtureId, cx: &App) -> Vec<Channel> {
        let mut channels = channels::all_of(self.show(cx), [id]);
        if settings(cx).hides_unused_channels {
            // Not those that are only held, or the faders would move away from the pointer.
            let values = self.values(cx);
            channels.retain(|channel| {
                self.kept.contains(channel)
                    || values.is_some_and(|all| channels::ticked(all, &[*channel]) == Ticked::All)
            });
        }
        channels
    }

    fn strips(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let fixtures = self.tab(cx).map_or_else(|| self.fixtures(cx), |id| vec![id]);
        let fixtures = Rc::new(fixtures);
        if fixtures.is_empty() {
            return empty(self.without_fixtures(cx), None, cx)
                .size_full()
                .child(
                    Button::new("add-first-fixtures")
                        .label(tr!("Add fixtures"))
                        .when(!self.sets_colours(cx), Button::primary)
                        .mt_2()
                        .on_click(cx.listener(|this, _, window, cx| this.add_fixtures(window, cx))),
                )
                .into_any_element();
        }
        let rem = window.rem_size();
        let width = |id: &FixtureId| {
            let width = strip_width(self.columns_of(*id, cx).len());
            size(rems(width).to_pixels(rem), px(0.0))
        };
        let widths = Rc::new(fixtures.iter().map(width).collect::<Vec<_>>());
        let list = h_virtual_list(cx.entity(), "strips", widths, move |this, range, window, cx| {
            let strips = fixtures[range].iter();
            strips.filter_map(|&id| this.strip(id, window, cx)).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.scroll).size_full();
        self.across(list.into_any_element(), &self.scroll).into_any_element()
    }

    /// Faders side by side, which scroll sideways, and up and down in a low window.
    fn across(&self, faders: AnyElement, scroll: &ScrollHandle) -> impl IntoElement + use<> {
        let (across, low) = (scroll.clone(), self.low.clone());
        let strips = div()
            .size_full()
            .min_h(rems(LOWEST_STRIP))
            .p_2()
            .child(faders)
            // The wheel goes along the fixtures if there is nothing above or below.
            .on_scroll(move |event, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                if low.max_offset().y <= px(1.0) && delta.x.is_zero() && !event.modifiers.shift {
                    let offset = across.offset();
                    let x = (offset.x + delta.y).max(-across.max_offset().x).min(px(0.0));
                    across.set_offset(point(x, offset.y));
                    window.refresh();
                    cx.stop_propagation();
                }
            });
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("strips-low")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.low)
                    .child(strips),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h_3()
                    .child(Scrollbar::horizontal(scroll)),
            )
    }

    fn strip(
        &self,
        id: FixtureId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let show = self.show(cx).clone();
        let fixture = show.fixtures.get(&id)?;
        // With a tab of its own there is nothing to select.
        let is_alone = self.tab(cx).is_some();
        let on = !is_alone && self.selected.contains(&id);
        let colours = colours(cx);
        // While a channel is in some ranges, others do something else.
        let value = |channel| self.value_of(Fader::Channel((id, channel)), cx);
        let channels = show.channels_now(fixture, value).unwrap_or_default();
        let shown: BTreeSet<_> = self.columns_of(id, cx).into_iter().collect();
        let columns: Vec<_> = (0..)
            .zip(channels)
            .filter(|(channel, _)| shown.contains(&(id, *channel)))
            .map(|(channel, def)| {
                let fader = Fader::Channel((id, channel));
                let mark = self.mark((id, channel), def, window, cx);
                self.column(fader, &def.name, mark, cx).into_any_element()
            })
            .collect();
        let name = SharedString::from(fixture.name.clone());
        let (title, label) = (name.clone(), name.clone());
        let strip = v_flex()
            .h_full()
            .flex_1()
            .rounded(cx.theme().radius_lg)
            .border_2()
            .border_color(if on { colours.edit_ink } else { colours.line })
            .bg(colours.surface)
            .overflow_hidden()
            .child(
                h_flex()
                    .id(("strip", id.0 as usize))
                    .test_support()
                    .h(sizes(cx).control)
                    .flex_shrink_0()
                    .px(rems(STRIP_PADDING))
                    .gap_2()
                    .when(on, |head| head.bg(colours.edit_soft))
                    .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                    .children(self.light_mark(id, cx))
                    .child(div().flex_1().min_w_0().truncate().font_medium().child(name))
                    .children(self.central_mark(id, cx))
                    .child(number(address_of(fixture)).text_xs().text_color(colours.ink_muted))
                    .when(!is_alone, |head| {
                        head.role(Role::Button)
                            .aria_label(label)
                            .aria_toggled(if on { Toggled::True } else { Toggled::False })
                            .tab_index(0)
                            .when(!on, |head| head.hover(|style| style.bg(colours.hover)))
                            .focus_visible(|style| style.border_2().border_color(colours.edit_ink))
                            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                this.select_strip(id, event.modifiers(), cx);
                            }))
                    }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .px(rems(STRIP_PADDING))
                    .py_2()
                    .children(columns),
            );
        Some(h_flex().size_full().items_stretch().pr(rems(STRIP_GAP)).pb_2().child(strip))
    }

    /// What the channel does, which also opens its ranges if it has several.
    fn mark(
        &self,
        channel: Channel,
        def: &ChannelDef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mark = channel_mark(def, cx);
        let Some(ranges) = self.ranges(channel, def, cx) else { return mark };
        let fader = Fader::Channel(channel);
        let this = cx.weak_entity();
        let pick = move |value, modifiers: Modifiers, cx: &mut App| {
            let reach = Reach::of(modifiers, cx);
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| this.set(fader, value, reach, cx));
        };
        range_button(fader.key("ranges"), mark, ranges, window, cx, pick)
    }

    /// The ranges of a channel, if it has several.
    fn ranges(&self, channel: Channel, def: &ChannelDef, cx: &App) -> Option<Ranges> {
        if !has_choice(&def.capabilities) {
            return None;
        }
        let show = self.show(cx);
        let definition = show.definitions.get(&show.fixtures.get(&channel.0)?.def)?.clone();
        let place = definition.channels.iter().position(|other| other == def)?;
        let fader = Fader::Channel(channel);
        // What the scene leaves alone has no range.
        let is_set =
            self.values(cx).is_some_and(|all| channels::ticked(all, &[channel]) == Ticked::All);
        let now =
            (is_set || self.held_value(fader, cx).is_some()).then(|| self.value_of(fader, cx));
        Some(Ranges {
            definition,
            channel: place,
            now,
            limits: 0..=u8::MAX,
            resources: self.session.read(cx).launch.resources.clone(),
        })
    }

    /// The colour that tells on stage which head this is.
    fn light_mark(&self, id: FixtureId, cx: &App) -> Option<impl IntoElement + use<>> {
        let shines = self.has_light(cx) && self.session.read(cx).head_light.has_colours;
        let colour = self.lit.get(&id).filter(|lit| shines && lit.dark.is_none())?.colour?;
        Some(
            div()
                .size_4()
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(colours(cx).edge)
                .bg(rgb(colour)),
        )
    }

    fn is_typed(&self, fader: Fader) -> bool {
        self.typing.as_ref().is_some_and(|(typed, _)| *typed == fader)
    }

    /// The value of a fader, as a field while it is typed.
    fn value_field(
        &self,
        fader: Fader,
        title: &SharedString,
        shown: SharedString,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.is_typed(fader) {
            true => div()
                .key_context(VALUE)
                .on_action(cx.listener(|this, _: &NextValue, window, cx| {
                    this.type_beside(true, window, cx);
                }))
                .on_action(cx.listener(|this, _: &PreviousValue, window, cx| {
                    this.type_beside(false, window, cx);
                }))
                .on_action(cx.listener(|this, step: &StepTyped, window, cx| {
                    this.step_typed(*step, window, cx);
                }))
                .on_action(cx.listener(|this, _: &TakeForAll, window, cx| {
                    this.take_typed(Some(Reach::AllFixtures), cx);
                    window.focus(&this.typed_focus, cx);
                }))
                .on_action(cx.listener(|this, _: &CancelValue, window, cx| {
                    this.typing = None;
                    window.focus(&this.typed_focus, cx);
                    cx.notify();
                }))
                .w_full()
                .child(
                    Input::new(&self.input).small().px_0().text_center().aria_label(title.clone()),
                )
                .into_any_element(),
            false => value_button(fader.key("value"), title, shown, on, cx)
                .when(self.typed == Some(fader), |value| value.track_focus(&self.typed_focus))
                .test_support()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.begin_typing(fader, window, cx);
                }))
                .into_any_element(),
        }
    }

    fn column(
        &self,
        fader: Fader,
        name: &str,
        mark: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let key = |part: &str| fader.key(part);
        let on = match fader {
            Fader::Channel(channel) => {
                let values = self.values(cx);
                values.is_some_and(|values| channels::ticked(values, &[channel]) == Ticked::All)
                    || self.held_value(fader, cx).is_some()
            }
            Fader::Group(_) => {
                let channels = self.moved_by(fader, cx);
                let values = self.values(cx);
                values.is_some_and(|values| channels::ticked(values, &channels) != Ticked::None)
                    || self.held_value(fader, cx).is_some()
            }
        };
        let shown = match self.shown_value(fader, cx) {
            Some(value) => SharedString::from(value.to_string()),
            None => tr!("Mixed").into(),
        };
        let value = self.value_of(fader, cx);
        let name = SharedString::from(name.to_owned());
        let (place, width) = match fader {
            Fader::Channel((_, channel)) => {
                (Some(SharedString::from((channel + 1).to_string())), COLUMN)
            }
            Fader::Group(_) => (None, groups::COLUMN),
        };
        let title = match &place {
            Some(place) => format!("{place}: {name}").into(),
            None => name.clone(),
        };
        let is_typed = self.is_typed(fader);
        let field = self.value_field(fader, &title, shown, on, cx);
        let colour = match fader {
            Fader::Channel((fixture, channel)) => {
                self.show(cx).channel(fixture, channel).and_then(|def| def.colour)
            }
            Fader::Group(_) => None,
        };
        let track =
            channel_fader(key("fader"), title.clone(), value..=value, colour, &self.travel, cx)
                .test_support()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let reach = Reach::of(event.modifiers, cx);
                        this.begin_drag(fader, event.position.y, reach, cx);
                    }),
                )
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    let reach = Reach::of(key.modifiers, cx);
                    let others = Modifiers {
                        control: false,
                        platform: false,
                        shift: key.modifiers.shift && reach != Reach::AllFixtures,
                        ..key.modifiers
                    };
                    if let Fader::Channel(channel) = fader
                        && key.key == "space"
                        && key.modifiers.secondary(cx)
                    {
                        this.pick(channel, cx);
                        cx.stop_propagation();
                    } else if (!key.modifiers.modified()
                        || reach != Reach::Selected && !others.modified())
                        && this.step(fader, &key.key, reach, cx)
                    {
                        cx.stop_propagation();
                    }
                }));
        let tick = match fader {
            Fader::Group(_) => None,
            Fader::Channel(channel) => Some(
                Checkbox::new(key("tick"))
                    .checked(on)
                    .accessibility_label(title.clone())
                    .on_change(cx.listener(move |this, on: &bool, window, cx| {
                        // The modifiers of the click, because a box does not tell them.
                        let reach = Reach::of(window.modifiers(), cx);
                        let channels = this.reached(Fader::Channel(channel), reach, cx);
                        this.tick(&channels, *on, cx);
                    })),
            ),
        };
        let full = match (fader, cfg!(target_os = "macos")) {
            (Fader::Group(_), _) => title.clone(),
            (Fader::Channel(_), true) => {
                tr!("{title} (Cmd+click selects for copying, Cmd+drag changes all fixtures of this type, Cmd+Shift+drag all fixtures)", title).into()
            }
            (Fader::Channel(_), false) => {
                tr!("{title} (Ctrl+click selects for copying, Ctrl+drag changes all fixtures of this type, Ctrl+Shift+drag all fixtures)", title).into()
            }
        };
        let hint = match (fader, cfg!(target_os = "macos")) {
            (Fader::Group(_), _) => title.clone(),
            (Fader::Channel(_), true) => {
                tr!("{title} (Cmd+click to select for copying)", title).into()
            }
            (Fader::Channel(_), false) => {
                tr!("{title} (Ctrl+click to select for copying)", title).into()
            }
        };
        let picked = matches!(fader, Fader::Channel(channel) if self.picked.contains(&channel));
        v_flex()
            .id(key("channel"))
            .rounded(sizes(cx).radius_sm)
            .border_2()
            .border_color(if picked { colours.edit_ink.into() } else { transparent_black() })
            .when(picked, |channel| channel.bg(colours.edit_soft))
            .w(rems(width))
            .flex_shrink_0()
            .px(px(2.0))
            .gap_2()
            .items_center()
            .children(tick)
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .items_center()
                    .when(!on && !is_typed, |channel| channel.opacity(0.45))
                    // As high with a button as without.
                    .child(h_flex().w_full().h_7().flex_shrink_0().justify_center().child(mark))
                    .child(
                        v_flex()
                            .id(key("level"))
                            .w_full()
                            .flex_1()
                            .min_h_0()
                            .gap_2()
                            .items_center()
                            .child(field)
                            .child(track)
                            // It would cover the faders beside the one that is pulled.
                            .when(self.drag.is_none(), |level| {
                                level.tooltip(move |window, cx| {
                                    Tooltip::new(full.clone()).build(window, cx)
                                })
                            }),
                    ),
            )
            .child(
                v_flex()
                    .id(key("label"))
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .text_xs()
                    .text_color(if picked { colours.edit_ink } else { colours.ink_muted })
                    .test_support()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if let Fader::Channel(channel) = fader
                            && event.modifiers().secondary(cx)
                        {
                            this.pick(channel, cx);
                        }
                    }))
                    .children(place.map(number))
                    .when(matches!(fader, Fader::Channel(_)), |label| {
                        label
                            .role(Role::ListBoxOption)
                            .aria_label(title.clone())
                            .aria_selected(picked)
                    })
                    .child(
                        div()
                            .w_full()
                            .h_9()
                            .text_center()
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(name),
                    )
                    .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx)),
            )
    }

    fn follow_drag(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                follow_mouse(
                    this,
                    window,
                    |this, event, _, cx| {
                        let is_flat = this.drag.as_ref().is_some_and(|drag| drag.is_flat);
                        let at = if is_flat { -event.position.x } else { event.position.y };
                        this.drag_to(at, event.modifiers.shift, cx);
                        this.move_on_pad(event.position, cx);
                    },
                    |this, _, cx| {
                        this.end_drag(cx);
                        this.end_pad(cx);
                    },
                );
            },
        )
        .size_0()
        .absolute()
    }
}

impl Render for SceneEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shows_fades =
            self.session.read(cx).shows_fades && matches!(self.edited, Edited::Scene(_));
        let groups = self.group_ids(cx);
        let content = match self.view {
            View::Groups if !groups.is_empty() => self.group_faders(&groups, cx).into_any_element(),
            View::Tiles | View::General if has_table(cx) => {
                self.overview(window, cx).into_any_element()
            }
            View::Tiles | View::General | View::Groups => self.general(cx).into_any_element(),
            View::Fixtures => self.strips(window, cx),
        };
        if self.is_wide {
            return self.wide(content, shows_fades, window, cx);
        }
        let title = Some(self.title(cx));
        let (above, in_tools, in_tabs) = match skin(cx) {
            Skin::Modern => (title, None, None),
            Skin::Classic if window.viewport_size().width >= ROOMY => (None, title, None),
            Skin::Classic => (None, None, title),
        };
        if self.has_inspector_elsewhere {
            // What is beside the page says which step it is.
            let title =
                above.filter(|_| !matches!(self.edited, Edited::Step { step: Some(_), .. }));
            let bar = h_flex()
                .flex_shrink_0()
                .flex_wrap()
                .border_t_1()
                .border_color(colours(cx).line)
                .child(div().flex_1().min_w(rems(24.0)).pb_2().child(self.tab_line(title, cx)))
                .child(self.tools(None, cx).border_b_0());
            return v_flex()
                .size_full()
                .child(bar)
                .children(self.fixture_tabs(window, cx))
                .child(div().flex_1().min_h_0().child(content))
                .child(self.follow_drag(cx))
                .into_any_element();
        }
        v_flex()
            .size_full()
            .map(|all| match above {
                Some(title) => all.child(
                    h_flex()
                        .flex_wrap()
                        .border_b_1()
                        .border_color(colours(cx).line)
                        .child(div().flex_1().min_w(rems(14.0)).pl_3().py_1().child(title))
                        .child(self.tools(None, cx).border_b_0()),
                ),
                None => all.child(self.tools(in_tools, cx)),
            })
            .when(shows_fades, |all| all.child(self.speeds.clone()))
            .children(self.sets_bar(cx))
            .child(self.tab_line(in_tabs, cx))
            .children(self.fixture_tabs(window, cx))
            .child(div().flex_1().min_h_0().child(content))
            .child(self.follow_drag(cx))
            .into_any_element()
    }
}
