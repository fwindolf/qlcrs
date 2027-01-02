//! The tab "Simple Desk": a fader for every channel, and playbacks for cues made with them.

mod clone;
mod cues;
mod strips;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{
    Disableable as _, Sizable as _, VirtualListScrollHandle, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{
    ChannelsGroup, ChannelsGroupId, Cue, CueStackId, DmxChannel, FixtureId, Show, SimpleDeskAction,
    UNIVERSE_SIZE,
};
use qlcrs_language::{count, text, tr, translate};

use self::cues::Column;
use crate::functions::inspector::{has_inspector, redraw_with_room};
use crate::icons::QlcIcon;
use crate::session::{Session, Status};
use crate::shared::choice::{Choice, Choices, choices, show as show_choice};
use crate::shared::fader::{StepTyped, Travel, moved, stepped, typed_keys};
use crate::shared::follow::follow_mouse;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::panel::{panel, whole};
use crate::shared::parts::{divider, switch, tool, toolbar, universe_name};
use crate::shared::spot::{Spot, Spotted as _};
use crate::theme::{colours, sizes};

actions!(desk, [NextField, PreviousField, CancelField]);

/// Where the keys work while something is typed.
const TYPING: &str = "DeskField";
/// How many channels QLC+ 4 shows beside each other.
const PER_PAGE: u32 = 32;
const PAGES: u32 = (UNIVERSE_SIZE as u32).div_ceil(PER_PAGE);
/// How long a fader shows what it has sent, because the answer may not be here.
const UNTIL_ANSWER: Duration = Duration::from_millis(300);
/// How much is left of what does nothing at the moment.
const OFF: f32 = 0.45;
/// From this width on, the playbacks and their cues are beside each other.
const SIDE_BY_SIDE: Rems = rems(74.0);
/// Of the cues in the modern look.
const STACK_WIDTH: Rems = rems(29.0);
const TABS: [&str; 2] = [text!("Cue Stack"), text!("Channel groups")];

pub fn bindings() -> Vec<KeyBinding> {
    // The kit takes Tab for the next control. This is the same place, and what comes later wins.
    let place = format!("{TYPING} > Input");
    let steps = typed_keys(&place);
    let place = Some(place.as_str());
    let keys = [
        KeyBinding::new("tab", NextField, place),
        KeyBinding::new("shift-tab", PreviousField, place),
        KeyBinding::new("escape", CancelField, place),
    ];
    keys.into_iter().chain(steps).collect()
}

/// A button with a border and an icon of QLC+, as it stands beside faders there. Give it a height.
fn framed(
    id: impl Into<ElementId>,
    icon: QlcIcon,
    sign: Rems,
    name: impl Into<SharedString>,
    enabled: bool,
    cx: &App,
) -> Button {
    let name = name.into();
    Button::new(id)
        .flex_shrink_0()
        .px_0()
        .border_color(colours(cx).control_line)
        .tooltip(name.clone())
        .accessibility_label(name)
        .disabled(!enabled)
        .child(icon.of_tool(enabled, cx).size(sign))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fader {
    Channel(DmxChannel),
    Group(ChannelsGroupId),
    Playback(CueStackId),
}

impl Fader {
    fn key(self, part: &str) -> SharedString {
        let (kind, number) = match self {
            Self::Channel(channel) => ("channel", channel.0),
            Self::Group(id) => ("group", id.0),
            Self::Playback(id) => ("playback", id.0),
        };
        format!("desk-{kind}-{part}-{number}").into()
    }
}

/// What the pointer holds.
#[derive(Clone, Copy, Debug)]
enum Held {
    Fader {
        fader: Fader,
        from: Pixels,
        start: u8,
        /// Finer than what is sent.
        value: f32,
    },
    Flash(CueStackId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Value(Fader),
    Cue(usize, Column),
}

struct Typing {
    field: Field,
    /// What it showed before.
    before: String,
}

/// Which channels belong to what, in one universe.
#[derive(Default)]
struct Patched {
    /// The show that it is about. An edit makes a new one.
    of: Weak<Show>,
    universe: u16,
    channels: BTreeMap<u16, (FixtureId, u16)>,
    /// In the order of their addresses.
    fixtures: Vec<FixtureId>,
}

impl Patched {
    fn new(show: &Arc<Show>, universe: u16) -> Self {
        let inside = show.fixtures.iter().filter(|(_, fixture)| fixture.universe == universe);
        let mut fixtures: Vec<_> = inside.map(|(&id, fixture)| (fixture.address, id)).collect();
        fixtures.sort_unstable();
        let channels = fixtures.iter().flat_map(|&(address, id)| {
            let channels = show.channel_count(&show.fixtures[&id]) as u16;
            (0..channels).map(move |channel| (address.saturating_add(channel), (id, channel)))
        });
        Self {
            of: Arc::downgrade(show),
            universe,
            channels: channels.collect(),
            fixtures: fixtures.into_iter().map(|(_, id)| id).collect(),
        }
    }
}

pub struct Desk {
    session: Entity<Session>,
    by_fixture: bool,
    universe: u16,
    universes: Entity<Choices<u16>>,
    /// From 0.
    page: u32,
    /// The pages of the other universes.
    pages: BTreeMap<u16, u32>,
    page_field: Entity<NumberField>,
    patched: Patched,
    /// One of [`TABS`].
    tab: usize,
    held: Option<Held>,
    /// The key that is down on the flash button of a playback.
    flash_key: Option<(CueStackId, String)>,
    /// What a fader has sent last.
    sent: Option<(Fader, u8, Instant)>,
    /// Draws again when [`UNTIL_ANSWER`] is over.
    _answer: Task<()>,
    typing: Option<Typing>,
    input: Entity<InputState>,
    /// Gets the focus after something was typed.
    focus: FocusHandle,
    /// Of the faders for channels, and of those below.
    travels: [Travel; 2],
    stack: CueStackId,
    /// Whether the faders show and change the selected cue.
    edits_cue: bool,
    /// The cue that is on the faders, as it was left here.
    edited: Option<Cue>,
    selected: BTreeSet<usize>,
    /// What was selected before the last click.
    before_click: BTreeSet<usize>,
    /// Where a range begins that Shift selects.
    anchor: Option<usize>,
    list: FocusHandle,
    strips: VirtualListScrollHandle,
    channels: ScrollHandle,
    cues: UniformListScrollHandle,
    /// [`Session::opened`] of the project that is shown.
    opened: u64,
    _subscriptions: [Subscription; 6],
}

impl Desk {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        redraw_with_room(window, cx);
        let (universes, chosen) =
            choices(Vec::new(), window, cx, |this: &mut Self, it, window, cx| {
                this.finish_typing(cx);
                this.pages.insert(this.universe, this.page);
                this.universe = it;
                let page = this.pages.get(&it).copied().unwrap_or(0);
                this.open_page(page, window, cx);
                this.follow(window, cx);
            });
        let page_field =
            cx.new(|cx| NumberField::new("desk-page", tr!("Page"), 1, 1..=PAGES, window, cx));
        let input = cx.new(|cx| InputState::new(window, cx));
        let focus = cx.focus_handle();
        let subscriptions = [
            chosen,
            // Whatever has the focus then hears the key go up.
            cx.on_focus_out(&focus, window, |this, _, _, cx| this.end_flash_key(cx)),
            cx.subscribe_in(&page_field, window, |this, _, chosen: &Chosen, window, cx| {
                this.open_page(chosen.0 - 1, window, cx);
            }),
            cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.end_typing(true, window, cx),
                InputEvent::Blur => this.take_typed(false, cx),
                _ => {}
            }),
            cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_window_activation(window, |this, window, cx| {
                if !window.is_window_active() {
                    this.let_go(cx);
                }
            }),
        ];
        let opened = session.read(cx).opened;
        let mut this = Self {
            session,
            by_fixture: false,
            universe: 0,
            universes,
            page: 0,
            pages: BTreeMap::new(),
            page_field,
            patched: Patched::default(),
            tab: 0,
            held: None,
            flash_key: None,
            sent: None,
            _answer: Task::ready(()),
            typing: None,
            input,
            focus,
            travels: [(); 2].map(|()| Rc::new(Cell::default())),
            stack: CueStackId(0),
            edits_cue: false,
            edited: None,
            selected: BTreeSet::new(),
            before_click: BTreeSet::new(),
            anchor: None,
            list: cx.focus_handle(),
            strips: VirtualListScrollHandle::new(),
            channels: ScrollHandle::new(),
            cues: UniformListScrollHandle::new(),
            opened,
            _subscriptions: subscriptions,
        };
        this.follow(window, cx);
        this
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
    }

    fn show<'a>(&self, cx: &'a App) -> &'a Arc<Show> {
        &self.session.read(cx).now().show
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let (opened, is_connected) = (session.opened, session.status == Status::Connected);
        let show = session.now().show.clone();
        if std::mem::replace(&mut self.opened, opened) != opened {
            (self.universe, self.stack, self.edits_cue) = (0, CueStackId(0), false);
            self.selected.clear();
            self.edited = None;
            self.pages.clear();
            // Nothing that is held goes on in another show.
            (self.held, self.flash_key, self.sent) = (None, None, None);
            self.typing = None;
            self.open_page(0, window, cx);
        }
        if !is_connected {
            (self.held, self.flash_key) = (None, None);
            self.typing = None;
        }
        let is_same = std::ptr::eq(self.patched.of.as_ptr(), Arc::as_ptr(&show));
        if !is_same || self.patched.universe != self.universe {
            let used = show.fixtures.values().map(|fixture| fixture.universe);
            let all: BTreeSet<u16> = show.universes.keys().copied().chain(used).collect();
            if !all.contains(&self.universe) {
                self.universe = all.first().copied().unwrap_or(0);
            }
            let name =
                |universe| Choice { value: universe, title: universe_name(&show, universe).into() };
            let all = all.into_iter().map(name).collect();
            self.universes.update(cx, |field, cx| field.set_items(all, window, cx));
            show_choice(&self.universes, &self.universe, window, cx);
            self.patched = Patched::new(&show, self.universe);
            let cues = self.cues(cx).len();
            self.selected.retain(|row| *row < cues);
            // What was typed would go to another cue.
            let is_gone =
                |typing: &Typing| matches!(typing.field, Field::Cue(row, _) if row >= cues);
            self.typing.take_if(|typing| is_gone(typing));
            self.follow_edited_cue(cx);
        }
        cx.notify();
    }

    fn open_page(&mut self, page: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page.min(PAGES - 1);
        let shown = self.page + 1;
        self.page_field.update(cx, |field, cx| field.set(shown, window, cx));
        cx.notify();
    }

    fn act(&mut self, action: SimpleDeskAction, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.ask(Request::SimpleDesk(action), cx));
        cx.notify();
    }

    fn group<'a>(&self, id: ChannelsGroupId, cx: &'a App) -> Option<&'a ChannelsGroup> {
        let mut groups = self.show(cx).channels_groups.iter();
        groups.find(|(other, _)| *other == id).map(|(_, group)| group)
    }

    /// The channels that a fader moves.
    fn channels_of(&self, fader: Fader, cx: &App) -> Vec<DmxChannel> {
        match fader {
            Fader::Channel(channel) => vec![channel],
            Fader::Group(id) => {
                let show = self.show(cx);
                let channels = self.group(id, cx).map_or(&[][..], |group| &group.channels);
                let dmx = channels.iter().filter_map(|(fixture, channel)| {
                    let fixture = show.fixtures.get(fixture)?;
                    let address = fixture.address.checked_add(*channel)?;
                    Some(DmxChannel::new(fixture.universe, address))
                });
                dmx.collect()
            }
            Fader::Playback(_) => Vec::new(),
        }
    }

    fn is_held(&self, fader: Fader, cx: &App) -> bool {
        let held = &self.session.read(cx).now().simple_desk.values;
        self.channels_of(fader, cx).iter().any(|channel| held.contains_key(channel))
    }

    fn value_of(&self, fader: Fader, cx: &App) -> u8 {
        match (&self.held, self.sent) {
            (Some(Held::Fader { fader: held, value, .. }), _) if *held == fader => {
                return value.round() as u8;
            }
            (_, Some((sent, value, at)))
                if sent == fader
                    && cx.background_executor().now().duration_since(at) < UNTIL_ANSWER =>
            {
                return value;
            }
            _ => {}
        }
        let session = self.session.read(cx);
        let desk = &session.now().simple_desk;
        match fader {
            Fader::Channel(channel) => desk.values.get(&channel).copied().unwrap_or_else(|| {
                let frame = session.mirror.frames.get(channel.universe() as usize);
                let place = channel.0 as usize % UNIVERSE_SIZE;
                frame.and_then(|frame| frame.get(place)).copied().unwrap_or(0)
            }),
            Fader::Group(id) => desk.groups.get(&id).copied().unwrap_or(0),
            Fader::Playback(id) => desk.playbacks.get(&id).map_or(0, |playback| playback.level),
        }
    }

    /// A playback without cues does nothing.
    fn works(&self, fader: Fader, cx: &App) -> bool {
        match fader {
            Fader::Playback(id) => self.has_cues(id, cx),
            _ => true,
        }
    }

    fn send(&mut self, fader: Fader, value: u8, cx: &mut Context<Self>) {
        self.sent = Some((fader, value, cx.background_executor().now()));
        self._answer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNTIL_ANSWER).await;
            _ = this.update(cx, |_, cx| cx.notify());
        });
        let action = match fader {
            Fader::Channel(channel) => SimpleDeskAction::Set([(channel, value)].into()),
            Fader::Group(id) => SimpleDeskAction::MoveGroup(id, value),
            Fader::Playback(id) => SimpleDeskAction::MovePlayback(id, value),
        };
        self.act(action, cx);
    }

    /// Moves a fader at once, and not with the hand.
    fn set(&mut self, fader: Fader, value: u8, cx: &mut Context<Self>) {
        if !self.works(fader, cx) {
            return;
        }
        self.send(fader, value, cx);
        self.keep_in_cue(fader, value, cx);
    }

    /// Lets go of a channel, which then shows what plays.
    fn reset(&mut self, channel: DmxChannel, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.sent = None;
        self.act(SimpleDeskAction::Reset(channel), cx);
        self.change_edited_cue(|values| _ = values.remove(&channel), cx);
    }

    /// Lets go of all channels of a group.
    fn reset_group(&mut self, id: ChannelsGroupId, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.sent = None;
        let channels = self.channels_of(Fader::Group(id), cx);
        for &channel in &channels {
            self.act(SimpleDeskAction::Reset(channel), cx);
        }
        let others = |channel: &DmxChannel, _: &mut u8| !channels.contains(channel);
        self.change_edited_cue(|values| values.retain(others), cx);
    }

    fn reset_universe(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.sent = None;
        let universe = self.universe;
        self.act(SimpleDeskAction::ResetUniverse(universe), cx);
        let others = |channel: &DmxChannel, _: &mut u8| channel.universe() != u32::from(universe);
        self.change_edited_cue(|values| values.retain(others), cx);
    }

    fn hold(&mut self, fader: Fader, from: Pixels, cx: &mut Context<Self>) {
        if !self.works(fader, cx) {
            return;
        }
        let start = self.value_of(fader, cx);
        self.held = Some(Held::Fader { fader, from, start, value: start.into() });
        cx.notify();
    }

    fn drag_to(&mut self, at: Pixels, fine: bool, cx: &mut Context<Self>) {
        let Some(Held::Fader { fader, from, start, value }) = self.held else { return };
        let travel = &self.travels[usize::from(!matches!(fader, Fader::Channel(_)))];
        let new = moved(value, from - at, travel, fine);
        self.held = Some(Held::Fader { fader, from: at, start, value: new });
        if new.round() != value.round() {
            self.send(fader, new.round() as u8, cx);
        }
        cx.notify();
    }

    fn end_hold(&mut self, cx: &mut Context<Self>) {
        match self.held.take() {
            Some(Held::Fader { fader, start, value, .. }) => {
                let value = value.round() as u8;
                if value != start {
                    self.keep_in_cue(fader, value, cx);
                }
            }
            Some(Held::Flash(id)) => self.end_flash(id, cx),
            None => return,
        }
        cx.notify();
    }

    fn end_flash_key(&mut self, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.flash_key.take() {
            self.end_flash(id, cx);
        }
    }

    /// The mouse and a key can hold the same playback.
    fn end_flash(&mut self, id: CueStackId, cx: &mut Context<Self>) {
        let has_mouse = matches!(self.held, Some(Held::Flash(held)) if held == id);
        let has_key = self.flash_key.as_ref().is_some_and(|(held, _)| *held == id);
        if !has_mouse && !has_key {
            self.act(SimpleDeskAction::Flash(id, false), cx);
        }
    }

    /// Ends what is held, because its end may not be noticed.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.end_hold(cx);
        self.end_flash_key(cx);
    }

    fn step(&mut self, fader: Fader, key: &str, cx: &mut Context<Self>) -> bool {
        let now = self.value_of(fader, cx);
        let Some(value) = stepped(now, key) else { return false };
        if value != now {
            self.set(fader, value, cx);
        }
        true
    }

    fn text_of(&self, field: Field, cx: &App) -> String {
        match field {
            Field::Value(fader) => self.value_of(fader, cx).to_string(),
            Field::Cue(row, column) => {
                self.cues(cx).get(row).map_or(String::new(), |cue| column.text(cue))
            }
        }
    }

    fn begin_typing(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.take_typed(false, cx);
        let before = self.text_of(field, cx);
        self.input.update(cx, |input, cx| {
            input.set_value(before.clone(), window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.typing = Some(Typing { field, before });
        cx.notify();
    }

    /// Without Enter, only what was changed is taken. Passing by holds no channel.
    fn take_typed(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let Some(Typing { field, before }) = self.typing.take() else { return };
        let typed = self.input.read(cx).value();
        cx.notify();
        if typed.as_ref() == before && !(confirmed && matches!(field, Field::Value(_))) {
            return;
        }
        match field {
            Field::Value(fader) => {
                if let Ok(value) = typed.trim().parse::<u32>() {
                    self.set(fader, value.min(255) as u8, cx);
                }
            }
            Field::Cue(row, column) => self.type_cue(row, column, &typed, cx),
        }
    }

    /// Changes the value that is typed right now, at once as in QLC+, and the typing goes on.
    fn step_typed(&mut self, step: StepTyped, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Typing { field: Field::Value(fader), .. }) = self.typing else { return };
        let typed = self.input.read(cx).value().trim().parse::<u32>();
        let typed = typed.map_or_else(|_| self.value_of(fader, cx), |typed| typed.min(255) as u8);
        let value = step.from(typed);
        // At the end, as in QLC+, nothing is set.
        if value == typed {
            return;
        }
        self.set(fader, value, cx);
        let text = value.to_string();
        self.typing = Some(Typing { field: Field::Value(fader), before: text.clone() });
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.select_all(window, cx);
        });
    }

    /// Takes what is typed into a field right now, before something depends on it.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take_typed(false, cx);
        self.page_field.update(cx, |field, cx| field.finish(cx));
    }

    fn end_typing(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was_cue = self.typing.as_ref().is_some_and(|it| matches!(it.field, Field::Cue(..)));
        self.take_typed(confirmed, cx);
        let focus = if was_cue { &self.list } else { &self.focus };
        focus.focus(window, cx);
    }

    fn cancel_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Typing { before, .. }) = self.typing.as_mut().map(|it| &*it) {
            let before = before.clone();
            self.input.update(cx, |input, cx| input.set_value(before, window, cx));
        }
        self.end_typing(false, window, cx);
    }

    /// Goes on with the field beside the one that is typed.
    fn type_beside(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Typing { field, .. }) = self.typing else { return };
        let all = match field {
            Field::Value(Fader::Channel(_)) => self.shown_channels(),
            Field::Value(Fader::Group(_)) => {
                let groups = self.show(cx).channels_groups.iter();
                groups.map(|(id, _)| Field::Value(Fader::Group(*id))).collect()
            }
            Field::Value(Fader::Playback(_)) => {
                let all = self.playbacks(cx).filter(|id| self.has_cues(*id, cx));
                all.map(|id| Field::Value(Fader::Playback(id))).collect()
            }
            Field::Cue(..) => {
                let rows = 0..self.cues(cx).len();
                rows.flat_map(|row| Column::ALL.map(|column| Field::Cue(row, column))).collect()
            }
        };
        let place = all.iter().position(|other| *other == field);
        let next = place.and_then(|place| match forward {
            true => all.get(place + 1),
            false => all.get(place.checked_sub(1)?),
        });
        match next {
            Some(&next) => {
                self.take_typed(false, cx);
                // A time is for all that are selected, so they stay.
                if let Field::Cue(row, _) = next
                    && !self.selected.contains(&row)
                {
                    self.select_only(row, cx);
                }
                self.begin_typing(next, window, cx);
            }
            None => self.end_typing(false, window, cx),
        }
    }

    fn is_typing(&self, field: Field) -> bool {
        self.typing.as_ref().is_some_and(|typing| typing.field == field)
    }

    /// The field that somebody types in.
    fn typed_field(&self, label: SharedString, cx: &mut Context<Self>) -> Div {
        div()
            .key_context(TYPING)
            .on_action(cx.listener(|this, _: &NextField, window, cx| {
                this.type_beside(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousField, window, cx| {
                this.type_beside(false, window, cx);
            }))
            .on_action(cx.listener(|this, step: &StepTyped, window, cx| {
                this.step_typed(*step, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelField, window, cx| {
                this.cancel_typing(window, cx);
            }))
            .w_full()
            .child(Input::new(&self.input).small().px_0().aria_label(label))
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let held = &self.session.read(cx).now().simple_desk.values;
        let here =
            held.keys().filter(|channel| channel.universe() == u32::from(self.universe)).count();
        let elsewhere = held.len() - here;
        let about = match (here, elsewhere) {
            (0, 0) => None,
            (_, 0) => Some(count!(here, "{count} channel held", "{count} channels held")),
            (0, _) => Some(count!(
                elsewhere,
                "{count} channel held in other universes",
                "{count} channels held in other universes"
            )),
            _ => Some(count!(
                here,
                "{count} channel held, and {elsewhere} in other universes",
                "{count} channels held, and {elsewhere} in other universes",
                elsewhere
            )),
        };
        let pages = !self.by_fixture;
        toolbar(cx)
            .child(
                switch("desk-view", QlcIcon::Tabs, tr!("View mode"), true, self.by_fixture, cx)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.end_typing(false, window, cx);
                        this.by_fixture = !this.by_fixture;
                        cx.notify();
                    })),
            )
            .child(divider(cx))
            .when(pages, |tools| {
                tools
                    .child(
                        tool("desk-back", QlcIcon::Left, tr!("Previous page"), self.page > 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_page(this.page.saturating_sub(1), window, cx);
                            })),
                    )
                    .child(self.page_field.clone())
                    .child(
                        tool(
                            "desk-forward",
                            QlcIcon::Right,
                            tr!("Next page"),
                            self.page + 1 < PAGES,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_page(this.page + 1, window, cx);
                        })),
                    )
                    .child(divider(cx))
            })
            .child(
                tool("desk-reset", QlcIcon::Close, tr!("Reset universe"), here > 0)
                    .on_click(cx.listener(|this, _, _, cx| this.reset_universe(cx))),
            )
            .children(about.map(|about| {
                div().text_sm().truncate().text_color(colours(cx).ink_muted).child(about)
            }))
            .child(div().flex_1())
            .child(div().text_sm().text_color(colours(cx).ink_muted).child(tr!("Universe")))
            .child(
                div().id("desk-universe").test_support().w_56().child(
                    Select::new(&self.universes).small().accessibility_label(tr!("Universe")),
                ),
            )
    }

    fn follow_pointer(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                follow_mouse(
                    this,
                    window,
                    |this, event, _, cx| {
                        this.drag_to(event.position.y, event.modifiers.shift, cx);
                    },
                    |this, _, cx| this.end_hold(cx),
                );
            },
        )
        .size_0()
        .absolute()
    }
}

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_connected = self.session.read(cx).status == Status::Connected;
        let channels = match self.by_fixture {
            true => self.by_fixture(window, cx),
            false => self.page_of_channels(cx).into_any_element(),
        };
        let is_narrow = window.viewport_size().width < SIDE_BY_SIDE.to_pixels(window.rem_size());
        // The modern look has the cues beside all faders.
        let is_modern = has_inspector(window, cx);
        let stack = is_modern.then(|| {
            div()
                .flex()
                .flex_shrink_0()
                .w(STACK_WIDTH)
                .p_2()
                .child(self.draw_stack(true, cx).min_w_0())
        });
        let below = match self.tab {
            0 if is_modern => self.draw_playbacks(cx).flex_1().into_any_element(),
            0 => self.cue_stacks(is_narrow, cx).into_any_element(),
            _ => self.groups(cx).into_any_element(),
        };
        let tabs = TabBar::new("desk-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, tab: &usize, window, cx| {
                this.end_typing(false, window, cx);
                this.tab = *tab;
                cx.notify();
            }));
        let faders =
                // Up and down in windows that are too low for both halves.
                v_flex()
                    .id("desk")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    // It may not be true any more.
                    .when(!is_connected, |desk| desk.opacity(OFF))
                    .child(
                        div()
                            .flex_shrink_0()
                            .map(|it| match is_modern {
                                true => it.flex_1().min_h(rems(17.0)),
                                false => it.h(rems(17.0)),
                            })
                            .child(channels),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .flex_shrink_0()
                            .min_h(rems(if is_narrow && self.tab == 0 { 35.0 } else { 20.0 }))
                            .p_2()
                            .gap_2()
                            .border_t_1()
                            .border_color(colours(cx).line)
                            .child(h_flex().child(tabs))
                            .child(below),
                    );
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                let is_it = |(_, key): &(_, String)| *key == event.keystroke.key;
                if this.flash_key.as_ref().is_some_and(is_it) {
                    this.end_flash_key(cx);
                }
            }))
            .child(h_flex().size_full().items_stretch().gap(sizes(cx).page_gap).map(|page| {
                let desk = v_flex().child(self.tools(cx)).child(faders);
                match stack {
                    Some(stack) => page
                        .child(panel(desk.size_full(), cx).flex_1().min_w_0())
                        .child(panel(stack, cx).w(STACK_WIDTH).flex_shrink_0().spot(Spot::Cues)),
                    None => page.child(whole(desk.size_full(), cx)),
                }
            }))
            .child(Self::follow_pointer(cx))
    }
}
