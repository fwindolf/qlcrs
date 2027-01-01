//! The plan of the stage with the light of every fixture on it.

mod hold;
mod panel;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::select::Select;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{Backdrop, Command, FixtureId, FunctionId, Place, Show, StagePlan};
use qlcrs_language::{count, text, tr};

use super::backdrop::pick_backdrop;
use super::draw::{Drawn, paint};
use super::lamp::{Lamp, Seen, parts};
use super::{change, dimmed_sign, plan, view_switch};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::choice::{Choices, choices, named, show as show_choice};
use crate::shared::fixture_picker::pick_fixtures;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::{divider, switch, tool, toolbar};
use crate::theme::{on_dark, sizes};
pub use hold::bindings;
use hold::{
    Held, LetGo, MoveDown, MoveLeft, MoveRight, MoveUp, RemoveFixtures, SelectAbove, SelectAll,
    SelectBelow, SelectLeft, SelectRight,
};
use panel::Panel;

const CONTEXT: &str = "StagePlan";

/// How long the light of a strobe is on and off. It is a sign and not the real speed, as in QLC+.
const STROBE: Duration = Duration::from_millis(500);
/// Something of a fixture can be seen and clicked on every stage.
const SMALLEST: f32 = 10.0;
/// What can be hit with the mouse without aiming.
const TARGET: Pixels = px(24.0);
/// Around the plan, for the names of fixtures at its edge.
const MARGIN: Pixels = px(24.0);
/// The stage is dark in both themes, or the light could not be judged. The colours are those of QLC+.
const GROUND: u32 = 0x0b_0b0b;
const GRID: u32 = 0x28_2828;
const NAME: u32 = 0x21_2121;
const EDGE: u32 = 0x80_8080;

/// A change of several places, which is one step for undo.
type Places<'a> = &'a mut dyn FnMut(&StagePlan, FixtureId, &mut Place);

pub struct Stage {
    session: Entity<Session>,
    focus: FocusHandle,
    /// The one that `lamps` belongs to.
    show: Arc<Show>,
    lamps: BTreeMap<FixtureId, Lamp>,
    /// Their light, while the plan is shown.
    seen: BTreeMap<FixtureId, Vec<Seen>>,
    size: [Entity<NumberField>; 2],
    units: Entity<Choices<bool>>,
    selected: BTreeSet<FixtureId>,
    /// Those that cannot be seen, such as after the plan became smaller.
    outside: BTreeSet<FixtureId>,
    panel: Option<Panel>,
    held: Option<Held>,
    /// Where the plan can be drawn.
    room: Bounds<Pixels>,
    /// The functions that ran last time, and the last one with a picture that started since.
    running: Vec<FunctionId>,
    started: Option<FunctionId>,
    /// In a show, nothing is moved by accident.
    is_operating: bool,
    is_dark: bool,
    strobe: Option<Task<()>>,
    _subscriptions: [Subscription; 4],
}

/// The place of the fixture itself, and not of a copy or a single head. Only this one is drawn, as in QLC+ 4.
fn own_place(place: &Place) -> bool {
    place.head == 0 && place.copy == 0
}

fn place_of(show: &Show, id: FixtureId) -> Option<&Place> {
    show.places.get(&id)?.iter().find(|place| own_place(place))
}

impl Stage {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let size =
            [("stage-width", tr!("Width")), ("stage-height", tr!("Height"))].map(|(id, name)| {
                cx.new(|cx| NumberField::new(id, name, 1, 1..=StagePlan::LARGEST, window, cx))
            });
        let resized = [0, 1].map(|axis: usize| {
            cx.subscribe(&size[axis], move |this: &mut Self, _, event: &Chosen, cx| {
                let cells = event.0;
                this.change_plan(tr!("Change the size of the stage"), cx, |plan| {
                    plan.size[plan::sides(plan)[axis]] = cells;
                });
            })
        });
        let (units, chosen) = choices(
            named(&[(false, text!("Meters")), (true, text!("Feet"))]),
            window,
            cx,
            |this: &mut Self, is_in_feet, _, cx| {
                this.change_plan(tr!("Change the unit of the stage"), cx, |plan| {
                    plan.is_in_feet = is_in_feet;
                });
            },
        );
        let followed = cx.observe_in(&session, window, |this, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        });
        let [width, height] = resized;
        let mut this = Self {
            session,
            focus: cx.focus_handle().tab_stop(true),
            show: Arc::default(),
            lamps: BTreeMap::new(),
            seen: BTreeMap::new(),
            size,
            units,
            selected: BTreeSet::new(),
            outside: BTreeSet::new(),
            panel: None,
            held: None,
            room: Bounds::default(),
            running: Vec::new(),
            started: None,
            is_operating: false,
            is_dark: false,
            strobe: None,
            _subscriptions: [width, height, chosen, followed],
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let (show, live) = (session.ahead(), &session.now().live);
        if show.monitor.backdrop != self.show.monitor.backdrop {
            (self.started, self.running) = (None, Vec::new());
        }
        if live.active != self.running {
            if let Backdrop::OfFunctions(pictures) = &show.monitor.backdrop {
                let is_new =
                    |id: &&FunctionId| !self.running.contains(id) && pictures.contains_key(id);
                // The latest is last.
                self.started = live.active.iter().rfind(is_new).copied().or(self.started);
            }
            self.running.clone_from(&live.active);
        }
        let is_operating = live.operating;
        if !Arc::ptr_eq(&show, &self.show) {
            self.show = show;
            self.show_plan(window, cx);
        }
        if self.is_operating != is_operating {
            self.is_operating = is_operating;
            self.held = None;
            for field in &self.size {
                field.update(cx, |field, cx| field.disable(is_operating, window, cx));
            }
            self.panel = None;
            self.show_panel(window, cx);
        }
        self.follow_light(cx);
    }

    fn show_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The mark for hidden ones of QLC+ 5 does not count, as in QLC+ 4. Nobody could take it away here.
        let is_shown = |id: &FixtureId| place_of(&self.show, *id).is_some();
        self.lamps = (self.show.places.keys().filter(|id| is_shown(id)))
            .filter_map(|id| Some((*id, Lamp::new(&self.show, self.show.fixtures.get(id)?))))
            .collect();
        for (field, cells) in self.size.iter().zip(plan::cells(&self.show.stage)) {
            field.update(cx, |field, cx| field.follow(cells, window, cx));
        }
        show_choice(&self.units, &self.show.stage.is_in_feet, window, cx);
        if self.selected.iter().any(|id| !self.lamps.contains_key(id)) {
            self.held = None;
            self.selected.retain(|id| self.lamps.contains_key(id));
        }
        self.outside = self.find_outside();
        self.show_panel(window, cx);
    }

    fn follow_light(&mut self, cx: &mut Context<Self>) {
        self.seen.clear();
        if self.show.monitor.shows_stage {
            let frames = self.session.read(cx).latest_frames();
            let gel = |id| place_of(&self.show, id).and_then(|place| place.gel).map(parts);
            let seen = self.lamps.iter().map(|(id, lamp)| (*id, lamp.seen(frames, gel(*id))));
            self.seen = seen.collect();
        }
        let mut heads = self.seen.values().flatten();
        let strobes = heads.any(|head| head.strobes && head.light != [0.0; 3]);
        if !strobes {
            (self.strobe, self.is_dark) = (None, false);
        } else if self.strobe.is_none() {
            self.strobe = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(STROBE).await;
                    let turned = this.update(cx, |this, cx| {
                        this.is_dark = !this.is_dark;
                        cx.notify();
                    });
                    if turned.is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// Where a fixture is on the plan, and how large it is there.
    fn area(&self, id: FixtureId) -> Option<plan::Area> {
        let size = plan::seen_size(&self.show.stage, self.lamps.get(&id)?.size);
        Some((plan::spot(&self.show.stage, place_of(&self.show, id)?), size))
    }

    /// Takes the numbers that are still being typed.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let panel = self.panel.iter().flat_map(Panel::fields);
        for field in self.size.iter().chain(panel) {
            field.update(cx, |field, cx| field.finish(cx));
        }
    }

    fn change_plan(
        &mut self,
        label: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut StagePlan),
    ) {
        self.session.update(cx, |session, cx| {
            let mut plan = session.ahead().stage.clone();
            change(&mut plan);
            session.edit(label.into(), vec![Command::SetStagePlan(plan)], cx);
        });
    }

    /// `what` becomes the name for undo, together with the fixtures.
    fn change_places(
        &mut self,
        what: &str,
        ids: &BTreeSet<FixtureId>,
        cx: &mut Context<Self>,
        change: Places,
    ) {
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            let mut commands = Vec::new();
            for &id in ids {
                let Some(mut places) = show.places.get(&id).cloned() else { continue };
                let Some(place) = places.iter_mut().find(|place| own_place(place)) else {
                    continue;
                };
                change(&show.stage, id, place);
                commands.push(Command::PutPlaces(id, places));
            }
            if !commands.is_empty() {
                session.edit(
                    tr!("{what} {name}", what, name = named_all(&show, ids)),
                    commands,
                    cx,
                );
            }
        });
    }

    fn add_fixtures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let without = show.places.keys().copied().collect();
        let this = cx.weak_entity();
        pick_fixtures(show, without, window, cx, move |chosen, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| this.put_fixtures(&chosen, cx));
        });
    }

    /// In QLC+ all of them land on the same spot, where one hides the others.
    fn put_fixtures(&mut self, chosen: &[FixtureId], cx: &mut Context<Self>) {
        let show = self.session.read(cx).ahead();
        let size = |id| {
            let lamp = Lamp::new(&show, show.fixtures.get(&id)?);
            Some(plan::seen_size(&show.stage, lamp.size))
        };
        let areas = show
            .places
            .keys()
            .filter_map(|id| Some((plan::spot(&show.stage, place_of(&show, *id)?), size(*id)?)));
        let mut taken: Vec<plan::Area> = areas.collect();
        let stage = plan::size(&show.stage);
        let mut commands = Vec::new();
        for &id in chosen.iter().filter(|id| !show.places.contains_key(id)) {
            let Some(size) = size(id) else { continue };
            let spot = plan::free_spot(&taken, size, stage);
            taken.push((spot, size));
            let mut place = Place::default();
            plan::put(&show.stage, &mut place, spot);
            commands.push(Command::PutPlaces(id, vec![place]));
        }
        self.session.update(cx, |session, cx| {
            session.edit(tr!("Add fixtures to the stage").into(), commands, cx);
        });
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if self.is_operating || self.selected.is_empty() {
            return;
        }
        let label =
            tr!("Take {fixtures} off the stage", fixtures = named_all(&self.show, &self.selected));
        let commands = self.selected.iter().map(|id| Command::PutPlaces(*id, Vec::new())).collect();
        self.session.update(cx, |session, cx| session.edit(label, commands, cx));
    }

    fn find_outside(&self) -> BTreeSet<FixtureId> {
        let stage = plan::size(&self.show.stage);
        let is_outside = |id: &FixtureId| {
            let Some((spot, size)) = self.area(*id) else { return false };
            let limit = plan::limit(&self.show.stage, size);
            (0..2).any(|axis| {
                let middle = spot[axis] + size[axis] / 2.0;
                // One that is larger than the plan can be in the first corner at best.
                let can_be_nearer = spot[axis] != spot[axis].clamp(0.0, limit[axis]);
                can_be_nearer && !(0.0..=stage[axis]).contains(&middle)
            })
        };
        let is_locked = |id: &FixtureId| place_of(&self.show, *id).is_some_and(|it| it.is_locked);
        self.lamps.keys().filter(|id| !is_locked(id) && is_outside(id)).copied().collect()
    }

    /// To the nearest edge, or beside the others if it would hide one there.
    fn bring_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.outside.clone();
        let inside = self.lamps.keys().filter(|id| !all.contains(id));
        let mut taken: Vec<_> = inside.filter_map(|id| self.area(*id)).collect();
        let mut spots = BTreeMap::new();
        for &id in &all {
            let Some((spot, size)) = self.area(id) else { continue };
            let limit = plan::limit(&self.show.stage, size);
            let mut spot = [0, 1].map(|axis| spot[axis].clamp(0.0, limit[axis]));
            if plan::covers(&taken, &(spot, size)) {
                spot = plan::free_spot(&taken, size, plan::size(&self.show.stage));
            }
            taken.push((spot, size));
            spots.insert(id, spot);
        }
        self.change_places(tr!("Bring back"), &all, cx, &mut |stage, id, place| {
            if let Some(spot) = spots.get(&id) {
                plan::put(stage, place, *spot);
            }
        });
        self.select(all, window, cx);
    }

    /// The pixels of a millimetre, and the corner and the size of the plan in the room for it.
    fn scale(&self) -> (f32, Bounds<Pixels>) {
        let stage = plan::size(&self.show.stage);
        let room = self.room.size;
        let within = |side: Pixels| f32::from(side - MARGIN * 2.0).max(1.0);
        let scale = (within(room.width) / stage[0]).min(within(room.height) / stage[1]);
        let plan = size(px(stage[0] * scale), px(stage[1] * scale));
        let corner = point((room.width - plan.width) / 2.0, (room.height - plan.height) / 2.0);
        (scale, Bounds::new(corner, plan))
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let [width, height] = self.size.clone();
        let has_names = self.show.monitor.shows_names;
        let edits = !self.is_operating;
        let [add, remove, picture] = match edits {
            true => [tr!("Add fixture"), tr!("Remove fixture"), tr!("Set a background picture")],
            false => [
                tr!("Add fixture, in design mode only"),
                tr!("Remove fixture, in design mode only"),
                tr!("Set a background picture, in design mode only"),
            ],
        };
        let group = || h_flex().flex_shrink_0().gap_x_2().child(divider(cx));
        toolbar(cx)
            .h_auto()
            .min_h(sizes(cx).row)
            .flex_wrap()
            .gap_x_2()
            .child(view_switch(
                true,
                cx.listener(|this, _, _, cx| {
                    this.finish_typing(cx);
                    change(&this.session, cx, |options| options.shows_stage = false);
                }),
            ))
            .child(
                group().child(width).child(height).child(
                    div().id("stage-units").test_support().w(rems(6.5)).child(
                        Select::new(&self.units)
                            .small()
                            .disabled(self.is_operating)
                            .accessibility_label(tr!("Unit of the size")),
                    ),
                ),
            )
            .child(
                group()
                    .child(
                        tool("stage-add", QlcIcon::Add, add, edits).on_click(
                            cx.listener(|this, _, window, cx| this.add_fixtures(window, cx)),
                        ),
                    )
                    .child(
                        tool(
                            "stage-remove",
                            QlcIcon::Remove,
                            remove,
                            edits && !self.selected.is_empty(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.remove_selected(cx))),
                    ),
            )
            .child(
                group()
                    .child(tool("stage-backdrop", QlcIcon::Picture, picture, edits).on_click(
                        cx.listener(|this, _, window, cx| {
                            pick_backdrop(this.session.clone(), window, cx);
                        }),
                    ))
                    .child(
                        switch(
                            "stage-names",
                            QlcIcon::Label,
                            tr!("Show/hide labels"),
                            true,
                            has_names,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            change(&this.session, cx, |it| it.shows_names = !has_names);
                        })),
                    ),
            )
            .child(div().flex_1())
            .children(dimmed_sign(&self.session, cx))
    }

    fn picture(&self, cx: &App) -> Option<AnyElement> {
        let picture = match &self.show.monitor.backdrop {
            Backdrop::None => None,
            Backdrop::Picture(picture) => Some(picture),
            Backdrop::OfFunctions(pictures) => pictures.get(&self.started?),
        }?;
        let path = match &self.session.read(cx).now().folder {
            Some(folder) => folder.join(picture),
            None => picture.into(),
        };
        let missing = tr!("The picture {picture} cannot be shown.", picture);
        let shown = img(path).size_full().object_fit(ObjectFit::Fill).with_fallback(move || {
            div().p_2().text_sm().text_color(white()).child(missing.clone()).into_any_element()
        });
        let shown = div().id("stage-picture").test_support().absolute().inset_0().child(shown);
        Some(shown.into_any_element())
    }

    fn fixture(&self, id: FixtureId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = place_of(&self.show, id)?;
        let [left, top, width, height] = self.drawn_area(id)?;
        // More than is drawn, if that is small.
        let [aside, above] = [width, height].map(|side| (TARGET - side).max(px(0.0)) / 2.0);
        let name: SharedString = self.show.fixtures.get(&id)?.name.clone().into();
        let is_selected = self.selected.contains(&id);
        let drawn = Drawn {
            heads: self.seen.get(&id).cloned().unwrap_or_default(),
            turn: place.rotation[plan::turns(&self.show.stage)],
            is_dark: self.is_dark,
            edge: if is_selected { on_dark(cx).edit_ink } else { rgb(EDGE) },
            is_selected,
        };
        let cursor = match &self.held {
            _ if self.is_operating || place.is_locked => CursorStyle::PointingHand,
            Some(Held::Fixtures { .. }) => CursorStyle::ClosedHand,
            _ => CursorStyle::OpenHand,
        };
        let whole = div()
            .id(("stage-fixture", id.0 as usize))
            .test_support()
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(is_selected)
            .absolute()
            .left(left - aside)
            .top(top - above)
            .w(width + aside * 2.0)
            .h(height + above * 2.0)
            .cursor(cursor)
            .when(!self.show.monitor.shows_names, |whole| {
                whole.tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.take_hold(id, event, window, cx);
                }),
            )
            .child(
                canvas(|_, _, _| (), move |area, (), window, _| paint(&drawn, area, window))
                    .absolute()
                    .left(aside)
                    .top(above)
                    .w(width)
                    .h(height),
            );
        Some(whole.into_any_element())
    }

    /// Left, top, width and height on the plan.
    fn drawn_area(&self, id: FixtureId) -> Option<[Pixels; 4]> {
        let (spot, size) = self.area(id)?;
        let way = match &self.held {
            Some(Held::Fixtures { way, .. }) if self.can_move(id) => *way,
            _ => [0.0; 2],
        };
        let (scale, _) = self.scale();
        let [left, top] = [0, 1].map(|axis| px((spot[axis] + way[axis]) * scale));
        let [width, height] = size.map(|side| px((side * scale).max(SMALLEST)));
        Some([left, top, width, height])
    }

    fn name(&self, id: FixtureId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let [left, top, width, height] = self.drawn_area(id)?;
        let text = div()
            .px_1()
            .max_w_full()
            .line_clamp(2)
            .text_center()
            .text_xs()
            .rounded(px(2.0))
            .bg(rgb(NAME))
            .text_color(white())
            // It belongs to the fixture.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.take_hold(id, event, window, cx);
                }),
            )
            .child(self.show.fixtures.get(&id)?.name.clone());
        let line = div()
            .id(("stage-name", id.0 as usize))
            .test_support()
            .absolute()
            .left(left - px(20.0))
            .top(top + height + px(2.0))
            .w(width + px(40.0))
            .flex()
            .justify_center()
            .child(text);
        Some(line.into_any_element())
    }

    fn plan(&self, cx: &mut Context<Self>) -> Div {
        let (_, area) = self.scale();
        let [columns, rows] = plan::cells(&self.show.stage);
        let grid = move |area: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let line = |from: Point<Pixels>, size| fill(Bounds::new(from, size), rgb(GRID));
            for column in 0..=columns {
                let x = area.size.width * (column as f32 / columns as f32);
                let from = area.origin + point(x, px(0.0));
                window.paint_quad(line(from, size(px(1.0), area.size.height)));
            }
            for row in 0..=rows {
                let y = area.size.height * (row as f32 / rows as f32);
                let from = area.origin + point(px(0.0), y);
                window.paint_quad(line(from, size(area.size.width, px(1.0))));
            }
        };
        // The selected ones are above those that they cover, and every name is above the fixtures.
        let others = self.lamps.keys().filter(|id| !self.selected.contains(id));
        let all: Vec<_> = others.chain(&self.selected).copied().collect();
        let has_names = self.show.monitor.shows_names;
        let names = all.iter().filter(|_| has_names).filter_map(|id| self.name(*id, cx));
        let names: Vec<_> = names.collect();
        div()
            .absolute()
            .left(area.origin.x)
            .top(area.origin.y)
            .w(area.size.width)
            .h(area.size.height)
            .children(self.picture(cx))
            .child(canvas(|_, _, _| (), grid).absolute().size_full())
            .children(all.iter().filter_map(|id| self.fixture(*id, cx)).collect::<Vec<_>>())
            .children(names)
            .children(self.frame(cx))
    }

    /// Keeps the size of the room, and follows the mouse everywhere in the window.
    fn watch_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let measured = this.clone();
        canvas(
            move |room, _, cx| {
                // This frame has its sizes already.
                cx.defer(move |cx| {
                    _ = measured.update(cx, |this, cx| {
                        if this.room != room {
                            this.room = room;
                            cx.notify();
                        }
                    });
                });
            },
            move |_, (), window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        // The window may be closed by now.
                        _ = moving.update(cx, |this, cx| this.drag(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        _ = this.update(cx, |this, cx| this.drop_held(window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

/// "Spot 1", or how many there are.
fn named_all(show: &Show, ids: &BTreeSet<FixtureId>) -> String {
    match ids.first().filter(|_| ids.len() == 1).and_then(|id| show.fixtures.get(id)) {
        Some(fixture) => fixture.name.clone(),
        None => count!(ids.len(), "{count} fixture", "{count} fixtures"),
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let room = div()
            .id("stage-plan")
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                this.select_beside([-1.0, 0.0], window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                this.select_beside([1.0, 0.0], window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAbove, window, cx| {
                this.select_beside([0.0, -1.0], window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectBelow, window, cx| {
                this.select_beside([0.0, 1.0], window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                // Nobody sees the others, so that removing them would surprise.
                let seen = this.lamps.keys().filter(|id| !this.outside.contains(id));
                this.select(seen.copied().collect(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| this.step([-1.0, 0.0], cx)))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| this.step([1.0, 0.0], cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.step([0.0, -1.0], cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.step([0.0, 1.0], cx)))
            .on_action(cx.listener(|this, _: &RemoveFixtures, _, cx| this.remove_selected(cx)))
            .on_action(cx.listener(|this, _: &LetGo, window, cx| this.let_go(window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.start_frame(event, window, cx)),
            )
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(GROUND))
            .child(self.watch_mouse(cx))
            .child(self.plan(cx))
            .when(is_focused, |room| {
                let ring = div().absolute().inset_0().border_2();
                room.child(ring.border_color(on_dark(cx).edit_ink))
            })
            .when(self.lamps.is_empty(), |room| {
                let text = div().text_color(white()).child(tr!("No fixtures on the stage"));
                room.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(text),
                )
            });
        v_flex().size_full().child(self.tools(cx)).child(
            h_flex()
                .items_stretch()
                .flex_1()
                .min_h_0()
                .child(room)
                .children((!self.is_operating).then(|| self.side(cx))),
        )
    }
}
