//! The editor of an effect (EFX): which heads it moves, along which shape, and a preview.

mod grips;
mod heads;
mod modern;
mod pace;
mod preview;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, NumberInput};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::Select;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::table::{DataTable, TableState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, SelectionChange, Sizable as _, Size, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Drives, Efx, EfxFixture, FixtureId, Function, FunctionId, FunctionKind, Shape, Show, Spread,
    Staged, Tempo, Values,
};
use qlcrs_language::{count, text, tr, translate};

use self::heads::{Rows, modes_of};
use self::pace::{Pace, set_pace, write_steps};
use self::preview::{Place, Preview, Pulled};
use super::edits::change_function;
use super::form::{group, label, run_order};
use super::inspector::watch_room;
use super::speeds::{SpeedPart, SpeedSet, Speeds, SpeedsChanged, Time};
use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::{HeadLight, Session};
use crate::shared::choice::{Choices, choices, named, show};
use crate::shared::duration;
use crate::shared::fixture_picker::{Head, pick_heads};
use crate::shared::head_light::{Lit, light};
use crate::shared::name_field::{NameField, Named};
use crate::shared::order::{Towards, shift, take};
use crate::shared::parts::{empty, switch, test_switch, tool, toolbar};
use crate::shared::typed_field::TypedField;
use crate::theme::{colours, sizes};

actions!(efx_editor, [RemoveHeads, NextOffset, PreviousOffset, CancelOffset]);

const LIST: &str = "HeadList";

pub fn bindings() -> Vec<KeyBinding> {
    // The kit has keys of its own at the same places, and what comes later wins.
    let field = format!("{LIST} > DataTable > Input");
    let field = Some(field.as_str());
    let list = [
        KeyBinding::new("delete", RemoveHeads, Some(LIST)),
        KeyBinding::new("tab", NextOffset, field),
        KeyBinding::new("shift-tab", PreviousOffset, field),
        KeyBinding::new("escape", CancelOffset, field),
    ];
    list.into_iter().chain(preview::bindings()).collect()
}

/// Holding a plus button and typing are one edit, once the hand rests this long.
const REST: Duration = Duration::from_millis(250);
/// In a smaller window, all options stand in one column.
const NARROW: Rems = rems(64.0);
const MOST_DEGREES: u16 = 359;

const SHAPES: [(Shape, &str); 10] = [
    (Shape::Circle, text!("Circle")),
    (Shape::Eight, text!("Eight")),
    (Shape::Line, text!("Line")),
    (Shape::OneWayLine, text!("Line 2")),
    (Shape::Diamond, text!("Diamond")),
    (Shape::Square, text!("Square")),
    (Shape::SquareChoppy, text!("Square Choppy")),
    (Shape::SquareJump, text!("Square True")),
    (Shape::Leaf, text!("Leaf")),
    (Shape::Lissajous, text!("Lissajous")),
];
const SPREADS: [(Spread, &str); 3] = [
    (Spread::Parallel, text!("Parallel")),
    (Spread::Serial, text!("Serial")),
    (Spread::Asymmetric, text!("Asymmetric")),
];

struct Parameter {
    name: &'static str,
    most: u16,
    only_lissajous: bool,
    of: fn(&Efx) -> u16,
    put: fn(&mut Efx, u16),
}

const fn parameter(
    name: &'static str,
    most: u16,
    of: fn(&Efx) -> u16,
    put: fn(&mut Efx, u16),
) -> Parameter {
    Parameter { name, most, only_lissajous: false, of, put }
}

const fn lissajous(parameter: Parameter) -> Parameter {
    Parameter { only_lissajous: true, ..parameter }
}

/// With the limits that QLC+ keeps to. Its fields take a phase of 360, but it becomes 359.
const PARAMETERS: [Parameter; 10] = [
    parameter(text!("Width"), 127, |efx| efx.width.into(), |efx, new| efx.width = new as u8),
    parameter(text!("Height"), 127, |efx| efx.height.into(), |efx, new| efx.height = new as u8),
    parameter(
        text!("X offset"),
        255,
        |efx| efx.x.offset.into(),
        |efx, new| efx.x.offset = new as u8,
    ),
    parameter(
        text!("Y offset"),
        255,
        |efx| efx.y.offset.into(),
        |efx, new| efx.y.offset = new as u8,
    ),
    parameter(text!("Rotation"), MOST_DEGREES, |efx| efx.rotation, |efx, new| efx.rotation = new),
    parameter(
        text!("Start Offset"),
        MOST_DEGREES,
        |efx| efx.start_offset,
        |efx, new| {
            efx.start_offset = new;
        },
    ),
    lissajous(parameter(
        text!("X frequency"),
        32,
        |efx| efx.x.frequency.into(),
        |efx, new| {
            efx.x.frequency = new as u8;
        },
    )),
    lissajous(parameter(
        text!("Y frequency"),
        32,
        |efx| efx.y.frequency.into(),
        |efx, new| {
            efx.y.frequency = new as u8;
        },
    )),
    lissajous(parameter(
        text!("X phase"),
        MOST_DEGREES,
        |efx| efx.x.phase,
        |efx, new| efx.x.phase = new,
    )),
    lissajous(parameter(
        text!("Y phase"),
        MOST_DEGREES,
        |efx| efx.y.phase,
        |efx, new| efx.y.phase = new,
    )),
];

#[derive(Clone, Copy, Default, PartialEq)]
enum View {
    #[default]
    General,
    Movement,
}

/// What each editor looked like when it was closed, as QLC+ remembers it. The first number is
/// [`Session::opened`], because another project has other functions.
#[derive(Default)]
struct Looks {
    editors: BTreeMap<(u64, FunctionId), Look>,
    /// For all effects.
    lets_pace_change: bool,
}

#[derive(Clone, Copy, Default)]
struct Look {
    view: View,
    shows_speeds: bool,
}

impl Global for Looks {}

/// The offset that is being typed.
struct Typing {
    row: usize,
    /// The heads before anything was typed.
    before: Vec<EfxFixture>,
    /// The heads with what was typed so far. If they are others, somebody else changed them.
    now: Vec<EfxFixture>,
}

pub struct EfxEditor {
    session: Entity<Session>,
    id: FunctionId,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    speeds: Entity<Speeds>,
    look: Look,
    /// The modern look has the heads, the shape and the options in sight together.
    has_inspector: bool,
    /// Beside something else, it has no room for an inspector of its own.
    stands_beside: bool,
    preview: Entity<Preview>,
    /// The page is the one in front.
    is_shown: bool,
    /// What the fields and the list show.
    show: Arc<Show>,
    function: Option<Function>,
    shape: Entity<Choices<Shape>>,
    /// In the order of [`PARAMETERS`].
    parameters: Vec<Entity<InputState>>,
    hold: TypedField,
    /// In DMX steps per second.
    steps: TypedField,
    /// `None` if the effect has none. See [`Pace::of`].
    pace: Option<Pace>,
    heads: Entity<TableState<Rows>>,
    /// The field for the offset of a single head.
    offset: Entity<InputState>,
    /// The light of the heads while somebody aims them.
    lit: BTreeMap<FixtureId, Lit>,
    typing: Option<Typing>,
    /// Makes an edit of what was typed.
    resting: Option<Task<()>>,
    _fields: Vec<Subscription>,
}

impl EfxEditor {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        is_shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            NameField::new(session.clone(), Named::Function(id), tr!("EFX name"), window, cx)
        });
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let speeds = cx.new(|cx| Speeds::new(window, cx));
        let (shape, on_shape) =
            choices(named(&SHAPES), window, cx, |this: &mut Self, shape, _, cx| {
                this.change(tr!("Change the pattern"), cx, |efx| efx.shape = shape);
            });
        let mut number = |most: u16, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).min(0.0).max(f64::from(most)).step(1.0))
        };
        let parameters: Vec<_> =
            PARAMETERS.iter().map(|parameter| number(parameter.most, cx)).collect();
        let offset = number(MOST_DEGREES, cx);
        // The kit would correct a pace above a limit, which then looks typed.
        let steps = cx.new(|cx| InputState::new(window, cx).min(0.0).step(1.0));
        let hold = cx.new(|cx| InputState::new(window, cx));
        let preview = cx.new(Preview::new);
        let rows = Rows::new(cx.weak_entity(), offset.clone(), window.rem_size());
        let heads = cx.new(|cx| {
            let state = TableState::new(rows, window, cx).multiple(true);
            state.col_movable(false).col_selectable(false).sortable(false)
        });

        let selection = heads.read(cx).selection_events().clone();
        let mut fields = vec![
            on_shape,
            cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe(&speeds, |this, _, _: &SpeedsChanged, cx| this.take_speeds(cx)),
            cx.subscribe_in(&preview, window, |this, _, pulled, window, cx| match pulled {
                Pulled::Shape(efx) => this.pull(efx, window, cx),
                Pulled::Done => this.take_typed(cx),
                Pulled::Cancelled => {
                    this.show_parameters(window, cx);
                    this.play(cx);
                    this.show_pace(window, cx);
                }
                Pulled::Aim(place) => this.aim(*place, cx),
                Pulled::EndAim => this.end_aim(cx),
            }),
            cx.subscribe_in(&steps, window, |this, field, event, window, cx| match event {
                InputEvent::Focus => field.update(cx, |field, cx| field.select_all(window, cx)),
                InputEvent::Change => this.rest(cx),
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    this.take_typed(cx);
                    this.show_pace(window, cx);
                }
            }),
            cx.subscribe_in(&hold, window, |this, _, event, window, cx| {
                // Half a time is none.
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.take_hold(cx);
                    this.show_pace(window, cx);
                }
            }),
            cx.subscribe(&selection, |_, _, _: &SelectionChange, cx| cx.notify()),
            cx.subscribe_in(&offset, window, |this, field, event, window, cx| match event {
                InputEvent::Change => this.rest(cx),
                // It may stand in the next row already.
                InputEvent::Blur if field.focus_handle(cx).is_focused(window) => {}
                InputEvent::Blur => this.end_offset(cx),
                InputEvent::PressEnter { .. } => this.leave_offset(window, cx),
                _ => {}
            }),
        ];
        fields.extend(watch_room(window, cx, |this, window, cx| this.arrange(window, cx)));
        fields.extend(parameters.iter().map(|field| {
            cx.subscribe_in(field, window, |this, field, event, window, cx| match event {
                // What is typed replaces the number, as in QLC+.
                InputEvent::Focus => field.update(cx, |field, cx| field.select_all(window, cx)),
                InputEvent::Change => {
                    this.play(cx);
                    this.show_pace(window, cx);
                    this.rest(cx);
                }
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    this.take_typed(cx);
                    this.show_parameters(window, cx);
                }
            })
        }));
        let key = (session.read(cx).opened, id);
        let look = cx.default_global::<Looks>().editors.get(&key).copied().unwrap_or_default();
        let mut this = Self {
            session,
            id,
            name,
            tester,
            speeds,
            look,
            has_inspector: false,
            stands_beside: false,
            preview,
            is_shown,
            show: Arc::default(),
            function: None,
            shape,
            parameters,
            hold: TypedField::new(hold),
            steps: TypedField::new(steps),
            pace: None,
            heads,
            offset,
            lit: BTreeMap::new(),
            typing: None,
            resting: None,
            _fields: fields,
        };
        cx.on_release({
            let me = cx.entity_id();
            move |this, cx| {
                this.session.update(cx, |session, cx| session.preview(me, None, cx));
            }
        })
        .detach();
        this.arrange(window, cx);
        this.follow(window, cx);
        this
    }

    fn keep_look(&self, cx: &mut Context<Self>) {
        let key = (self.session.read(cx).opened, self.id);
        cx.default_global::<Looks>().editors.insert(key, self.look);
        cx.notify();
    }

    fn efx(&self) -> Option<&Efx> {
        efx_of(self.function.as_ref()?)
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.function.clone();
        self.follow_heads(cx);
        // Its field is gone, but the keys still have to arrive somewhere.
        if self.typing.is_none() && self.offset.focus_handle(cx).is_focused(window) {
            self.focus_list(window, cx);
        }
        // A lost engine ends it, too.
        let session = self.session.read(cx);
        if session.now().live.operating || !session.is_previewing_for(cx.entity_id()) {
            self.end_aim(cx);
        }
        cx.notify();
        if before == self.function {
            return;
        }
        let Some(function) = self.function.clone() else { return };
        let Some(efx) = efx_of(&function) else { return };
        show(&self.shape, &efx.shape, window, cx);
        let before = before.as_ref().and_then(efx_of);
        for (parameter, field) in PARAMETERS.iter().zip(&self.parameters) {
            let new = (parameter.of)(efx);
            // Another one may be typed at the moment.
            if before.is_none_or(|before| (parameter.of)(before) != new) {
                show_number(field, new, window, cx);
            }
        }
        self.speeds.update(cx, |speeds, cx| {
            speeds.show(|part| Time::Is(part.of(function.speed)), function.tempo, window, cx);
        });
        self.pace = Pace::of(&function, self.pace.as_ref());
        self.show_pace(window, cx);
        self.play(cx);
    }

    /// Brings the list up to date, so that rows can be selected right after an edit.
    fn follow_heads(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let show = session.now().show.clone();
        let function = session.draft(self.id).cloned();
        let of = |function: &Option<Function>| {
            function.as_ref().and_then(efx_of).map(|efx| efx.fixtures.clone()).unwrap_or_default()
        };
        let (before, entries) = (of(&self.function), of(&function));
        if !Arc::ptr_eq(&show, &self.show) || before != entries {
            // What is typed belongs to a place that may hold another head now.
            let is_other = self.typing.as_ref().is_some_and(|typing| typing.now != entries);
            if is_other {
                self.typing = None;
            }
            self.heads.update(cx, |heads, cx| {
                let rows = heads.delegate_mut();
                if is_other {
                    rows.typing = None;
                }
                rows.show(&show, &entries);
                heads.refresh(cx);
            });
        }
        (self.show, self.function) = (show, function);
    }

    fn selected(&self, cx: &App) -> BTreeSet<usize> {
        self.heads.read(cx).selected_rows(cx).into_iter().collect()
    }

    fn select(&mut self, rows: BTreeSet<usize>, cx: &mut Context<Self>) {
        self.heads.update(cx, |heads, cx| {
            let last = rows.last().copied();
            heads.set_selected_rows(rows, cx);
            if let Some(last) = last {
                heads.scroll_to_row(last, cx);
            }
        });
    }

    /// The preview only moves while somebody sees it. It shows what is being typed at once.
    fn play(&self, cx: &mut Context<Self>) {
        let has_shape = self.has_inspector || self.look.view == View::Movement;
        let is_seen = self.is_shown && has_shape;
        let Some((function, _)) = self.typed(cx).filter(|_| is_seen) else {
            self.end_aim(cx);
            return self.preview.update(cx, |preview, _| preview.stop());
        };
        let Some(efx) = efx_of(&function).cloned() else { return };
        self.preview.update(cx, |preview, cx| preview.play(efx, function.speed, cx));
    }

    pub fn show_on_page(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        self.play(cx);
    }

    fn edit(&mut self, what: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Function)) {
        let label = |name: &str| tr!("{what} of {name}", what, name);
        change_function(&self.session, self.id, cx, label, change);
    }

    fn change(&mut self, what: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Efx)) {
        let mut pace = self.kept_pace(cx);
        self.edit(what, cx, |function| {
            // It may be newer than what the fields show.
            pace = pace.as_ref().and_then(|pace| Pace::of(function, Some(pace)));
            if let FunctionKind::Efx(efx) = &mut function.kind {
                change(efx);
            }
            if let Some(pace) = &mut pace {
                *pace = pace.keep(function);
            }
        });
        if pace.is_some() {
            self.pace = pace;
        }
    }

    /// The pace that a change of the shape must not change.
    fn kept_pace(&self, cx: &App) -> Option<Pace> {
        let lets_change = cx.try_global::<Looks>().is_some_and(|looks| looks.lets_pace_change);
        self.pace.clone().filter(|_| !lets_change)
    }

    /// The effect with the parameters that stand in the fields, and its pace.
    fn typed(&self, cx: &App) -> Option<(Function, Option<Pace>)> {
        let mut function = self.session.read(cx).draft(self.id)?.clone();
        let mut pace = Pace::of(&function, self.pace.as_ref());
        if let FunctionKind::Efx(efx) = &mut function.kind {
            self.put_typed(efx, cx);
        }
        if self.kept_pace(cx).is_some() {
            pace = pace.map(|pace| pace.keep(&mut function));
        }
        let pace = Pace::of(&function, pace.as_ref());
        Some((function, pace))
    }

    fn show_pace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((function, pace)) = self.typed(cx) else { return };
        let hold = duration::write_in(function.tempo, SpeedPart::Hold.of(function.speed));
        self.hold.show(hold, window, cx);
        let steps = pace.map_or(String::new(), |pace| write_steps(pace.steps));
        self.steps.show(steps, window, cx);
    }

    fn take_hold(&mut self, cx: &mut Context<Self>) {
        let Some(typed) = self.hold.take(cx) else { return };
        let Some(function) = self.session.read(cx).draft(self.id) else { return };
        let Some(hold) = duration::read_in(function.tempo, &typed) else { return };
        self.edit(tr!("Change the speed"), cx, |function| {
            function.speed = SpeedPart::Hold.put(hold, function.speed);
        });
    }

    fn take_steps(&mut self, cx: &mut Context<Self>) {
        let Some(typed) = self.steps.take(cx) else { return };
        let Some(typed) = typed.trim().parse().ok().filter(|typed| *typed > 0.0) else { return };
        self.edit(tr!("Change the speed"), cx, |function| set_pace(function, typed));
    }

    /// The fields follow the mouse, and the edit comes with the release.
    fn pull(&mut self, efx: &Efx, window: &mut Window, cx: &mut Context<Self>) {
        for (parameter, field) in PARAMETERS.iter().zip(&self.parameters) {
            show_number(field, (parameter.of)(efx), window, cx);
        }
        self.play(cx);
        self.show_pace(window, cx);
    }

    fn can_aim(&self, cx: &App) -> bool {
        let middle = (127.0, 127.0);
        let can_move = self.efx().is_some_and(|efx| !aimed(&self.show, efx, middle).is_empty());
        can_move && !self.session.read(cx).now().live.operating
    }

    /// Points all heads of the effect to a place on stage, until somebody ends it.
    fn aim(&mut self, place: Place, cx: &mut Context<Self>) {
        let (show, efx) = (self.show.clone(), self.efx().cloned());
        let values = efx.map(|efx| aimed(&show, &efx, place)).unwrap_or_default();
        if values.is_empty() || self.session.read(cx).now().live.operating {
            return;
        }
        let wanted = self.session.read(cx).head_light;
        let mut staged = Staged::from(values);
        if wanted.is_on {
            let fixtures: BTreeSet<_> = staged.values.keys().copied().collect();
            self.lit = light(&show, fixtures, &staged.values, wanted.has_colours);
            staged.light = self.lit.iter().map(|(id, lit)| (*id, lit.values.clone())).collect();
        } else {
            self.lit.clear();
        }
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, Some(&staged), cx));
        if !self.session.read(cx).is_previewing_for(me) {
            return;
        }
        self.preview.update(cx, |preview, cx| {
            preview.aim = Some(place);
            cx.notify();
        });
        cx.notify();
    }

    fn end_aim(&self, cx: &mut Context<Self>) {
        if self.preview.read(cx).aim.is_none() {
            return;
        }
        let me = cx.entity_id();
        self.session.update(cx, |session, cx| session.preview(me, None, cx));
        self.preview.update(cx, |preview, cx| {
            preview.aim = None;
            cx.notify();
        });
        cx.notify();
    }

    /// The rows that a control in this row changes: all selected ones, if it is one of them.
    fn together(&self, row: usize, cx: &App) -> BTreeSet<usize> {
        let selected = self.selected(cx);
        if selected.contains(&row) { selected } else { [row].into() }
    }

    fn change_head(
        &mut self,
        row: usize,
        what: &str,
        cx: &mut Context<Self>,
        change: impl Fn(&mut EfxFixture),
    ) {
        self.end_offset(cx);
        let rows = self.together(row, cx);
        self.change(what, cx, |efx| {
            for row in rows {
                if let Some(entry) = efx.fixtures.get_mut(row) {
                    change(entry);
                }
            }
        });
    }

    fn change_mode(&mut self, row: usize, mode: Drives, cx: &mut Context<Self>) {
        let show = self.show.clone();
        self.change_head(row, tr!("Change the mode"), cx, |entry| {
            if modes_of(&show, entry.fixture, entry.head).contains(&mode) {
                entry.drives = mode;
            }
        });
    }

    /// Changes the list and selects these places in it.
    fn change_heads(
        &mut self,
        what: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<EfxFixture>, &BTreeSet<usize>) -> Option<BTreeSet<usize>>,
    ) {
        self.end_offset(cx);
        let marked = self.selected(cx);
        let mut then = None;
        self.change(what, cx, |efx| then = change(&mut efx.fixtures, &marked));
        if let Some(then) = then {
            self.follow_heads(cx);
            self.select(then, cx);
            self.play(cx);
        }
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.show.clone();
        let heads = show
            .fixtures
            .iter()
            .flat_map(|(&id, fixture)| (0..show.head_count(fixture)).map(move |head| (id, head)));
        // The same head may be in it several times, such as for its position and its dimmer.
        let without = heads.filter(|&(id, head)| modes_of(&show, id, head).is_empty()).collect();
        let this = cx.weak_entity();
        pick_heads(tr!("Add fixtures"), show, without, window, cx, move |heads, cx| {
            // The editor may be closed by now.
            _ = this.update(cx, |this, cx| this.add(&heads, cx));
        });
    }

    fn add(&mut self, heads: &[Head], cx: &mut Context<Self>) {
        let entry = |&(fixture, head): &Head| {
            let drives = modes_of(&self.show, fixture, head).first().copied().unwrap_or_default();
            EfxFixture { fixture, head, drives, backward: false, start_offset: 0 }
        };
        let new: Vec<_> = heads.iter().map(entry).collect();
        self.change_heads(tr!("Add heads"), cx, |entries, _| Some(insert(entries, new)));
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        self.change_heads(tr!("Remove heads"), cx, |entries, marked| {
            (!take(entries, marked).is_empty()).then(BTreeSet::new)
        });
    }

    fn shift(&mut self, towards: Towards, cx: &mut Context<Self>) {
        self.change_heads(tr!("Change the order"), cx, |entries, marked| {
            shift(entries, marked, towards)
        });
    }

    fn type_offset(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_offset(cx);
        self.follow_heads(cx);
        let Some(efx) = self.efx() else { return };
        let Some(offset) = efx.fixtures.get(row).map(|entry| entry.start_offset) else { return };
        let (before, now) = (efx.fixtures.clone(), efx.fixtures.clone());
        self.typing = Some(Typing { row, before, now });
        show_number(&self.offset, offset, window, cx);
        self.offset.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        self.set_typing(Some(row), cx);
        self.heads.update(cx, |heads, cx| heads.scroll_to_row(row, cx));
    }

    fn end_offset(&mut self, cx: &mut Context<Self>) {
        self.take_typed(cx);
        self.typing = None;
        self.set_typing(None, cx);
    }

    fn focus_list(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.heads.focus_handle(cx), cx);
    }

    fn leave_offset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_offset(cx);
        self.focus_list(window, cx);
    }

    fn type_beside(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &self.typing else { return };
        match typing.row.checked_add_signed(step).filter(|&row| row < typing.now.len()) {
            Some(row) => self.type_offset(row, window, cx),
            None => self.leave_offset(window, cx),
        }
    }

    fn cancel_offset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Typing { before, now, .. }) = self.typing.take()
            && before != now
        {
            self.change(tr!("Change a start offset"), cx, |efx| efx.fixtures = before);
        }
        self.leave_offset(window, cx);
    }

    fn set_typing(&self, row: Option<usize>, cx: &mut Context<Self>) {
        self.heads.update(cx, |heads, cx| {
            heads.delegate_mut().typing = row;
            cx.notify();
        });
    }

    fn rest(&mut self, cx: &mut Context<Self>) {
        self.resting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| this.take_typed(cx));
        }));
    }

    /// Puts in what the fields hold and the effect did not have when they were filled.
    fn put_typed(&self, efx: &mut Efx, cx: &App) {
        let Some(shown) = self.efx() else { return };
        for (parameter, field) in PARAMETERS.iter().zip(&self.parameters) {
            let typed = number_in(field, parameter.most, cx);
            if let Some(typed) = typed.filter(|&typed| typed != (parameter.of)(shown)) {
                (parameter.put)(efx, typed);
            }
        }
        let Some(Typing { row, now, .. }) = &self.typing else { return };
        let typed = number_in(&self.offset, MOST_DEGREES, cx);
        let shown = now.get(*row).map(|entry| entry.start_offset);
        if let Some(typed) = typed.filter(|&typed| Some(typed) != shown)
            && let Some(entry) = efx.fixtures.get_mut(*row)
        {
            entry.start_offset = typed;
        }
    }

    fn take_typed(&mut self, cx: &mut Context<Self>) {
        self.resting = None;
        let draft = self.session.read(cx).draft(self.id);
        let Some(before) = draft.and_then(efx_of).cloned() else { return };
        // Somebody else changed the heads, and the list does not show it yet.
        if self.typing.as_ref().is_some_and(|typing| typing.now != before.fixtures) {
            self.typing = None;
            self.set_typing(None, cx);
        }
        let mut typed = before.clone();
        self.put_typed(&mut typed, cx);
        if typed != before {
            self.take_parameters(&before, typed, cx);
        }
        self.take_steps(cx);
    }

    fn take_parameters(&mut self, before: &Efx, typed: Efx, cx: &mut Context<Self>) {
        let what = if typed.fixtures == before.fixtures {
            tr!("Change the parameters")
        } else {
            tr!("Change a start offset")
        };
        if let Some(typing) = &mut self.typing {
            typing.now = typed.fixtures.clone();
        }
        self.change(what, cx, |efx| *efx = typed);
    }

    /// What is no number goes away.
    fn show_parameters(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(efx) = self.session.read(cx).draft(self.id).and_then(efx_of).cloned() else {
            return;
        };
        for (parameter, field) in PARAMETERS.iter().zip(&self.parameters) {
            show_number(field, (parameter.of)(&efx), window, cx);
        }
    }

    fn take_speeds(&mut self, cx: &mut Context<Self>) {
        for SpeedSet(part, time) in self.speeds.update(cx, |speeds, cx| speeds.typed(cx)) {
            self.edit(tr!("Change the speed"), cx, |function| {
                function.speed = part.put(time, function.speed);
            });
        }
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.end_offset(cx);
        self.take_hold(cx);
        self.take_speeds(cx);
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    /// The preview starts with the test, so that both show the same.
    fn test(&mut self, runs: bool, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.tester.update(cx, |tester, cx| if runs { tester.stop(cx) } else { tester.start(cx) });
        if !runs {
            self.end_aim(cx);
            self.preview.update(cx, |preview, _| preview.stop());
            self.play(cx);
        }
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let runs = self.tester.read(cx).is_running(cx);
        let can_test = !self.session.read(cx).now().live.operating;
        let views = [View::General, View::Movement];
        toolbar(cx)
            .child(
                switch(
                    "speeds",
                    QlcIcon::Speed,
                    tr!("Speed dial"),
                    true,
                    self.look.shows_speeds,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.look.shows_speeds = !this.look.shows_speeds;
                    this.keep_look(cx);
                })),
            )
            .child(
                test_switch(can_test, runs, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.test(runs, cx))),
            )
            .child(
                TabBar::new("efx-views")
                    .segmented()
                    .ml_2()
                    .selected_index(usize::from(self.look.view == View::Movement))
                    .children([tr!("General"), tr!("Movement")])
                    .on_click(cx.listener(move |this, index: &usize, _, cx| {
                        this.end_offset(cx);
                        this.look.view = views[*index];
                        this.play(cx);
                        this.keep_look(cx);
                    })),
            )
    }

    fn head_list(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let selected = self.selected(cx);
        let entries = self.efx().map_or(0, |efx| efx.fixtures.len());
        let any = !selected.is_empty();
        let up = any && !selected.contains(&0);
        let down = any && !selected.contains(&entries.saturating_sub(1));
        let row = sizes(cx).row.to_pixels(window.rem_size());
        let list = match entries {
            0 => empty(tr!("No fixtures"), None, cx)
                .size_full()
                .child(
                    Button::new("add-first-heads")
                        .primary()
                        .label(tr!("Add fixtures"))
                        .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
                )
                .into_any_element(),
            _ => DataTable::new(&self.heads)
                .bordered(false)
                .with_size(Size::Size(row))
                .accessibility_label(tr!("Fixtures of the effect"))
                .into_any_element(),
        };
        let side = v_flex()
            .flex_shrink_0()
            .p_1()
            .gap_1()
            .border_l_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .child(
                tool("add-heads", QlcIcon::Add, tr!("Add fixtures"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
            )
            .child(
                tool("remove-heads", QlcIcon::Remove, tr!("Remove"), any)
                    .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
            )
            .child(
                tool("head-up", QlcIcon::Up, tr!("Move up"), up)
                    .on_click(cx.listener(|this, _, _, cx| this.shift(Towards::Start, cx))),
            )
            .child(
                tool("head-down", QlcIcon::Down, tr!("Move down"), down)
                    .on_click(cx.listener(|this, _, _, cx| this.shift(Towards::End, cx))),
            );
        let list = div()
            .key_context(LIST)
            .on_action(cx.listener(|this, _: &RemoveHeads, _, cx| this.remove(cx)))
            .on_action(cx.listener(|this, _: &NextOffset, window, cx| {
                this.type_beside(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousOffset, window, cx| {
                this.type_beside(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelOffset, window, cx| {
                this.cancel_offset(window, cx);
            }))
            .flex_1()
            .min_w_0()
            .child(list);
        h_flex().items_stretch().child(list).child(side)
    }

    fn spread(&self) -> Option<usize> {
        let spread = self.efx()?.spread;
        SPREADS.iter().position(|(entry, _)| *entry == spread)
    }

    fn change_spread(&mut self, index: usize, cx: &mut Context<Self>) {
        let spread = SPREADS[index].0;
        self.change(tr!("Change the fixture order"), cx, |efx| efx.spread = spread);
    }

    fn general(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        v_flex().child(self.head_list(window, cx).flex_1().min_h_0()).child(
            group(tr!("Fixture order"))
                .flex_shrink_0()
                .p_3()
                .border_t_1()
                .border_color(colours(cx).line)
                .child(
                    RadioGroup::horizontal("fixture-order")
                        .children(SPREADS.map(|(_, name)| Radio::new(name).label(translate(name))))
                        .selected_index(self.spread())
                        .on_change(cx.listener(|this, index: &usize, _, cx| {
                            this.change_spread(*index, cx);
                        })),
                ),
        )
    }

    /// X and Y stand side by side.
    fn pairs(&self, cx: &App) -> Vec<Div> {
        let is_lissajous = self.efx().is_some_and(|efx| efx.shape == Shape::Lissajous);
        let parameter = |(parameter, field): (&Parameter, &Entity<InputState>)| {
            let field = NumberInput::new(field)
                .accessibility_label(translate(parameter.name))
                .when(parameter.most == MOST_DEGREES, |field| field.suffix("°"));
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(label(translate(parameter.name), cx))
                .child(div().id(parameter.name).test_support().child(field))
        };
        let parameters = PARAMETERS.iter().zip(&self.parameters);
        let parameters: Vec<_> = parameters
            .filter(|(parameter, _)| is_lissajous || !parameter.only_lissajous)
            .map(parameter)
            .collect();
        let mut parameters = parameters.into_iter();
        let pairs = std::iter::from_fn(|| {
            Some(h_flex().gap_3().child(parameters.next()?).children(parameters.next()))
        });
        pairs.collect()
    }

    /// Whether it moves around the position of the heads, and what the preview shows behind it.
    fn checks(&self, cx: &mut Context<Self>) -> [Checkbox; 2] {
        let has_colours = self.preview.read(cx).has_colours;
        [
            Checkbox::new("relative")
                .label(tr!("Relative"))
                .checked(self.efx().is_some_and(|efx| efx.relative))
                .on_click(cx.listener(|this, relative: &bool, _, cx| {
                    let relative = *relative;
                    this.change(tr!("Change relative"), cx, |efx| {
                        efx.relative = relative;
                    });
                })),
            Checkbox::new("color-background")
                .label(tr!("Color Background"))
                .checked(has_colours)
                .on_click(cx.listener(|this, has_colours: &bool, _, cx| {
                    let has_colours = *has_colours;
                    this.preview.update(cx, |preview, cx| {
                        preview.has_colours = has_colours;
                        cx.notify();
                    });
                    cx.notify();
                })),
        ]
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        v_flex()
            .flex_shrink_0()
            .gap_4()
            .child(
                group(tr!("Pattern")).child(
                    div()
                        .id("pattern")
                        .test_support()
                        .child(Select::new(&self.shape).accessibility_label(tr!("Pattern"))),
                ),
            )
            .child(self.speed(cx))
            .child(
                group(tr!("Parameters"))
                    .children(self.pairs(cx))
                    .child(h_flex().gap_4().children(self.checks(cx))),
            )
    }

    fn steps_field(&self) -> NumberInput {
        NumberInput::new(&self.steps.input)
            .accessibility_label(tr!("DMX steps per s"))
            .disabled(self.pace.is_none())
    }

    fn keep_pace(&self, cx: &mut Context<Self>) -> Checkbox {
        let keeps = !cx.default_global::<Looks>().lets_pace_change;
        let counts_time = self.function.as_ref().is_some_and(|it| it.tempo == Tempo::Time);
        Checkbox::new("keep-pace")
            .label(tr!("Same speed for every shape"))
            .checked(keeps && counts_time)
            .disabled(!counts_time)
            .on_click(cx.listener(|_, keeps: &bool, _, cx| {
                cx.default_global::<Looks>().lets_pace_change = !*keeps;
                cx.notify();
            }))
    }

    fn speed(&self, cx: &mut Context<Self>) -> Div {
        let hold = Input::new(&self.hold.input).aria_label(tr!("Hold"));
        let field = |name: &'static str, field: AnyElement| {
            let field = div().id(name).test_support().child(field);
            v_flex().flex_1().min_w_0().gap_1().child(label(name, cx)).child(field)
        };
        group(tr!("Speed"))
            .child(
                h_flex()
                    .gap_3()
                    .child(field(tr!("Hold"), hold.into_any_element()))
                    .child(field(tr!("DMX steps per s"), self.steps_field().into_any_element())),
            )
            .child(self.keep_pace(cx))
    }

    fn change_light(&mut self, change: impl FnOnce(&mut HeadLight), cx: &mut Context<Self>) {
        self.session.update(cx, |session, _| change(&mut session.head_light));
        if let Some(place) = self.preview.read(cx).aim {
            self.aim(place, cx);
        }
        cx.notify();
    }

    /// Where the heads point, or how to do that, and whether they have light there.
    fn aiming(&self, cx: &mut Context<Self>) -> Div {
        let wanted = self.session.read(cx).head_light;
        let lights = Checkbox::new("aim-light")
            .label(tr!("Light on"))
            .checked(wanted.is_on)
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.change_light(|light| light.is_on = on, cx);
            }));
        let colours_each = Checkbox::new("aim-light-colours")
            .label(tr!("A colour for each"))
            .checked(wanted.has_colours)
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.change_light(|light| light.has_colours = on, cx);
            }));
        let can_aim = self.can_aim(cx);
        let line = h_flex().w_full().flex_wrap().gap_3().text_sm();
        let line = line.child(self.aim_state(can_aim, cx)).when(can_aim, |line| {
            line.child(lights).when(wanted.is_on, |line| line.child(colours_each))
        });
        let dark = self.lit.values().filter(|lit| lit.dark.is_some()).count();
        let is_aimed = self.preview.read(cx).aim.is_some();
        let dark = (wanted.is_on && is_aimed && dark > 0).then(|| {
            let text = count!(
                self.lit.len(),
                "{dark} of {count} fixture may stay dark, because nothing says what opens the dimmer or shutter.",
                "{dark} of {count} fixtures may stay dark, because nothing says what opens the dimmer or shutter.",
                dark
            );
            div().id("aim-light-dark").test_support().text_sm().child(text)
        });
        v_flex().gap_1().child(line).children(dark)
    }

    fn aim_state(&self, can_aim: bool, cx: &mut Context<Self>) -> Div {
        let line = h_flex().h(sizes(cx).control).gap_3().text_sm();
        let key = if cfg!(target_os = "macos") { tr!("Cmd") } else { tr!("Ctrl") };
        match self.preview.read(cx).aim {
            Some((x, y)) => {
                let place = tr!("Live at pan {pan}, tilt {tilt}", pan = x as u8, tilt = y as u8);
                line.child(div().min_w_0().truncate().child(place)).child(
                    Button::new("end-aim")
                        .small()
                        .label(tr!("End"))
                        .on_click(cx.listener(|this, _, _, cx| this.end_aim(cx))),
                )
            }
            None if !can_aim => line,
            None => line
                .text_color(colours(cx).ink_muted)
                .child(tr!("{key} and click points all fixtures there", key)),
        }
    }

    fn stage(&self, cx: &App) -> impl IntoElement + Styled + use<> {
        div()
            .id("efx-preview")
            .test_support()
            .min_h_0()
            .rounded(cx.theme().radius)
            .overflow_hidden()
            .child(self.preview.clone())
    }

    fn movement(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let stage = self.stage(cx);
        let order = run_order(
            self.efx().map(|efx| (efx.order, efx.backward)),
            cx,
            |this, order, cx| this.change(tr!("Change the run order"), cx, |efx| efx.order = order),
            |this, backward, cx| {
                this.change(tr!("Change the direction"), cx, |efx| efx.backward = backward);
            },
        );
        let (options, aiming) = (self.options(cx), self.aiming(cx));
        let is_narrow = self.stands_beside
            || window.viewport_size().width < NARROW.to_pixels(window.rem_size());
        // The shape stays in sight while its parameters change.
        let (below, last) = if is_narrow { (None, Some(order)) } else { (Some(order), None) };
        h_flex()
            .size_full()
            .items_stretch()
            .p_3()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(stage.flex_1())
                    .child(aiming)
                    .children(below),
            )
            .child(
                options
                    .children(last)
                    .id("efx-options")
                    .test_support()
                    .w_80()
                    .flex_shrink_0()
                    .h_full()
                    .overflow_y_scroll(),
            )
    }
}

fn efx_of(function: &Function) -> Option<&Efx> {
    if let FunctionKind::Efx(efx) = &function.kind { Some(efx) } else { None }
}

/// The values that point the heads of an effect to a place, also between two steps.
fn aimed(show: &Show, efx: &Efx, (x, y): Place) -> Values {
    let mut values = Values::new();
    for entry in &efx.fixtures {
        let Some(fixture) = show.fixtures.get(&entry.fixture) else { continue };
        let definition = show.definitions.get(&fixture.def);
        let head = definition.and_then(|def| def.head(&fixture.mode, entry.head));
        let Some(head) = head else { continue };
        let fine = |step: f32| (step.fract() * 256.0) as u8;
        let channels = [
            (head.pan, x as u8),
            (head.pan_fine, fine(x)),
            (head.tilt, y as u8),
            (head.tilt_fine, fine(y)),
        ];
        let channels = channels.into_iter().filter_map(|(channel, value)| Some((channel?, value)));
        values.entry(entry.fixture).or_default().extend(channels);
    }
    values.retain(|_, channels| !channels.is_empty());
    values
}

/// Adds heads and returns where they are. As in QLC+, one that is there already goes before its
/// first place.
fn insert(entries: &mut Vec<EfxFixture>, new: Vec<EfxFixture>) -> BTreeSet<usize> {
    let mut places = BTreeSet::new();
    for entry in new {
        let same = |other: &EfxFixture| (other.fixture, other.head) == (entry.fixture, entry.head);
        let at = entries.iter().position(same).unwrap_or(entries.len());
        places = places.into_iter().map(|place| place + usize::from(place >= at)).collect();
        places.insert(at);
        entries.insert(at, entry);
    }
    places
}

fn show_number(field: &Entity<InputState>, number: u16, window: &mut Window, cx: &mut App) {
    let text = number.to_string();
    if field.read(cx).value() != text {
        field.update(cx, |field, cx| field.set_value(text, window, cx));
    }
}

/// `None` if it holds no number.
fn number_in(field: &Entity<InputState>, most: u16, cx: &App) -> Option<u16> {
    let number: f64 = field.read(cx).value().trim().parse().ok()?;
    Some(number.round().clamp(0.0, most.into()) as u16)
}

impl Render for EfxEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.has_inspector {
            return self.modern(window, cx).into_any_element();
        }
        let content = match self.look.view {
            View::General => self.general(window, cx).size_full().into_any_element(),
            View::Movement => self.movement(window, cx).into_any_element(),
        };
        v_flex()
            .size_full()
            .child(toolbar(cx).child(self.name.clone()))
            .child(self.tools(cx))
            .when(self.look.shows_speeds, |all| all.child(self.speeds.clone()))
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }
}
