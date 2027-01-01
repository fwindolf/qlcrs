//! The window with the properties of an XY pad. While a range or a position is set, the heads show on
//! stage what it means.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    ChannelGroup, FixtureId, FunctionId, FunctionKind, PadAxis, PadHead, PadPoint, PadPreset,
    PresetAction, Show, Staged, Trigger, Widget, WidgetId, WidgetKind, WidgetState, XyPad,
};
use qlcrs_language::{count, text, tr, translate};

use super::Console;
use super::button::{PROPERTIES, name_line, tab_page};
use super::editing::names;
use super::pad_picture::{Part, Picture, Spot, spot};
use crate::icons::QlcIcon;
use crate::session::{HeadLight, Session};
use crate::shared::dialog::{ask, tell};
use crate::shared::feedback::States;
use crate::shared::fixture_picker::{Head, pick_heads};
use crate::shared::form::{LABEL, group};
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::function_tree::name_of;
use crate::shared::head_light::{Lit, light};
use crate::shared::number_field::{Chosen, NumberField, Stepped};
use crate::shared::order::{Towards, shift, take};
use crate::shared::parts::{focus_ring, number, tool};
use crate::shared::position_dialog::degrees;
use crate::shared::trigger::{TriggerChanged, TriggerField};
use crate::theme::{colours, sizes};

const TABS: [&str; 3] = [text!("General"), text!("Fixtures"), text!("Presets")];
const FIXTURES: usize = 1;
const PRESETS: usize = 2;

/// How the ends of a range are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Degrees,
    Percent,
    Dmx,
}

const UNITS: [(Unit, &str); 3] = [
    (Unit::Degrees, text!("Degrees")),
    (Unit::Percent, text!("Percentage")),
    (Unit::Dmx, text!("DMX")),
];

impl Unit {
    /// What the whole way of pan and of tilt is.
    fn most(self, show: &Show, head: &PadHead) -> [u16; 2] {
        match self {
            Self::Degrees => degrees(show, head.fixture).into(),
            Self::Percent => [100; 2],
            Self::Dmx => [255; 2],
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Self::Degrees => "°",
            Self::Percent => "%",
            Self::Dmx => "",
        }
    }
}

const PAN: usize = 0;
const TILT: usize = 1;

fn axes(head: &PadHead) -> [PadAxis; 2] {
    [head.x, head.y]
}

fn axis_of(head: &mut PadHead, axis: usize) -> &mut PadAxis {
    if axis == PAN { &mut head.x } else { &mut head.y }
}

fn end_of(axis: PadAxis, is_end: bool) -> f64 {
    if is_end { axis.high } else { axis.low }
}

/// Sets an end of a range and takes the other one along, which always stays a step away.
fn set_end(axis: &mut PadAxis, is_end: bool, to: f64, step: f64) {
    if is_end {
        axis.high = to.clamp(step, 1.0);
        axis.low = axis.low.min(axis.high - step).max(0.0);
    } else {
        axis.low = to.clamp(0.0, 1.0 - step);
        axis.high = axis.high.max(axis.low + step).min(1.0);
    }
}

/// Whether an end can go there without the other one.
fn has_room(axis: PadAxis, is_end: bool, to: f64) -> bool {
    if is_end { to > axis.low } else { to < axis.high }
}

fn brief(axis: PadAxis, most: u16, unit: Unit) -> String {
    let at = |part: f64| format!("{:.0}{}", part * f64::from(most), unit.sign());
    match axis.reverse {
        false => format!("{} - {}", at(axis.low), at(axis.high)),
        true => tr!("Reversed: {from} - {to}", from = at(axis.high), to = at(axis.low)),
    }
}

/// What the mouse pulls in the picture of the range.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    /// The start or the end of each axis.
    Edge([Option<bool>; 2]),
    /// Where the heads are sent to try the range out.
    Position,
}

/// What of a part of the picture is at a place. `reach` is how far beside an edge still counts.
fn grip_at(part: &Part, at: Spot, reach: Spot) -> Grip {
    let near = |from: f64, to: f64, at: f64, reach: f64| {
        let (start, end) = ((at - from).abs(), (at - to).abs());
        (start.min(end) <= reach).then_some(end <= start)
    };
    let beside = |from: f64, to: f64, at: f64, reach: f64| at >= from - reach && at <= to + reach;
    let x = near(part.from.0, part.to.0, at.0, reach.0);
    let y = near(part.from.1, part.to.1, at.1, reach.1);
    let x = x.filter(|_| beside(part.from.1, part.to.1, at.1, reach.1));
    let y = y.filter(|_| beside(part.from.0, part.to.0, at.0, reach.0));
    if x.is_none() && y.is_none() { Grip::Position } else { Grip::Edge([x, y]) }
}

/// The name that QLC+ gives a position.
fn position_name(at: PadPoint) -> String {
    format!("X:{} - Y:{}", at.x as u32, at.y as u32)
}

/// Where a picture was drawn.
type Square = Rc<Cell<Bounds<Pixels>>>;

fn spot_at(square: &Square, at: Point<Pixels>) -> Spot {
    let square = square.get();
    let way = at - square.origin;
    let part = |way: Pixels, all: Pixels| f64::from(way / all.max(px(1.0))).clamp(0.0, 1.0);
    (part(way.x, square.size.width), part(way.y, square.size.height))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Range(Grip),
    Preset,
}

struct PadForm {
    session: Entity<Session>,
    before: XyPad,
    tab: usize,
    caption: Entity<InputState>,
    inverted: bool,
    /// Pan, tilt, their fine parts, and the width and height of the live range.
    triggers: [Entity<TriggerField>; 6],
    heads: Vec<PadHead>,
    /// What the range is about. Nothing stands for all heads.
    selected: BTreeSet<usize>,
    /// Where a range begins that Shift selects.
    anchor: Option<usize>,
    unit: Unit,
    /// The start and the end of pan and of tilt.
    ends: [[Entity<NumberField>; 2]; 2],
    _ends: Vec<Subscription>,
    /// Where on the pad the heads are sent.
    at: PadPoint,
    /// Whether the heads move on stage once something is tried out.
    moves_heads: bool,
    has_tried: bool,
    /// What lights the heads that are tried out. Nothing of it is saved.
    lit: BTreeMap<FixtureId, Lit>,
    held: Option<Held>,
    /// The heads as they were when the mouse took an edge.
    before_pull: Vec<PadHead>,
    /// The heads that the last change did not fit, because it would leave them no range.
    unfit: Vec<usize>,
    range_square: Square,
    preset_square: Square,
    presets: Vec<PadPreset>,
    /// The preset that the fields are about.
    preset: Option<usize>,
    preset_name: Entity<InputState>,
    preset_trigger: Entity<TriggerField>,
}

impl PadForm {
    fn new(
        session: Entity<Session>,
        id: WidgetId,
        widget: &Widget,
        pad: &XyPad,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, _, cx| this.move_heads(cx)).detach();
        let me = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.session.update(cx, |session, cx| session.preview(me, None, cx));
        })
        .detach();
        let mut field = |id, title, trigger: &Trigger, states| {
            let (session, trigger) = (session.clone(), trigger.clone());
            cx.new(|cx| TriggerField::new(session, id, title, trigger, states, cx))
        };
        let triggers = [
            ("pan", tr!("Pan / Horizontal Axis"), &pad.pan),
            ("tilt", tr!("Tilt / Vertical Axis"), &pad.tilt),
            ("pan-fine", tr!("Pan Fine"), &pad.pan_fine),
            ("tilt-fine", tr!("Tilt Fine"), &pad.tilt_fine),
            ("width", tr!("Width"), &pad.width),
            ("height", tr!("Height"), &pad.height),
        ]
        .map(|(id, title, trigger)| field(id, title, trigger, States::Slider));
        let preset_trigger =
            field("preset", tr!("External input"), &Trigger::default(), States::Other);
        for trigger in &triggers {
            trigger.update(cx, |field, _| field.hide_key());
        }
        cx.subscribe(&preset_trigger, |this, field, _: &TriggerChanged, cx| {
            let trigger = field.read(cx).trigger().clone();
            this.change_preset(|preset| preset.trigger = trigger, cx);
        })
        .detach();
        let preset_name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&preset_name, |this, field, event, cx| {
            if matches!(event, InputEvent::Change) {
                let name = field.read(cx).value().to_string();
                this.change_preset(|preset| preset.name = name, cx);
            }
        })
        .detach();
        let at = match session.read(cx).now().desk.get(&id) {
            Some(WidgetState::XyPad(state)) => state.position,
            _ => pad.position,
        };
        let (ends, _ends) = Self::end_fields([100; 2], window, cx);
        let mut this = Self {
            caption: cx.new(|cx| InputState::new(window, cx).default_value(&widget.caption)),
            session,
            before: pad.clone(),
            tab: 0,
            inverted: pad.inverted,
            triggers,
            heads: pad.heads.clone(),
            selected: BTreeSet::new(),
            anchor: None,
            unit: Unit::Degrees,
            ends,
            _ends,
            at,
            moves_heads: true,
            has_tried: false,
            lit: BTreeMap::new(),
            held: None,
            before_pull: Vec::new(),
            unfit: Vec::new(),
            range_square: Square::default(),
            preset_square: Square::default(),
            presets: pad.presets.clone(),
            preset: None,
            preset_name,
            preset_trigger,
        };
        this.make_ends(window, cx);
        this.show_preset((!this.presets.is_empty()).then_some(0), window, cx);
        this
    }

    fn end_fields(
        most: [u16; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ([[Entity<NumberField>; 2]; 2], Vec<Subscription>) {
        let mut subscriptions = Vec::new();
        let names = [
            [("pan-from", tr!("Pan from")), ("pan-to", tr!("Pan to"))],
            [("tilt-from", tr!("Tilt from")), ("tilt-to", tr!("Tilt to"))],
        ];
        let fields = [PAN, TILT].map(|axis| {
            [false, true].map(|is_end| {
                let (id, name) = names[axis][usize::from(is_end)];
                let range = 0..=u32::from(most[axis]);
                let field = cx.new(|cx| {
                    NumberField::new(id, name, 0, range, window, cx).aligned_to(rems(5.0))
                });
                subscriptions.push(cx.subscribe_in(
                    &field,
                    window,
                    move |this: &mut Self, _, event: &Chosen, window, cx| {
                        let to = f64::from(event.0);
                        this.change_end(axis, is_end, |_| to, window, cx);
                    },
                ));
                subscriptions.push(cx.subscribe_in(
                    &field,
                    window,
                    move |this: &mut Self, _, event: &Stepped, window, cx| {
                        let by = f64::from(event.0);
                        this.change_end(axis, is_end, |before| before + by, window, cx);
                    },
                ));
                field
            })
        });
        (fields, subscriptions)
    }

    fn show(&self, cx: &App) -> std::sync::Arc<Show> {
        self.session.read(cx).now().show.clone()
    }

    /// The places of the heads that the range is about.
    fn affected(&self) -> Vec<usize> {
        match self.selected.is_empty() {
            true => (0..self.heads.len()).collect(),
            false => self.selected.iter().copied().collect(),
        }
    }

    /// The head that the picture and the numbers show.
    fn first(&self) -> Option<&PadHead> {
        self.heads.get(*self.affected().first()?)
    }

    /// New fields, because their limits depend on the unit and the fixture.
    fn make_ends(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let most = self.first().map_or([100; 2], |head| self.unit.most(&show, head));
        (self.ends, self._ends) = Self::end_fields(most, window, cx);
        self.show_ends(window, cx);
    }

    fn show_ends(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let heads: Vec<_> = self.affected().iter().map(|&place| self.heads[place]).collect();
        for axis in [PAN, TILT] {
            for is_end in [false, true] {
                let mut numbers = heads.iter().map(|head| {
                    let most = f64::from(self.unit.most(&show, head)[axis]);
                    (end_of(axes(head)[axis], is_end) * most).round() as u32
                });
                let first = numbers.next().unwrap_or(0);
                let is_mixed = numbers.any(|other| other != first);
                self.ends[axis][usize::from(is_end)].update(cx, |field, cx| {
                    field.follow_mixed(is_mixed, window, cx);
                    if !is_mixed {
                        field.set(first, window, cx);
                    }
                });
            }
        }
        cx.notify();
    }

    /// Sets an end for all heads that the range is about, in the unit that is shown, and sends them there.
    fn change_end(
        &mut self,
        axis: usize,
        is_end: bool,
        to: impl Fn(f64) -> f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show = self.show(cx);
        let affected = self.affected();
        let ends = |head: &PadHead| (axes(head)[axis].low, axes(head)[axis].high);
        let first = affected.first().map(|&place| ends(&self.heads[place]));
        let is_mixed = affected.iter().any(|&place| Some(ends(&self.heads[place])) != first);
        self.unfit.clear();
        let mut shown = None;
        for place in affected {
            let head = &mut self.heads[place];
            let most = f64::from(self.unit.most(&show, head)[axis]);
            let own = axis_of(head, axis);
            let to = to(end_of(*own, is_end) * most) / most;
            // Only a range that is the same for all of them goes along as a whole.
            if is_mixed && !has_room(*own, is_end, to) {
                self.unfit.push(place);
                continue;
            }
            set_end(own, is_end, to, 1.0 / most);
            shown = shown.or(Some(place));
        }
        if let Some(head) = shown.map(|place| self.heads[place]) {
            self.go_to_end(&head, axis, is_end);
        }
        self.show_ends(window, cx);
        self.try_out(cx);
    }

    /// Puts the position at an end of the range, so that the heads show it.
    fn go_to_end(&mut self, head: &PadHead, axis: usize, is_end: bool) {
        let value = (end_of(axes(head)[axis], is_end) * 65535.0).round() as u16;
        let (mut pan, mut tilt) = head.aim(self.at, self.inverted);
        *(if axis == PAN { &mut pan } else { &mut tilt }) = value;
        let Some(at) = head.place_of((pan, tilt), self.inverted) else { return };
        // The other axis stays exactly where it is.
        *(if axis == PAN { &mut self.at.x } else { &mut self.at.y }) =
            if axis == PAN { at.x } else { at.y };
    }

    fn try_out(&mut self, cx: &mut Context<Self>) {
        self.has_tried = true;
        self.move_heads(cx);
        cx.notify();
    }

    /// Whether the heads are held at the position. Somebody else may have started the show.
    fn is_live(&self, cx: &App) -> bool {
        self.moves_heads && self.has_tried && !self.session.read(cx).now().live.operating
    }

    /// Sends the heads on stage to the position, or lets go of them.
    fn move_heads(&mut self, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let wanted = self.session.read(cx).head_light;
        let heads: Vec<_> = match self.tab {
            PRESETS => self.heads.clone(),
            _ => self.affected().iter().map(|&place| self.heads[place]).collect(),
        };
        let mut staged = Staged::from(show.aim(&heads, self.inverted, self.at));
        let fixtures = self.heads.iter().map(|head| head.fixture).collect::<BTreeSet<_>>();
        self.lit = light(&show, fixtures, &staged.values, wanted.has_colours);
        if wanted.is_on {
            staged.light = self.lit.iter().map(|(id, lit)| (*id, lit.values.clone())).collect();
        }
        let staged = self.is_live(cx).then_some(staged);
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, staged.as_ref(), cx));
    }

    fn select(
        &mut self,
        place: usize,
        keys: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let (true, Some(from)) = (keys.shift, self.anchor) {
            self.selected = (from.min(place)..=from.max(place)).collect();
        } else {
            self.anchor = Some(place);
            if !keys.secondary(cx) {
                self.selected = [place].into();
            } else if !self.selected.remove(&place) {
                self.selected.insert(place);
            }
        }
        self.follow_selection(window, cx);
    }

    fn follow_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unfit.clear();
        self.make_ends(window, cx);
        // The others are let go, and nothing moves only because it was selected.
        self.has_tried = false;
        self.move_heads(cx);
    }

    fn add_heads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let used: BTreeSet<_> = self.heads.iter().map(|head| (head.fixture, head.head)).collect();
        let all = show
            .fixtures
            .iter()
            .flat_map(|(&id, fixture)| (0..show.head_count(fixture)).map(move |head| (id, head)));
        let without =
            all.filter(|&(id, head)| used.contains(&(id, head)) || !show.can_aim(id, head));
        let without = without.collect();
        let this = cx.weak_entity();
        let own = window.window_handle();
        pick_heads(tr!("Add fixtures"), show, without, window, cx, move |heads, cx| {
            later(own, &this, cx, move |this, window, cx| {
                let (x, y) = (PadAxis::default(), PadAxis::default());
                let new = heads.iter().map(|&(fixture, head)| PadHead { fixture, head, x, y });
                this.heads.extend(new);
                this.follow_selection(window, cx);
            });
        });
    }

    fn remove_heads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        take(&mut self.heads, &std::mem::take(&mut self.selected));
        self.anchor = None;
        self.follow_selection(window, cx);
    }

    /// Pan goes to the right and tilt down, or up on a pad that is inverted.
    fn on_picture(&self, (pan, tilt): Spot) -> Spot {
        (pan, if self.inverted { 1.0 - tilt } else { tilt })
    }

    fn part_of(&self, head: &PadHead, has_grips: bool) -> Part {
        let (a, b) = (
            self.on_picture((head.x.low, head.y.low)),
            self.on_picture((head.x.high, head.y.high)),
        );
        Part { from: (a.0, a.1.min(b.1)), to: (b.0, a.1.max(b.1)), has_grips }
    }

    fn hold_range(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(part) = self.first().map(|head| self.part_of(head, true)) else { return };
        let reach = rems(0.625).to_pixels(window.rem_size());
        let size = self.range_square.get().size;
        let reach = |all: Pixels| f64::from(reach / all.max(px(1.0)));
        let reach = (reach(size.width), reach(size.height));
        let grip = grip_at(&part, spot_at(&self.range_square, at), reach);
        self.held = Some(Held::Range(grip));
        self.before_pull.clone_from(&self.heads);
        if grip == Grip::Position {
            self.pull(at, window, cx);
        }
    }

    fn pull(&mut self, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match self.held {
            None => {}
            Some(Held::Preset) => {
                let (x, y) = spot_at(&self.preset_square, to);
                self.place_preset(PadPoint { x: x * 256.0, y: y * 256.0 }, window, cx);
            }
            Some(Held::Range(Grip::Position)) => {
                let (pan, tilt) = self.on_picture(spot_at(&self.range_square, to));
                let value = |part: f64| (part * 65535.0).round() as u16;
                let at = self
                    .first()
                    .and_then(|head| head.place_of((value(pan), value(tilt)), self.inverted));
                if let Some(at) = at {
                    self.at = at;
                    self.try_out(cx);
                }
            }
            Some(Held::Range(Grip::Edge(edges))) => {
                let (pan, tilt) = self.on_picture(spot_at(&self.range_square, to));
                // What an earlier step took away comes back when the mouse does.
                self.heads.clone_from(&self.before_pull);
                let Some(&first) = self.first() else { return };
                let show = self.show(cx);
                let most = self.unit.most(&show, &first);
                for (axis, to) in [(PAN, pan), (TILT, tilt)] {
                    let Some(edge) = edges[axis] else { continue };
                    // On the picture, the lower edge is the start of an inverted tilt.
                    let is_end = edge != (axis == TILT && self.inverted);
                    let (own, step) = (axes(&first)[axis], 1.0 / f64::from(most[axis]));
                    // With the mouse, the other end stays.
                    let to = match is_end {
                        true => to.max(own.low + step),
                        false => to.min(own.high - step),
                    };
                    let whole = (to * f64::from(most[axis])).round();
                    self.change_end(axis, is_end, |_| whole, window, cx);
                }
            }
        }
    }

    fn change_preset(&mut self, change: impl FnOnce(&mut PadPreset), cx: &mut Context<Self>) {
        if let Some(preset) = self.preset.and_then(|place| self.presets.get_mut(place)) {
            change(preset);
            cx.notify();
        }
    }

    fn show_preset(&mut self, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.preset = place;
        let preset = place.and_then(|place| self.presets.get(place));
        let (name, trigger) =
            preset.map_or_else(Default::default, |it| (it.name.clone(), it.trigger.clone()));
        self.preset_name.update(cx, |field, cx| field.set_value(name, window, cx));
        self.preset_trigger.update(cx, |field, cx| field.set(trigger, cx));
        cx.notify();
    }

    /// Like in QLC+, the heads go to the position that is selected.
    fn select_preset(&mut self, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_preset(place, window, cx);
        if let Some(at) = self.preset_position() {
            self.at = at;
            self.try_out(cx);
        }
    }

    fn preset_position(&self) -> Option<PadPoint> {
        match self.presets.get(self.preset?)?.action {
            PresetAction::Position(at) => Some(at),
            _ => None,
        }
    }

    /// A name that is only the position goes along with it, as in QLC+.
    fn place_preset(&mut self, at: PadPoint, window: &mut Window, cx: &mut Context<Self>) {
        let mut name = None;
        self.change_preset(
            |preset| {
                let PresetAction::Position(before) = &mut preset.action else { return };
                if preset.name == position_name(*before) {
                    preset.name = position_name(at);
                    name = Some(preset.name.clone());
                }
                *before = at;
            },
            cx,
        );
        if let Some(name) = name {
            self.preset_name.update(cx, |field, cx| field.set_value(name, window, cx));
        }
        self.at = at;
        self.try_out(cx);
    }

    fn add_preset(
        &mut self,
        name: String,
        action: PresetAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.presets.push(PadPreset { name, action, trigger: Trigger::default() });
        self.select_preset(Some(self.presets.len() - 1), window, cx);
    }

    fn add_function(&mut self, is_scene: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: if is_scene { tr!("Select a scene") } else { tr!("Select an EFX") }.into(),
            several: false,
            fits: match is_scene {
                true => |kind| matches!(kind, FunctionKind::Scene(_)),
                false => |kind| matches!(kind, FunctionKind::Efx(_)),
            },
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            let Some(&id) = chosen.first() else { return };
            // The window behind may be closed by now.
            _ = this.update(cx, |this, cx| {
                let show = this.show(cx);
                let Some(function) = show.functions.get(&id) else { return };
                let action = match is_scene {
                    true => PresetAction::Scene(Some(id)),
                    false => PresetAction::Effect(Some(id)),
                };
                if is_scene && !moves_heads(&show, id) {
                    let text = tr!("The scene sets no pan or tilt, so a pad cannot move it.");
                    return tell(tr!("Scene without a position"), vec![text.into()], window, cx);
                }
                this.add_preset(name_of(id, function), action, window, cx);
            });
        });
    }

    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let own: BTreeSet<Head> = self.heads.iter().map(|head| (head.fixture, head.head)).collect();
        let all = show
            .fixtures
            .iter()
            .flat_map(|(&id, fixture)| (0..show.head_count(fixture)).map(move |head| (id, head)));
        let without = all.filter(|head| !own.contains(head)).collect();
        let this = cx.weak_entity();
        let own = window.window_handle();
        pick_heads(tr!("Add fixture group"), show, without, window, cx, move |heads, cx| {
            later(own, &this, cx, move |this, window, cx| {
                let action = PresetAction::Heads(heads);
                this.add_preset(tr!("Fixture Group").into(), action, window, cx);
            });
        });
    }

    fn remove_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.preset.filter(|place| *place < self.presets.len()) else { return };
        self.presets.remove(place);
        let last = self.presets.len().checked_sub(1);
        self.show_preset(last.map(|last| place.min(last)), window, cx);
    }

    fn move_preset(&mut self, towards: Towards, window: &mut Window, cx: &mut Context<Self>) {
        let marked = self.preset.into_iter().collect();
        if let Some(then) = shift(&mut self.presets, &marked, towards) {
            self.show_preset(then.first().copied(), window, cx);
        }
    }

    fn pad(&self, cx: &App) -> XyPad {
        let [pan, tilt, pan_fine, tilt_fine, width, height] =
            self.triggers.each_ref().map(|field| field.read(cx).trigger().clone());
        XyPad {
            heads: self.heads.clone(),
            inverted: self.inverted,
            presets: self.presets.clone(),
            pan,
            pan_fine,
            tilt,
            tilt_fine,
            width,
            height,
            ..self.before.clone()
        }
    }

    fn general(&self, cx: &Context<Self>) -> Div {
        let radio = |id: &'static str, name: &'static str, inverted: bool| {
            Radio::new(id).label(name).checked(self.inverted == inverted).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.inverted = inverted;
                    cx.notify();
                },
            ))
        };
        let way = h_flex().gap_4().child(radio("tilt-normal", tr!("Normal"), false)).child(radio(
            "tilt-inverted",
            tr!("Inverted"),
            true,
        ));
        let [pan, tilt, pan_fine, tilt_fine, width, height] = &self.triggers;
        let pairs = [[pan, tilt], [pan_fine, tilt_fine], [width, height]].map(|pair| {
            let column = |field: &Entity<TriggerField>| {
                div().flex_1().min_w(rems(22.0)).child(field.clone())
            };
            h_flex().items_start().flex_wrap().gap_4().children(pair.map(column))
        });
        v_flex().gap_3().child(group(tr!("Y-Axis slider movement")).child(way)).children(pairs)
    }

    fn range_picture(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let first = self.first();
        let others = self.affected().into_iter().skip(1).map(|place| &self.heads[place]);
        let others = others.filter(|head| first.is_none_or(|it| (it.x, it.y) != (head.x, head.y)));
        let value = |(pan, tilt): (u16, u16)| (f64::from(pan) / 65535.0, f64::from(tilt) / 65535.0);
        let place = first.map(|head| self.on_picture(value(head.aim(self.at, self.inverted))));
        let is_live = self.is_live(cx);
        let picture = Picture {
            at: place.filter(|_| !is_live),
            heads: place.filter(|_| is_live).into_iter().collect(),
            range: first.map(|head| self.part_of(head, true)),
            others: others.map(|head| self.part_of(head, false)).collect(),
            ..Picture::default()
        };
        let text = tr!("Pull an edge to change the range, or the point to try it out");
        self.square("pad-range", picture, &self.range_square, cx)
            .w(rems(18.0))
            .h(rems(12.0))
            // It would cover the numbers that change.
            .when(self.held.is_none(), |square| {
                square.tooltip(move |window, cx| Tooltip::new(text).build(window, cx))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.hold_range(event.position, window, cx);
                }),
            )
            .test_support()
    }

    fn square(
        &self,
        id: &'static str,
        picture: Picture,
        place: &Square,
        cx: &App,
    ) -> Stateful<Div> {
        let (look, place) = (colours(cx), place.clone());
        div()
            .id(id)
            .flex_shrink_0()
            .bg(look.well)
            .border_1()
            .border_color(look.edge)
            .cursor_crosshair()
            .child(picture.draw(move |area| place.set(area), cx).size_full())
    }

    fn range(&self, cx: &mut Context<Self>) -> Div {
        let show = self.show(cx);
        let title = match (self.selected.len(), self.first()) {
            (0, _) => tr!("Range of all fixtures").to_owned(),
            (1, Some(head)) => tr!("Range of {name}", name = name_of_head(&show, head)),
            (many, _) => tr!("Range of {many} fixtures", many),
        };
        let Some(first) = self.first().copied() else { return group(title) };
        let affected: Vec<_> = self.affected().iter().map(|&place| self.heads[place]).collect();
        let most = self.unit.most(&show, &first);
        let reverse = |axis: usize, id: &'static str, name: &'static str| {
            Checkbox::new(id)
                .label(tr!("Reverse"))
                .accessibility_label(name)
                .checked(affected.iter().all(|head| axes(head)[axis].reverse))
                .on_change(cx.listener(move |this, on, _, cx| {
                    for place in this.affected() {
                        axis_of(&mut this.heads[place], axis).reverse = *on;
                    }
                    this.try_out(cx);
                }))
        };
        let line = |axis: usize, reverse: Checkbox| {
            let [from, to] = self.ends[axis].clone();
            h_flex().flex_wrap().gap_3().child(from).child(to).child(reverse)
        };
        let (pan, tilt) = first.aim(self.at, self.inverted);
        let angle = |value: u16, most: u16| {
            format!("{:.0}{}", f64::from(value) / 65535.0 * f64::from(most), self.unit.sign())
        };
        let position = tr!(
            "Pan {pan}, tilt {tilt}",
            pan = angle(pan, most[PAN]),
            tilt = angle(tilt, most[TILT])
        );
        let is_mixed = affected.iter().any(|head| (head.x, head.y) != (first.x, first.y));
        let look = colours(cx);
        let label = || div().text_sm().text_color(look.ink_muted);
        let position_ink = if self.is_live(cx) { look.live_ink } else { look.ink };
        let fields = v_flex()
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(line(PAN, reverse(PAN, "pan-reverse", tr!("Reverse pan"))))
            .child(line(TILT, reverse(TILT, "tilt-reverse", tr!("Reverse tilt"))))
            .child(
                h_flex()
                    .gap_2()
                    .child(label().child(tr!("Position to try out")))
                    .child(number(position).text_sm().text_color(position_ink)),
            )
            .children(self.switches(cx))
            .when(is_mixed, |fields| {
                let text = tr!("The ranges are different. Only what you change becomes the same.");
                fields.child(label().child(text))
            })
            .when(!self.unfit.is_empty(), |fields| {
                let names = self.unfit.iter().map(|&place| name_of_head(&show, &self.heads[place]));
                let names = names.collect::<Vec<_>>().join(", ");
                let text =
                    tr!("Not changed, because nothing of the range would be left: {names}", names);
                fields.child(
                    div().id("unfit").test_support().text_sm().text_color(look.ink).child(text),
                )
            });
        let picture = self.range_picture(cx);
        group(title).child(h_flex().items_start().gap_4().child(picture).child(fields))
    }

    fn change_light(&mut self, change: impl FnOnce(&mut HeadLight), cx: &mut Context<Self>) {
        self.session.update(cx, |session, _| change(&mut session.head_light));
        self.move_heads(cx);
        cx.notify();
    }

    /// What the heads do on stage while something is tried out.
    fn switches(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wanted = self.session.read(cx).head_light;
        let moves = Checkbox::new("move-heads")
            .label(tr!("Move the heads on stage while trying out"))
            .checked(self.moves_heads)
            .on_change(cx.listener(|this, on, _, cx| {
                this.moves_heads = *on;
                this.move_heads(cx);
                cx.notify();
            }));
        let lights = Checkbox::new("light")
            .label(tr!("Light on"))
            .checked(wanted.is_on)
            .disabled(!self.moves_heads)
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.change_light(|light| light.is_on = on, cx);
            }));
        let colours = Checkbox::new("light-colours")
            .label(tr!("A colour for each"))
            .checked(wanted.has_colours)
            .disabled(!self.moves_heads)
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.change_light(|light| light.has_colours = on, cx);
            }));
        let light = h_flex().gap_4().child(lights).when(wanted.is_on, |line| line.child(colours));
        let dark = self.lit.values().filter(|lit| lit.dark.is_some()).count();
        let dark = (wanted.is_on && self.moves_heads && dark > 0).then(|| {
            let text = count!(
                self.lit.len(),
                "{dark} of {count} fixture may stay dark, because nothing says what opens the dimmer or shutter.",
                "{dark} of {count} fixtures may stay dark, because nothing says what opens the dimmer or shutter.",
                dark
            );
            div().id("light-dark").test_support().text_sm().child(text).into_any_element()
        });
        let mut all = vec![moves.into_any_element(), light.into_any_element()];
        all.extend(dark);
        all
    }

    fn fixtures(&self, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let show = self.show(cx);
        let line = || h_flex().w_full().px_2().gap_2().h(sizes(cx).row_sm).text_sm();
        let column = || div().w(rems(11.0)).flex_shrink_0().truncate();
        let titles = line()
            .text_color(look.ink_muted)
            .child(div().flex_1().child(tr!("Fixture")))
            .child(column().child(tr!("X-Axis")))
            .child(column().child(tr!("Y-Axis")));
        let choice = |id: ElementId, is_on: bool| {
            line()
                .id(id)
                .test_support()
                .tab_index(0)
                .focus_visible(|line| line.shadow(focus_ring(cx)))
                .role(Role::ListBoxOption)
                .aria_selected(is_on)
                .when(is_on, |line| line.bg(look.edit_soft))
        };
        let all = choice("all-heads".into(), self.selected.is_empty())
            .child(tr!("All fixtures"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.selected.clear();
                this.anchor = None;
                this.follow_selection(window, cx);
            }));
        let rows = self.heads.iter().enumerate().map(|(place, head)| {
            let most = self.unit.most(&show, head);
            let brief = |axis: usize| {
                column().child(number(brief(axes(head)[axis], most[axis], self.unit)))
            };
            let name = name_of_head(&show, head);
            choice(("pad-head", place).into(), self.selected.contains(&place))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(brief(PAN))
                .child(brief(TILT))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.select(place, event.modifiers(), window, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let list = v_flex()
            .id("pad-heads")
            .flex_1()
            .min_w_0()
            .border_1()
            .border_color(look.line)
            .child(titles)
            .map(|list| match self.heads.is_empty() {
                true => list.child(line().text_color(look.ink_muted).child(tr!("No fixtures"))),
                false => list.child(all).children(rows),
            });
        let any = !self.selected.is_empty();
        let tools = v_flex()
            .gap_1()
            .child(
                tool("add-heads", QlcIcon::Add, tr!("Add fixtures to the pad"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.add_heads(window, cx))),
            )
            .child(
                tool("remove-heads", QlcIcon::Remove, tr!("Remove the selected fixtures"), any)
                    .on_click(cx.listener(|this, _, window, cx| this.remove_heads(window, cx))),
            );
        let units = UNITS.iter().enumerate().map(|(place, &(unit, name))| {
            Radio::new(("unit", place)).label(translate(name)).checked(self.unit == unit).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.unit = unit;
                    this.make_ends(window, cx);
                }),
            )
        });
        let units = h_flex().gap_4().children(units);
        let range = (!self.heads.is_empty()).then(|| self.range(cx));
        v_flex()
            .gap_3()
            .children(range)
            .child(h_flex().items_start().gap_2().child(list).child(tools))
            .child(group(tr!("Range display mode")).child(units))
    }

    fn presets(&self, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let line = || h_flex().w_full().px_2().gap_2().h(sizes(cx).row_sm).text_sm();
        let rows = self.presets.iter().enumerate().map(|(place, preset)| {
            let is_on = self.preset == Some(place);
            let icon = match preset.action {
                PresetAction::Position(_) => QlcIcon::XyPad,
                PresetAction::Effect(_) => QlcIcon::Efx,
                PresetAction::Scene(_) => QlcIcon::Scene,
                PresetAction::Heads(_) => QlcIcon::Group,
            };
            line()
                .id(("preset", place))
                .test_support()
                .tab_index(0)
                .focus_visible(|line| line.shadow(focus_ring(cx)))
                .role(Role::ListBoxOption)
                .aria_selected(is_on)
                .when(is_on, |line| line.bg(look.edit_soft))
                .child(icon.image())
                .child(div().flex_1().min_w_0().truncate().child(preset.name.clone()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_preset(Some(place), window, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let list = v_flex()
            .flex_1()
            .min_w(rems(14.0))
            .border_1()
            .border_color(look.line)
            .child(line().text_color(look.ink_muted).child(tr!("Name")))
            .children(rows);
        let add = |id: &'static str, name: &'static str| Button::new(id).outline().label(name);
        let adds = h_flex()
            .flex_wrap()
            .gap_2()
            .child(add("add-position", tr!("Add position")).on_click(cx.listener(
                |this, _, window, cx| {
                    let (name, action) = (position_name(this.at), PresetAction::Position(this.at));
                    this.add_preset(name, action, window, cx);
                },
            )))
            .child(add("add-effect", tr!("Add EFX")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.add_function(false, window, cx);
                },
            )))
            .child(add("add-scene", tr!("Add scene")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.add_function(true, window, cx);
                },
            )))
            .children((!self.heads.is_empty()).then(|| {
                add("add-group", tr!("Add fixture group"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_group(window, cx)))
            }));
        let place = self.preset;
        let (any, last) = (place.is_some(), self.presets.len().checked_sub(1));
        let order = v_flex()
            .gap_1()
            .child(
                tool("remove-preset", QlcIcon::Remove, tr!("Remove the selected preset"), any)
                    .on_click(cx.listener(|this, _, window, cx| this.remove_preset(window, cx))),
            )
            .child(
                tool(
                    "preset-up",
                    QlcIcon::Up,
                    tr!("Move up"),
                    place.is_some_and(|place| place > 0),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.move_preset(Towards::Start, window, cx);
                })),
            )
            .child(
                tool("preset-down", QlcIcon::Down, tr!("Move down"), any && place != last)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.move_preset(Towards::End, window, cx);
                    })),
            );
        let name = h_flex()
            .gap_2()
            .child(
                div()
                    .w(LABEL)
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(look.ink_muted)
                    .child(tr!("Preset name")),
            )
            .child(
                div()
                    .id("preset-name")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.preset_name).aria_label(tr!("Preset name"))),
            );
        let position = self.preset_position().map(|at| {
            let picture = Picture { at: Some(spot(at)), ..Picture::default() };
            self.square("preset-position", picture, &self.preset_square, cx)
                .size(rems(13.0))
                .aria_label(tr!("Position of the preset"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.held = Some(Held::Preset);
                        this.pull(event.position, window, cx);
                    }),
                )
                .test_support()
        });
        let moves = position.is_some().then(|| self.switches(cx));
        let own = any.then(|| {
            let fields = v_flex().gap_3().child(name).child(self.preset_trigger.clone());
            fields.children(position).children(moves.into_iter().flatten())
        });
        h_flex()
            .items_start()
            .flex_wrap()
            .gap_4()
            .child(h_flex().flex_1().items_start().gap_2().child(list).child(order))
            .child(v_flex().flex_1().min_w(rems(22.0)).gap_3().child(adds).children(own))
    }

    /// Follows the pointer everywhere in the window.
    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        // The window may be closed by now.
                        _ = moving.update(cx, |this, cx| this.pull(event.position, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        _ = this.update(cx, |this, _| this.held = None);
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

/// Changes the form once the window in front of it is done. The form may be closed by then.
fn later(
    window: AnyWindowHandle,
    form: &WeakEntity<PadForm>,
    cx: &mut App,
    change: impl FnOnce(&mut PadForm, &mut Window, &mut Context<PadForm>) + 'static,
) {
    let form = form.clone();
    cx.defer(move |cx| {
        _ = window.update(cx, |_, window, cx| {
            _ = form.update(cx, |form, cx| change(form, window, cx));
        });
    });
}

/// Whether a scene has something that a pad can move.
fn moves_heads(show: &Show, id: FunctionId) -> bool {
    let Some(FunctionKind::Scene(scene)) = show.functions.get(&id).map(|it| &it.kind) else {
        return false;
    };
    scene.values.iter().any(|(id, values)| {
        let fixture = show.fixtures.get(id);
        let channels = fixture.and_then(|fixture| show.channels(fixture)).unwrap_or_default();
        values
            .keys()
            .filter_map(|&at| channels.get(usize::from(at)))
            .any(|channel| matches!(channel.group, ChannelGroup::Pan | ChannelGroup::Tilt))
    })
}

fn name_of_head(show: &Show, head: &PadHead) -> String {
    match show.fixtures.get(&head.fixture) {
        Some(fixture) if show.head_count(fixture) > 1 => {
            format!("{} [{}]", fixture.name, u32::from(head.head) + 1)
        }
        Some(fixture) => fixture.name.clone(),
        None => String::new(),
    }
}

impl Render for PadForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.tab {
            FIXTURES => self.fixtures(cx),
            PRESETS => self.presets(cx),
            _ => self.general(cx),
        };
        let tabs = TabBar::new("pad-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, _, cx| {
                this.tab = *open;
                // What was tried out belongs to the other tab.
                this.has_tried = false;
                this.move_heads(cx);
                cx.notify();
            }));
        v_flex()
            .gap_3()
            .child(self.follow_pointer(cx))
            .child(name_line(tr!("XY pad name"), &self.caption, cx))
            .child(h_flex().child(tabs))
            .child(tab_page(page, window))
    }
}

impl Console {
    pub(super) fn ask_about_pad(
        &mut self,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.clone();
        let show = session.read(cx).ahead();
        let Some(widget) = show.console.get(&id) else { return };
        let WidgetKind::XyPad(pad) = &widget.kind else { return };
        self.has_asked = true;
        let form = cx.new(|cx| PadForm::new(session, id, widget, pad, window, cx));
        let (shown, caption) = (form.clone(), form.read(cx).caption.clone());
        let this = cx.weak_entity();
        let title = tr!("XY pad properties: {names}", names = names(&show, &[id]));
        ask(title, form, tr!("OK"), PROPERTIES, window, cx, move |_, cx| {
            // A number that is still being typed counts, too.
            let ends = shown.read(cx).ends.clone();
            for field in ends.iter().flatten() {
                field.update(cx, |field, cx| field.finish(cx));
            }
            let (this, shown) = (this.clone(), shown.clone());
            // Once the form has heard of it.
            cx.defer(move |cx| {
                let form = shown.read(cx);
                let caption = form.caption.read(cx).value().to_string();
                let pad = form.pad(cx);
                let set = |widget: &mut Widget| {
                    widget.kind = WidgetKind::XyPad(pad.clone());
                    widget.caption.clone_from(&caption);
                };
                // The console may be closed by now.
                _ = this.update(cx, |this, cx| this.change_all(tr!("Properties"), &[id], set, cx));
            });
            true
        });
        caption.update(cx, |caption, cx| {
            caption.focus(window, cx);
            caption.select_all(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::PadAxis;

    use super::{Grip, Part, Unit, brief, grip_at, set_end};

    #[test]
    fn an_end_takes_the_other_one_along() {
        let set = |is_end, to| {
            let mut axis = PadAxis { low: 0.25, high: 0.5, reverse: false };
            set_end(&mut axis, is_end, to, 0.25);
            (axis.low, axis.high)
        };
        assert_eq!(set(true, 1.0), (0.25, 1.0));
        assert_eq!(set(true, 0.0), (0.0, 0.25));
        assert_eq!(set(false, 0.5), (0.5, 0.75));
        assert_eq!(set(false, 1.0), (0.75, 1.0));
    }

    #[test]
    fn edges_and_corners_can_be_pulled_and_the_rest_is_for_the_position() {
        let part = Part { from: (0.2, 0.2), to: (0.8, 0.6), has_grips: true };
        let grip = |x, y| grip_at(&part, (x, y), (0.05, 0.05));
        assert_eq!(grip(0.2, 0.4), Grip::Edge([Some(false), None]));
        assert_eq!(grip(0.82, 0.62), Grip::Edge([Some(true), Some(true)]));
        assert_eq!(grip(0.5, 0.58), Grip::Edge([None, Some(true)]));
        assert_eq!(grip(0.5, 0.4), Grip::Position);
        // In line with an edge, but far from it.
        assert_eq!(grip(0.2, 0.9), Grip::Position);
    }

    #[test]
    fn ranges_are_written_as_in_qlc() {
        let axis = PadAxis { low: 0.25, high: 0.5, reverse: true };
        assert_eq!(brief(axis, 540, Unit::Degrees), "Reversed: 270° - 135°");
        assert_eq!(brief(PadAxis::default(), 255, Unit::Dmx), "0 - 255");
    }
}
