//! Sets which channels of its fixtures a scene controls, and to which value.

mod channels;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, StyledExt as _, VirtualListScrollHandle,
    h_flex, h_virtual_list, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Command, FixtureId, Function, FunctionId, FunctionKind, Scene, Sequence, Show, Values,
};

use self::channels::{Aspect, Channel, Copied, Ticked};
use crate::functions::steps::rules::set_values;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::channel_mark::channel_mark;
use crate::shared::fixture_picker::pick_fixtures;
use crate::shared::name_field::{NameField, Named};
use crate::shared::parts::{
    address_of, count, divider, empty, focus_ring, number, switch, tool, toolbar,
};
use crate::theme::{colours, sizes};

actions!(scene_editor, [NextValue, PreviousValue, CancelValue]);

/// Where the keys work while a value is typed.
const VALUE: &str = "ChannelValue";

pub fn bindings() -> [KeyBinding; 3] {
    // The kit takes Tab for the next control. This is the same place, and what comes later wins.
    let place = format!("{VALUE} > Input");
    let place = Some(place.as_str());
    [
        KeyBinding::new("tab", NextValue, place),
        KeyBinding::new("shift-tab", PreviousValue, place),
        KeyBinding::new("escape", CancelValue, place),
    ]
}

// In rems, so that everything grows with the text.
const COLUMN: f32 = 3.25;
const STRIP_PADDING: f32 = 0.75;
const STRIP_GAP: f32 = 0.5;
const SHORTEST_FADER: f32 = 3.0;
const CAP: f32 = 1.0;
const LOWEST_STRIP: f32 = 17.0;

/// With Shift, a fader moves this many times slower than the hand.
const FINE: f32 = 8.0;

const PAGE_STEP: i16 = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    General,
    Fixtures,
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
    copied: Option<(FixtureId, Copied)>,
    /// The values of channels that were unticked here, for when they are ticked again.
    last: BTreeMap<Channel, u8>,
    drag: Option<Drag>,
    /// How far a handle can go, which is the same on all faders.
    travel: Rc<Cell<Pixels>>,
    /// Edits are on stage at once. Turned off by "Blind" and for shows, as in QLC+.
    is_live: bool,
    is_shown: bool,
    operating: bool,
    /// The channel whose value is typed at the moment, and the text that was put there first.
    typing: Option<(Channel, String)>,
    input: Entity<InputState>,
    /// Ends with the editor.
    _escape: Subscription,
    /// The channel that was typed last. It gets the focus back, so that the keyboard goes on there.
    typed: Option<Channel>,
    typed_focus: FocusHandle,
    scroll: VirtualListScrollHandle,
    /// Up and down, for windows that are too low for the faders.
    low: ScrollHandle,
}

struct Drag {
    channels: Vec<Channel>,
    from: Pixels,
    start: f32,
    value: f32,
}

fn sequence_of(session: &Session, id: FunctionId) -> Option<&Sequence> {
    match &session.draft(id)?.kind {
        FunctionKind::Sequence(sequence) => Some(sequence),
        _ => None,
    }
}

/// In rems, with the gap to the next one.
fn strip_width(show: &Show, id: FixtureId) -> f32 {
    let columns = show.fixtures.get(&id).map_or(0, |fixture| show.channel_count(fixture));
    // The name of a fixture with one channel needs some room, too.
    columns.max(3) as f32 * COLUMN + 2.0 * STRIP_PADDING + STRIP_GAP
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
        cx.on_release({
            let me = cx.entity_id();
            move |this, cx| {
                this.session.update(cx, |session, cx| session.preview(me, None, cx));
            }
        })
        .detach();
        let operating = session.read(cx).now().live.operating;
        let (Edited::Scene(id) | Edited::Step { sequence: id, .. }) = edited;
        let named = Named::Function(id);
        let name = cx.new(|cx| NameField::new(session.clone(), named, "Scene name", window, cx));
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.take_typed(true, cx);
                window.focus(&this.typed_focus, cx);
            }
            InputEvent::Blur => this.take_typed(false, cx),
            _ => {}
        })
        .detach();
        // Before all shortcuts and whatever has the focus, because the pointer holds the fader.
        let this = cx.weak_entity();
        let escape = cx.intercept_keystrokes({
            move |event, _, cx| {
                let cancelled = event.keystroke.key == "escape"
                    && this.update(cx, |this, cx| this.cancel_drag(cx)).unwrap_or(false);
                if cancelled {
                    cx.stop_propagation();
                }
            }
        });
        let mut this = Self {
            session,
            edited,
            name,
            view: View::Fixtures,
            selected: BTreeSet::new(),
            awaited: BTreeSet::new(),
            anchor: None,
            copied: None,
            last: BTreeMap::new(),
            drag: None,
            travel: Rc::new(Cell::new(px(100.0))),
            is_live: !operating,
            is_shown,
            operating,
            typing: None,
            input,
            _escape: escape,
            typed: None,
            typed_focus: cx.focus_handle().tab_stop(true),
            scroll: VirtualListScrollHandle::new(),
            low: ScrollHandle::new(),
        };
        this.put_on_stage(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let operating = self.session.read(cx).now().live.operating;
        if operating != self.operating {
            self.is_live = !operating;
        }
        self.operating = operating;
        let fixtures = self.fixtures(cx);
        // What is no longer in the scene is not selected either, or "none" would mean "all".
        if self.awaited.iter().any(|id| fixtures.contains(id)) {
            self.selected = std::mem::take(&mut self.awaited);
        }
        self.selected.retain(|id| fixtures.contains(id));
        self.put_on_stage(cx);
        cx.notify();
    }

    fn put_on_stage(&mut self, cx: &mut Context<Self>) {
        let mut values = None;
        // A running sequence shows its steps itself.
        let runs = match self.edited {
            Edited::Step { sequence, .. } => self.session.read(cx).is_active(sequence),
            Edited::Scene(_) => false,
        };
        if self.is_live && self.is_shown && !runs {
            values = self.values(cx).cloned();
            if let (Some(values), Some(drag)) = (&mut values, &self.drag) {
                channels::set(values, &drag.channels, Some(drag.value.round() as u8));
            }
        }
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, values.as_ref(), cx));
    }

    pub fn show_on_stage(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if self.operating && !is_shown {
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
        self.take_typed(false, cx);
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    fn show<'a>(&self, cx: &'a App) -> &'a Arc<Show> {
        &self.session.read(cx).now().show
    }

    /// Shows the values of another step.
    pub fn show_step(&mut self, new: Option<usize>, cx: &mut Context<Self>) {
        let Edited::Step { sequence, step } = self.edited else { return };
        if step != new {
            self.take_typed(false, cx);
            self.drag = None;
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

    /// The selected fixtures, or all if none is selected.
    fn scope(&self, cx: &App) -> Vec<FixtureId> {
        let mut fixtures = self.fixtures(cx);
        fixtures.retain(|id| self.selected.is_empty() || self.selected.contains(id));
        fixtures
    }

    fn change(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Show, &mut Values),
    ) {
        let show = self.show(cx).clone();
        let id = match self.edited {
            Edited::Scene(id) => id,
            Edited::Step { sequence, step } => {
                return self.change_step(sequence, step, what, cx, change);
            }
        };
        let Some(function) = show.functions.get(&id) else { return };
        let FunctionKind::Scene(scene) = &function.kind else { return };
        let fixtures = &scene.palette_fixtures;
        let mut values = scene.values.clone();
        fixtures.iter().for_each(|id| _ = values.entry(*id).or_default());
        let before = values.clone();
        change(&show, &mut values);
        if values == before {
            return;
        }
        let label = format!("{what} in {}", function.name);
        let blind = !self.is_live;
        if values.keys().eq(before.keys()) {
            // Channel by channel, because an edit before this one may still be on its way.
            let changes = channels::changes(&before, &values).map(|((fixture, channel), value)| {
                Command::SetSceneChannel { scene: id, fixture, channel, value }
            });
            let commands = changes.collect();
            return self.session.update(cx, |session, cx| match blind {
                true => session.edit_blind(label, commands, cx),
                false => session.edit(label, commands, cx),
            });
        }
        // Palettes are for all fixtures of the scene, in the order in which they were added.
        let mut palette_fixtures: Vec<_> =
            fixtures.iter().copied().filter(|id| values.contains_key(id)).collect();
        if !scene.palettes.is_empty() {
            palette_fixtures.extend(values.keys().filter(|id| !fixtures.contains(id)));
        }
        let kind = FunctionKind::Scene(Scene { values, palette_fixtures, ..scene.clone() });
        let command = Command::PutFunction(id, Function { kind, ..function.clone() });
        self.session.update(cx, |session, cx| match blind {
            true => session.edit_blind(label, vec![command], cx),
            false => session.edit(label, vec![command], cx),
        });
    }

    fn change_step(
        &mut self,
        id: FunctionId,
        step: Option<usize>,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Show, &mut Values),
    ) {
        let session = self.session.read(cx);
        let Some(mut function) = session.draft(id).cloned() else { return };
        let FunctionKind::Sequence(sequence) = &mut function.kind else { return };
        let Some(mut scene) = session.draft(sequence.scene).cloned() else { return };
        let FunctionKind::Scene(Scene { values: bound, .. }) = &mut scene.kind else { return };
        let mut values = match step {
            Some(step) => match sequence.steps.get(step) {
                Some(step) => step.values.clone(),
                None => return,
            },
            None => bound.clone(),
        };
        // Also the fixtures without channels, which only the scene knows.
        bound.keys().for_each(|id| _ = values.entry(*id).or_default());
        let before = values.clone();
        change(&session.now().show, &mut values);
        if values == before {
            return;
        }
        let label = match step {
            Some(step) => format!("{what} in step {} of {}", step + 1, function.name),
            None => format!("{what} in {}", function.name),
        };
        let bound_id = sequence.scene;
        set_values(sequence, bound, step, values);
        let commands =
            vec![Command::PutFunction(bound_id, scene), Command::PutFunction(id, function)];
        let blind = !self.is_live;
        self.session.update(cx, |session, cx| match blind {
            true => session.edit_blind(label, commands, cx),
            false => session.edit(label, commands, cx),
        });
    }

    /// The channels that change together with this one.
    fn together(&self, channel: Channel, cx: &App) -> Vec<Channel> {
        match self.selected.contains(&channel.0) {
            true => channels::on_each(self.show(cx), channel, self.scope(cx)),
            false => vec![channel],
        }
    }

    fn tick(&mut self, channels: &[Channel], on: bool, cx: &mut Context<Self>) {
        if on {
            let last = self.last.clone();
            self.change("Tick channels", cx, |_, values| {
                channels::tick(values, channels, |channel| last.get(channel).copied());
            });
            return;
        }
        for &(fixture, channel) in channels {
            let value = self.values(cx).and_then(|values| values.get(&fixture)?.get(&channel));
            if let Some(&value) = value {
                self.last.insert((fixture, channel), value);
            }
        }
        self.change("Untick channels", cx, |_, values| channels::set(values, channels, None));
    }

    fn set(&mut self, channels: &[Channel], value: u8, cx: &mut Context<Self>) {
        self.change("Change values", cx, |_, values| channels::set(values, channels, Some(value)));
    }

    /// What the fader shows: the value, or what it was before the channel was unticked.
    fn value_of(&self, channel: Channel, cx: &App) -> u8 {
        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.channels.contains(&channel)) {
            return drag.value.round() as u8;
        }
        let set = self.values(cx).and_then(|values| values.get(&channel.0)?.get(&channel.1));
        set.or_else(|| self.last.get(&channel)).copied().unwrap_or(0)
    }

    fn begin_drag(&mut self, channel: Channel, at: Pixels, cx: &mut Context<Self>) {
        let value = f32::from(self.value_of(channel, cx));
        let channels = self.together(channel, cx);
        self.drag = Some(Drag { channels, from: at, start: value, value });
        cx.notify();
    }

    fn drag_to(&mut self, at: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        let length = f32::from(self.travel.get()).max(1.0) * if fine { FINE } else { 1.0 };
        let value = (drag.value + f32::from(drag.from - at) / length * 255.0).clamp(0.0, 255.0);
        (drag.value, drag.from) = (value, at);
        self.put_on_stage(cx);
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if drag.value.round() != drag.start {
            self.set(&drag.channels, drag.value.round() as u8, cx);
        }
        cx.notify();
    }

    /// Whether a fader was held.
    fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let was_held = self.drag.take().is_some();
        if was_held {
            self.put_on_stage(cx);
            cx.notify();
        }
        was_held
    }

    fn step(&mut self, channel: Channel, key: &str, cx: &mut Context<Self>) -> bool {
        let value = i16::from(self.value_of(channel, cx));
        let value = match key {
            "up" => value + 1,
            "down" => value - 1,
            "pageup" => value + PAGE_STEP,
            "pagedown" => value - PAGE_STEP,
            "home" => 255,
            "end" => 0,
            _ => return false,
        };
        self.set(&self.together(channel, cx), value.clamp(0, 255) as u8, cx);
        true
    }

    fn begin_typing(&mut self, channel: Channel, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.value_of(channel, cx).to_string();
        self.typing = Some((channel, value.clone()));
        self.typed = Some(channel);
        self.input.update(cx, |input, cx| {
            input.set_value(value, window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    /// Without Enter, only a value that was changed is taken. Passing by ticks no channel.
    fn take_typed(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let Some((channel, before)) = self.typing.take() else { return };
        let typed = self.input.read(cx).value();
        if let Ok(value) = typed.trim().parse::<u32>().map(|value| value.min(255) as u8)
            && (confirmed || typed != before)
        {
            self.set(&self.together(channel, cx), value, cx);
        }
        cx.notify();
    }

    /// Goes on with the channel beside the one that is typed, also into the next fixture.
    fn type_beside(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((channel, _)) = self.typing else { return };
        let fixtures = self.fixtures(cx);
        let all = channels::all_of(self.show(cx), fixtures.iter().copied());
        self.take_typed(false, cx);
        let index = all.iter().position(|other| *other == channel);
        let next = index.and_then(|index| match forward {
            true => all.get(index + 1),
            false => all.get(index.checked_sub(1)?),
        });
        if let Some(&next) = next {
            self.reveal(next, window.rem_size(), cx);
            self.begin_typing(next, window, cx);
        } else {
            window.focus(&self.typed_focus, cx);
        }
    }

    /// Scrolls to the column of a channel.
    fn reveal(&self, channel: Channel, rem: Pixels, cx: &App) {
        let show = self.show(cx);
        let before = self.fixtures(cx).into_iter().take_while(|id| *id != channel.0);
        let left: f32 = before.map(|id| strip_width(show, id)).sum();
        let left = rems(left + STRIP_PADDING + f32::from(channel.1) * COLUMN).to_pixels(rem);
        let right = left + rems(COLUMN).to_pixels(rem);
        let (offset, width) = (self.scroll.offset(), self.scroll.bounds().size.width);
        let x = offset.x.min(width - right).max(-left);
        self.scroll.set_offset(point(x, offset.y));
    }

    fn select(&mut self, id: FixtureId, modifiers: Modifiers, cx: &mut Context<Self>) {
        let fixtures = self.fixtures(cx);
        let place = |wanted| fixtures.iter().position(|id| Some(*id) == wanted);
        if modifiers.shift
            && let (Some(from), Some(to)) = (place(self.anchor), place(Some(id)))
        {
            self.selected = fixtures[from.min(to)..=from.max(to)].iter().copied().collect();
        } else if modifiers.secondary(cx) {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
        } else {
            let only = BTreeSet::from([id]);
            self.selected = if self.selected == only { BTreeSet::new() } else { only };
            self.anchor = Some(id);
        }
        cx.notify();
    }

    fn add_fixtures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let show = self.show(cx).clone();
        let without = self.fixtures(cx).into_iter().collect();
        pick_fixtures(show, without, window, cx, move |chosen, cx| {
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.change("Add fixtures", cx, |_, values| {
                    chosen.iter().for_each(|id| _ = values.entry(*id).or_default());
                });
                // They are in the scene as soon as the engine has answered.
                this.awaited = chosen.into_iter().collect();
            });
        });
    }

    fn remove_fixtures(&mut self, cx: &mut Context<Self>) {
        let selected = std::mem::take(&mut self.selected);
        self.change("Remove fixtures", cx, |_, values| {
            values.retain(|id, _| !selected.contains(id));
        });
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(&id) = self.scope(cx).first()
            && let Some(values) = self.values(cx)
        {
            self.copied = Some((id, channels::copied(self.show(cx), values, id)));
            cx.notify();
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let (Some((from, copied)), to) = (self.copied.clone(), self.scope(cx)) else { return };
        self.change("Paste values", cx, |show, values| {
            to.iter().for_each(|&to| channels::copy(show, values, from, &copied, to));
        });
    }

    fn copy_to_all(&mut self, cx: &mut Context<Self>) {
        let Some(&from) = self.scope(cx).first() else { return };
        let to = self.fixtures(cx);
        self.change("Copy to all fixtures", cx, |show, values| {
            let copied = channels::copied(show, values, from);
            to.iter().for_each(|&to| channels::copy(show, values, from, &copied, to));
        });
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let scope = self.scope(cx);
        let none = scope.is_empty();
        let one = scope.iter().filter(|id| self.selected.contains(id)).count() == 1;
        let tick_all = |on: bool| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                let channels = channels::all_of(this.show(cx), this.scope(cx));
                this.tick(&channels, on, cx);
            }
        };
        toolbar(cx)
            .child(
                tool("tick-all", QlcIcon::Check, "Enable all channels", !none)
                    .on_click(cx.listener(tick_all(true))),
            )
            .child(
                tool("untick-all", QlcIcon::Uncheck, "Disable all channels", !none)
                    .on_click(cx.listener(tick_all(false))),
            )
            .child(self.aspects(&scope, cx))
            .child(divider(cx))
            .child(
                tool("copy", QlcIcon::Copy, "Copy the values of the selected fixture", one)
                    .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
            )
            .child(
                tool(
                    "paste",
                    QlcIcon::Paste,
                    "Paste values to the selected fixtures",
                    self.copied.is_some() && !self.selected.is_empty(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.paste(cx))),
            )
            .child(
                tool("copy-to-all", QlcIcon::CopyToAll, "Copy the values to all fixtures", one)
                    .on_click(cx.listener(|this, _, _, cx| this.copy_to_all(cx))),
            )
            .child(divider(cx))
            .child(switch("blind", QlcIcon::Blind, "Blind", true, !self.is_live, cx).on_click(
                cx.listener(|this, _, _, cx| {
                    this.is_live = !this.is_live;
                    this.put_on_stage(cx);
                    cx.notify();
                }),
            ))
            .child(divider(cx))
            .child(match self.edited {
                Edited::Scene(_) => self.name.clone().into_any_element(),
                Edited::Step { step, .. } => div()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(match step {
                        Some(step) => format!("Values of step {}", step + 1),
                        None => "Values of new steps".into(),
                    })
                    .into_any_element(),
            })
    }

    /// Ticks one kind of channel for several fixtures at once.
    fn aspects(&self, scope: &[FixtureId], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = match self.selected.is_empty() {
            true => "All fixtures".to_owned(),
            false => count(scope.len(), "selected fixture"),
        };
        let this = cx.entity();
        Button::new("aspects")
            .ghost()
            .label("Channels")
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
                        Ticked::Some => format!("{} (some)", aspect.name()),
                        _ => aspect.name().into(),
                    };
                    menu.item(PopupMenuItem::new(name).checked(!on).on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.tick(&found, on, cx));
                    }))
                })
            })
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
                    .tab_index(0)
                    .test_support()
                    .h(sizes().row_sm)
                    .px_3()
                    .gap_2()
                    .when(on, |row| row.bg(colours.edit_soft).text_color(colours.edit_ink))
                    .when(!on, |row| row.hover(|style| style.bg(colours.hover)))
                    .focus_visible(|style| style.shadow(focus_ring(cx)))
                    .child(QlcIcon::Fixture.image())
                    .child(div().flex_1().min_w_0().truncate().child(fixture.name.clone()))
                    .child(number(address_of(fixture)).text_sm().text_color(colours.ink_muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.select(id, event.modifiers(), cx);
                    })),
            )
        });
        let rows: Vec<_> = rows.collect();
        let list = match rows.is_empty() {
            true => empty("No fixtures", None, cx).into_any_element(),
            false => v_flex()
                .id("scene-fixtures")
                .role(Role::ListBox)
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element(),
        };
        h_flex().size_full().items_stretch().child(list).child(
            v_flex()
                .p_2()
                .gap_1()
                .border_l_1()
                .border_color(colours.line)
                .child(
                    tool("add-fixtures", QlcIcon::Add, "Add fixtures", true)
                        .on_click(cx.listener(|this, _, window, cx| this.add_fixtures(window, cx))),
                )
                .child(
                    tool(
                        "remove-fixtures",
                        QlcIcon::Remove,
                        "Remove the selected fixtures",
                        !self.selected.is_empty(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.remove_fixtures(cx))),
                ),
        )
    }

    fn strips(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let show = self.show(cx).clone();
        let fixtures = Rc::new(self.fixtures(cx));
        if fixtures.is_empty() {
            return empty("No fixtures", None, cx)
                .size_full()
                .child(
                    Button::new("add-first-fixtures")
                        .label("Add fixtures")
                        .primary()
                        .mt_2()
                        .on_click(cx.listener(|this, _, window, cx| this.add_fixtures(window, cx))),
                )
                .into_any_element();
        }
        let rem = window.rem_size();
        let width = |id: &FixtureId| size(rems(strip_width(&show, *id)).to_pixels(rem), px(0.0));
        let widths = Rc::new(fixtures.iter().map(width).collect::<Vec<_>>());
        let list = h_virtual_list(cx.entity(), "strips", widths, move |this, range, _, cx| {
            let strips = fixtures[range].iter();
            strips.filter_map(|&id| this.strip(id, cx)).collect::<Vec<_>>()
        });
        let (across, low) = (self.scroll.clone(), self.low.clone());
        let strips = div()
            .size_full()
            .min_h(rems(LOWEST_STRIP))
            .p_2()
            .child(list.track_scroll(&self.scroll).size_full())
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
                    .child(Scrollbar::horizontal(&self.scroll)),
            )
            .into_any_element()
    }

    fn strip(&self, id: FixtureId, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let show = self.show(cx).clone();
        let fixture = show.fixtures.get(&id)?;
        let on = self.selected.contains(&id);
        let colours = colours(cx);
        let channels = show.channels(fixture).unwrap_or_default();
        let columns: Vec<_> = (0..)
            .zip(channels)
            .map(|(channel, def)| {
                self.column((id, channel), &def.name, channel_mark(def, cx), cx).into_any_element()
            })
            .collect();
        let name = SharedString::from(fixture.name.clone());
        let title = name.clone();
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
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .tab_index(0)
                    .test_support()
                    .h(sizes().control)
                    .flex_shrink_0()
                    .px(rems(STRIP_PADDING))
                    .gap_2()
                    .when(on, |head| head.bg(colours.edit_soft))
                    .when(!on, |head| head.hover(|style| style.bg(colours.hover)))
                    .focus_visible(|style| style.border_2().border_color(colours.edit_ink))
                    .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                    .child(div().flex_1().min_w_0().truncate().font_medium().child(name))
                    .child(number(address_of(fixture)).text_xs().text_color(colours.ink_muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.select(id, event.modifiers(), cx);
                    })),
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

    fn column(
        &self,
        channel: Channel,
        name: &str,
        mark: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colours = colours(cx);
        let key = |what: &str| SharedString::from(format!("{what}-{}-{}", channel.0.0, channel.1));
        let on = self
            .values(cx)
            .is_some_and(|values| channels::ticked(values, &[channel]) == Ticked::All)
            || self.drag.as_ref().is_some_and(|drag| drag.channels.contains(&channel));
        let value = self.value_of(channel, cx);
        let name = SharedString::from(name.to_owned());
        let title = SharedString::from(format!("{}: {name}", channel.1 + 1));
        let is_typed = self.typing.as_ref().is_some_and(|(typed, _)| *typed == channel);
        let field = match is_typed {
            true => div()
                .key_context(VALUE)
                .on_action(cx.listener(|this, _: &NextValue, window, cx| {
                    this.type_beside(true, window, cx);
                }))
                .on_action(cx.listener(|this, _: &PreviousValue, window, cx| {
                    this.type_beside(false, window, cx);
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
            false => number(value.to_string())
                .id(key("value"))
                .role(Role::Button)
                .aria_label(format!("{title}, value {value}"))
                .tab_index(0)
                .when(self.typed == Some(channel), |value| value.track_focus(&self.typed_focus))
                .test_support()
                .w_full()
                .flex_shrink_0()
                .h(sizes().control_sm)
                .flex()
                .items_center()
                .justify_center()
                .rounded(sizes().radius_sm)
                .border_1()
                .border_color(if on { colours.edge } else { colours.line })
                .text_sm()
                .focus_visible(|style| style.border_color(colours.edit_ink))
                .hover(|style| style.bg(colours.hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.begin_typing(channel, window, cx);
                }))
                .into_any_element(),
        };
        let part = f32::from(value) / 255.0;
        let travel = self.travel.clone();
        let fader = div()
            .id(key("fader"))
            .role(Role::Slider)
            .aria_label(title.clone())
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(0.0)
            .aria_max_numeric_value(255.0)
            .tab_index(0)
            .test_support()
            .relative()
            .w_full()
            .flex_1()
            .min_h(rems(SHORTEST_FADER))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(0.5))
                    .ml(px(-2.0))
                    .w(px(4.0))
                    .rounded_full()
                    .bg(colours.well),
            )
            .child(
                // Where the lower edge of the handle can be.
                div()
                    .absolute()
                    .top(rems(CAP))
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .child(
                        canvas(move |bounds, _, _| travel.set(bounds.size.height), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(relative(0.5))
                            .ml(px(-2.0))
                            .w(px(4.0))
                            .h(relative(part))
                            .rounded_full()
                            .bg(colours.ink_muted),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(relative(part))
                            .left_2()
                            .right_2()
                            .h(rems(CAP))
                            .rounded(sizes().radius_sm)
                            .border_1()
                            .border_color(colours.edge)
                            .bg(colours.raised),
                    ),
            )
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.begin_drag(channel, event.position.y, cx);
                }),
            )
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if !key.modifiers.modified() && this.step(channel, &key.key, cx) {
                    cx.stop_propagation();
                }
            }));
        let tick = Checkbox::new(key("tick"))
            .checked(on)
            .accessibility_label(title.clone())
            .on_change(cx.listener(move |this, on: &bool, window, cx| {
                // The modifiers of the click, because a box does not tell them.
                let channels = match window.modifiers().secondary(cx) {
                    true => channels::on_same_type(this.show(cx), channel, this.fixtures(cx)),
                    false => this.together(channel, cx),
                };
                this.tick(&channels, *on, cx);
            }));
        v_flex()
            .id(key("channel"))
            .w(rems(COLUMN))
            .flex_shrink_0()
            .px_1()
            .gap_2()
            .items_center()
            .child(tick)
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .items_center()
                    .when(!on && !is_typed, |channel| channel.opacity(0.45))
                    .child(mark)
                    .child(field)
                    .child(fader),
            )
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .text_xs()
                    .text_color(colours.ink_muted)
                    .child(number((channel.1 + 1).to_string()))
                    .child(div().w_full().h_9().text_center().line_clamp(2).child(name)),
            )
            .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
    }

    /// Follows the pointer everywhere in the window while a fader is held. Always there, because
    /// the button can be released before the next frame.
    fn follow_drag(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        // The editor may be closed by now.
                        _ = moving.update(cx, |this, cx| {
                            this.drag_to(event.position.y, event.modifiers.shift, cx);
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        _ = this.update(cx, |this, cx| this.end_drag(cx));
                    }
                });
            },
        )
        .size_0()
        .absolute()
    }
}

impl Render for SceneEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.fixtures(cx).iter().filter(|id| self.selected.contains(id)).count();
        let content = match self.view {
            View::General => self.general(cx).into_any_element(),
            View::Fixtures => self.strips(window, cx),
        };
        let views = [View::General, View::Fixtures];
        v_flex()
            .size_full()
            .child(self.tools(cx))
            .child(
                h_flex()
                    .px_2()
                    .pt_2()
                    .gap_3()
                    .child(
                        TabBar::new("scene-views")
                            .segmented()
                            .selected_index(usize::from(self.view == View::Fixtures))
                            .children(["General", "All fixtures"])
                            .on_click(cx.listener(move |this, index: &usize, _, cx| {
                                this.view = views[*index];
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .children((selected > 0).then(|| {
                        div()
                            .text_sm()
                            .text_color(colours(cx).ink_muted)
                            .child(format!("{} selected", count(selected, "fixture")))
                    })),
            )
            .child(div().flex_1().min_h_0().child(content))
            .child(self.follow_drag(cx))
    }
}
