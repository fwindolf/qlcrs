//! The stage in three dimensions, with the beams of the fixtures.

mod fit;
mod hold;
mod measure;
mod panel;
mod rig;
mod scan;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::{Frame, RgbaImage};
use qlcrs_core::{FixtureId, Show};
use qlcrs_language::tr;
use qlcrs_stage::{Camera, Scene, Side, Vector, draw, stage_size};

use super::lamp::{Lamp, Seen, parts};
use super::places::{self, place_of};
use super::stage::hold::{
    LetGo, MoveDown, MoveLeft, MoveRight, MoveUp, RemoveFixtures, SelectAbove, SelectAll,
    SelectBelow, SelectLeft, SelectRight,
};
use super::{View, change, dimmed_sign, view_switches};
use crate::app::Undo;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::panel::{has_panels, in_window};
use crate::shared::parts::{divider, switch, tool, toolbar};
use crate::theme::{colours, on_dark, sizes};
use hold::Held;
use measure::{Measure, Square};
use panel::Panel;
use rig::{Rig, rig};
use scan::{Room, RoomPicture, Seen as SeenRoom};

/// How long the light of a strobe is on and off. It is a sign and not the real speed, as on the plan.
const STROBE: Duration = Duration::from_millis(500);
/// What can be hit with the mouse without aiming.
const TARGET: Pixels = px(20.0);
/// More pixels take too long on older computers. The picture is stretched over the rest.
const MOST_PIXELS: f32 = 900_000.0;
/// Behind the picture, and before there is one. Light could not be judged on a bright ground.
const GROUND: u32 = 0x00_0000;
const NAME: u32 = 0x21_2121;
/// The most that a name takes.
const NAME_SIZE: Size<Pixels> = Size { width: px(110.0), height: px(18.0) };
/// A window this low has no room for everything.
const LOW: Pixels = px(560.0);

const SIDES: [Side; 4] = [Side::Audience, Side::Side, Side::FromStage, Side::Top];

/// Everything that a picture depends on.
#[derive(Clone, PartialEq)]
struct Wanted {
    scene: Scene,
    camera: Camera,
    size: [usize; 2],
    /// The scanned room, and whether it is drawn in full.
    room: Option<SeenRoom>,
    is_fine: bool,
}

/// Where a fixture is in the picture, and how far it is from the camera.
type Spot = (FixtureId, (Bounds<Pixels>, f32));

pub struct Space {
    session: Entity<Session>,
    focus: FocusHandle,
    /// Nothing is calculated while it cannot be seen.
    is_shown: bool,
    /// The one that `lamps` belongs to.
    show: Arc<Show>,
    lamps: BTreeMap<FixtureId, Lamp>,
    seen: BTreeMap<FixtureId, (Vec<Seen>, f32)>,
    /// Nothing until the room for the picture is known.
    camera: Option<Camera>,
    /// The one of `SIDES` that the camera has not left since.
    side: Option<Side>,
    room_light: Entity<SliderState>,
    haze: Entity<SliderState>,
    selected: BTreeSet<FixtureId>,
    panel: Option<Panel>,
    held: Option<Held>,
    measure: Option<Measure>,
    /// The points on the floor for it. They stay for the next fixture.
    square: Option<Square>,
    scanned: Room,
    /// Where the picture is in the window.
    room: Bounds<Pixels>,
    picture: Option<Arc<RenderImage>>,
    /// What was drawn last, or is being drawn.
    wanted: Option<Wanted>,
    drawing: Option<Task<()>>,
    is_operating: bool,
    is_dark: bool,
    strobe: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// Asks for another view.
impl EventEmitter<View> for Space {}

impl Space {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let slider = |part: f32, cx: &mut Context<Self>| {
            cx.new(|_| SliderState::new().min(0.0).max(1.0).step(0.01).default_value(part))
        };
        let (room_light, haze) = (slider(0.2, cx), slider(0.5, cx));
        let mut subscriptions: Vec<_> = [&room_light, &haze]
            .map(|slider| cx.subscribe(slider, |this, _, _: &SliderEvent, cx| this.redraw(cx)))
            .into();
        subscriptions.push(cx.observe_in(&session, window, |this, _, window, cx| {
            this.follow(window, cx);
        }));
        let me = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.session.update(cx, |session, cx| session.give_stage_back(me, cx));
        })
        .detach();
        let mut this = Self {
            session,
            focus: cx.focus_handle().tab_stop(true),
            is_shown: false,
            show: Arc::default(),
            lamps: BTreeMap::new(),
            seen: BTreeMap::new(),
            camera: None,
            side: Some(Side::Audience),
            room_light,
            haze,
            selected: BTreeSet::new(),
            panel: None,
            held: None,
            measure: None,
            square: None,
            scanned: Room::default(),
            room: Bounds::default(),
            picture: None,
            wanted: None,
            drawing: None,
            is_operating: false,
            is_dark: false,
            strobe: None,
            _subscriptions: subscriptions,
        };
        this.follow(window, cx);
        this
    }

    pub fn show(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        self.held = None;
        if !is_shown {
            self.end_measuring(cx);
            self.end_fitting(cx);
        }
        self.follow_scan(cx);
        self.follow_light(cx);
    }

    /// Takes the numbers that are still being typed.
    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        for field in self.panel.iter().flat_map(Panel::fields) {
            field.update(cx, |field, cx| field.finish(cx));
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let (show, is_operating) = (session.ahead(), session.now().live.operating);
        let is_changed = !Arc::ptr_eq(&show, &self.show);
        if is_changed {
            let is_resized = show.stage.size != self.show.stage.size
                || show.stage.is_in_feet != self.show.stage.is_in_feet;
            self.show = show;
            let ids = self.show.places.keys().filter(|id| place_of(&self.show, **id).is_some());
            self.lamps = ids
                .filter_map(|id| Some((*id, Lamp::new(&self.show, self.show.fixtures.get(id)?))))
                .collect();
            if self.selected.iter().any(|id| !self.lamps.contains_key(id)) {
                self.held = None;
                self.selected.retain(|id| self.lamps.contains_key(id));
            }
            if let Some(side) = self.side.filter(|_| is_resized) {
                self.look_from(side, cx);
            }
        }
        if self.is_operating != is_operating {
            self.is_operating = is_operating;
            self.held = None;
            self.panel = None;
            self.end_measuring(cx);
            self.end_fitting(cx);
        }
        // Somebody else may have taken it away, or opened another project.
        let has_stage = self.session.read(cx).has_stage(cx.entity_id());
        if self.measure.as_ref().is_some_and(|it| !has_stage || !self.lamps.contains_key(&it.id)) {
            self.end_measuring(cx);
        }
        if is_changed || self.panel.is_none() {
            self.show_panel(window, cx);
        }
        self.follow_scan(cx);
        self.follow_light(cx);
        cx.notify();
    }

    fn follow_light(&mut self, cx: &mut Context<Self>) {
        self.seen.clear();
        if self.is_shown {
            let frames = self.session.read(cx).latest_frames();
            let gel = |id| place_of(&self.show, id).and_then(|place| place.gel).map(parts);
            let seen = self
                .lamps
                .iter()
                .map(|(id, lamp)| (*id, (lamp.seen(frames, gel(*id)), lamp.beam(frames))));
            self.seen = seen.collect();
        }
        let strobes = (self.seen.values().flat_map(|(heads, _)| heads))
            .any(|head| head.strobes && head.light != [0.0; 3]);
        if !strobes {
            (self.strobe, self.is_dark) = (None, false);
        } else if self.strobe.is_none() {
            self.strobe = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(STROBE).await;
                    let turned = this.update(cx, |this, cx| {
                        this.is_dark = !this.is_dark;
                        this.redraw(cx);
                    });
                    if turned.is_err() {
                        return;
                    }
                }
            }));
        }
        self.redraw(cx);
    }

    /// The fixtures in the picture. They would only hide the scan while somebody shows places in it.
    fn drawn(&self) -> impl Iterator<Item = &FixtureId> {
        let is_hidden = self.scanned.fitting.as_ref().is_some_and(|fitting| !fitting.is_complete());
        self.lamps.keys().filter(move |_| !is_hidden)
    }

    fn rig(&self, id: FixtureId) -> Option<Rig> {
        let (lamp, place) = (self.lamps.get(&id)?, place_of(&self.show, id)?);
        let (seen, beam) = self.seen.get(&id)?;
        let is_measured = self.measure.as_ref().is_some_and(|measure| measure.id == id);
        let found = is_measured.then(|| self.found()).flatten();
        let place = found.as_ref().map_or(place, |(place, _)| place);
        let mut seen = seen.clone();
        for head in seen.iter_mut().filter(|head| head.strobes && self.is_dark) {
            head.light = [0.0; 3];
        }
        Some(rig(&self.show.stage, place, lamp, &seen, *beam, self.way_of(id)))
    }

    /// Draws a new picture if anything in it changed. It asks for the next one when this one is ready.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        let Some(camera) = self.camera.filter(|_| self.is_shown && self.drawing.is_none()) else {
            return;
        };
        let [width, height] = self.sides();
        let scale = (MOST_PIXELS / (width * height)).sqrt().min(1.0);
        let is_fitting = self.scanned.fitting.is_some();
        let room_light = self.room_light.read(cx).value().end();
        let (walls, has_edges, marked) = self.walls();
        let mut scene = Scene {
            plan: self.show.stage.clone(),
            // Whoever fits the room has to see all of it.
            room: if is_fitting { 0.6 + 0.4 * room_light } else { room_light },
            haze: self.haze.read(cx).value().end(),
            has_grid: is_fitting,
            walls,
            has_edges,
            marked,
            ..Scene::default()
        };
        for Rig { bodies, beams } in self.drawn().filter_map(|id| self.rig(*id)) {
            scene.bodies.extend(bodies);
            scene.beams.extend(beams);
        }
        let size = [width, height].map(|side| (side * scale) as usize);
        let (scan, seen) = self.seen_room(camera, size).unzip();
        let room = self.scanned.picture.clone().filter(|room| Some(room.seen) == seen);
        let is_fine = room.as_ref().is_some_and(|room| room.is_fine);
        let wanted = Wanted { scene, camera, size, room: seen, is_fine };
        if self.wanted.as_ref() == Some(&wanted) {
            return;
        }
        self.wanted = Some(wanted.clone());
        let part = self.quick_part();
        let drawn = cx.background_spawn(async move {
            let Wanted { scene, camera, size, .. } = wanted;
            let room = room.or_else(|| {
                let (scan, seen) = scan.zip(seen)?;
                Some(Arc::new(RoomPicture::sketch(&scan, seen, part)))
            });
            let [width, height] = size.map(|side| side as u32);
            let pixels = draw(&scene, room.as_ref().map(|room| &room.picture), &camera, size);
            let picture = RgbaImage::from_raw(width, height, pixels);
            (picture.map(|it| Arc::new(RenderImage::new([Frame::new(it)]))), room)
        });
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let (picture, room) = drawn.await;
            _ = this.update(cx, |this, cx| {
                if let Some(before) = std::mem::replace(&mut this.picture, picture) {
                    // Otherwise, the graphics card would keep each of them.
                    cx.drop_image(before, None);
                }
                this.drawing = None;
                this.keep_room(room, cx);
                this.redraw(cx);
                cx.notify();
            });
        }));
    }

    /// Width and height of the picture in the window.
    fn sides(&self) -> [f32; 2] {
        [self.room.size.width, self.room.size.height].map(|side| f32::from(side).max(1.0))
    }

    fn look_from(&mut self, side: Side, cx: &mut Context<Self>) {
        let [width, height] = self.sides();
        self.camera = Some(Camera::seeing(stage_size(&self.show.stage), side, width / height));
        self.side = Some(side);
        self.redraw(cx);
        cx.notify();
    }

    /// Turns or moves the camera.
    fn steer(&mut self, steer: impl FnOnce(&mut Camera), cx: &mut Context<Self>) {
        if let Some(camera) = &mut self.camera {
            steer(camera);
            self.side = None;
            self.redraw(cx);
            cx.notify();
        }
    }

    fn measured(&mut self, room: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.room == room {
            return;
        }
        self.room = room;
        match self.side {
            Some(side) => self.look_from(side, cx),
            None => self.redraw(cx),
        }
    }

    /// While a head is measured or a scan is fitted, the picture is only for that.
    fn is_busy(&self) -> bool {
        self.measure.is_some() || self.scanned.fitting.is_some()
    }

    fn can_edit(&self) -> bool {
        !self.is_operating && !self.is_busy()
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        if self.can_edit() {
            places::remove(&self.session, &self.selected, cx);
        }
    }

    /// Where a fixture is in the picture, and how far it is from the camera.
    fn area(&self, id: FixtureId) -> Option<(Bounds<Pixels>, f32)> {
        let camera = self.camera?;
        let from = camera.ray([0.0; 2], self.sides()).from;
        let bodies = self.rig(id)?.bodies;
        let far = (bodies.first()?.middle() - from).length();
        let mut area: Option<Bounds<Pixels>> = None;
        for corner in bodies.iter().flat_map(|body| body.corners()) {
            let [x, y] = camera.project(corner, self.sides())?;
            let spot = Bounds::new(point(px(x), px(y)), Size::default());
            area = Some(area.map_or(spot, |area| area.union(&spot)));
        }
        Some((area?, far))
    }

    /// The nearest fixture under the mouse, or the scanned room there, or what is as far away as the middle of the picture.
    fn point_under(&self, mouse: Point<Pixels>) -> Vector {
        let at = mouse - self.room.origin;
        let areas = self.lamps.keys().filter_map(|id| Some((id, self.area(*id)?)));
        let under = areas.filter(|(_, (area, _))| area.contains(&at));
        let nearest = under.min_by(|(_, (_, a)), (_, (_, b))| a.total_cmp(b));
        let fixture = nearest.and_then(|(id, _)| Some(self.rig(*id)?.bodies.first()?.middle()));
        fixture.or_else(|| self.place_in_scan(mouse)).unwrap_or_else(|| {
            let pixel = [at.x.into(), at.y.into()];
            self.camera.map_or(Vector::default(), |camera| camera.across(pixel, self.sides()))
        })
    }

    fn fixture(
        &self,
        id: FixtureId,
        area: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let name: SharedString = self.show.fixtures.get(&id)?.name.clone().into();
        let is_selected = self.selected.contains(&id);
        let area = around(area);
        let whole = div()
            .id(("space-fixture", id.0 as usize))
            .test_support()
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(is_selected)
            .absolute()
            .left(area.origin.x)
            .top(area.origin.y)
            .w(area.size.width)
            .h(area.size.height)
            .cursor(CursorStyle::PointingHand)
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    cx.stop_propagation();
                    this.take_hold(id, event, window, cx);
                }),
            );
        Some(whole.into_any_element())
    }

    /// Where the names are, so that none hides another. The selected ones get their place first.
    fn name_spots(&self, areas: &[Spot]) -> Vec<(FixtureId, Point<Pixels>)> {
        let has_names = self.show.monitor.shows_names;
        let is_selected = |id: &FixtureId| self.selected.contains(id);
        let (first, others): (Vec<&Spot>, Vec<&Spot>) =
            areas.iter().rev().partition(|(id, _)| is_selected(id));
        let others = others.into_iter().filter(|_| has_names);
        let mut taken: Vec<Bounds<Pixels>> = Vec::new();
        let mut spots = Vec::new();
        for (id, (area, _)) in first.into_iter().chain(others) {
            let letters = self.show.fixtures.get(id).map_or(0, |it| it.name.chars().count());
            let width = px(letters as f32 * 7.0 + 8.0).min(NAME_SIZE.width);
            let middle = area.center().x;
            let corner = point(middle - width / 2.0, area.origin.y - px(24.0));
            let mut own = Bounds::new(corner, size(width, NAME_SIZE.height));
            while let Some(other) = taken.iter().find(|other| other.intersects(&own)) {
                own.origin.y = other.origin.y - NAME_SIZE.height - px(1.0);
            }
            // Pushed out of the picture, it would say nothing. Its tooltip has it, too.
            if own.origin.y >= px(0.0) || own.origin == corner || is_selected(id) {
                taken.push(own);
                spots.push((*id, point(middle, own.origin.y)));
            }
        }
        // What is selected is drawn last.
        spots.reverse();
        spots
    }

    /// Shows what is selected, and lets the mouse through to what is in front of it.
    fn frame(&self, area: Bounds<Pixels>, cx: &App) -> Div {
        let area = around(area);
        div()
            .absolute()
            .left(area.origin.x)
            .top(area.origin.y)
            .w(area.size.width)
            .h(area.size.height)
            .border_2()
            .rounded(sizes(cx).radius_sm)
            .border_color(on_dark(cx).edit_ink)
    }

    /// Above the fixture, because its light mostly goes down.
    fn name(&self, id: FixtureId, top: Point<Pixels>, cx: &App) -> Option<AnyElement> {
        let name = self.show.fixtures.get(&id)?.name.clone();
        let is_selected = self.selected.contains(&id);
        let text = div()
            .px_1()
            .max_w_full()
            .truncate()
            .text_xs()
            .rounded(px(2.0))
            .bg(rgb(NAME))
            .text_color(if is_selected { on_dark(cx).edit_ink.into() } else { white() })
            .child(name);
        let width = NAME_SIZE.width;
        let line = div()
            .id(("space-name", id.0 as usize))
            .test_support()
            .absolute()
            .left(top.x - width / 2.0)
            .top(top.y)
            .w(width)
            .flex()
            .justify_center()
            .child(text);
        Some(line.into_any_element())
    }

    fn tools(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let light = (!has_panels(cx)).then(|| self.light(window)).flatten();
        let has_names = self.show.monitor.shows_names;
        let edits = !self.is_operating;
        let [add, remove] = match edits {
            true => [tr!("Add fixture"), tr!("Remove fixture")],
            false => [
                tr!("Add fixture, in design mode only"),
                tr!("Remove fixture, in design mode only"),
            ],
        };
        let group = || h_flex().flex_shrink_0().gap_x_2().child(divider(cx));
        let sides = TabBar::new("space-sides")
            .segmented()
            .when_some(
                self.side.and_then(|side| SIDES.iter().position(|it| *it == side)),
                |tabs, at| tabs.selected_index(at),
            )
            .children([
                tr!("Audience"),
                tr!("From the side"),
                tr!("From the stage"),
                tr!("From above"),
            ])
            .on_click(cx.listener(|this, at: &usize, _, cx| {
                this.look_from(SIDES[(*at).min(SIDES.len() - 1)], cx);
            }));
        toolbar(cx)
            .h_auto()
            .min_h(sizes(cx).row)
            .flex_wrap()
            .gap_x_2()
            .child(view_switches(
                View::Space,
                cx,
                cx.listener(|_, view: &View, _, cx| cx.emit(*view)),
            ))
            .child(
                group()
                    .child(tool("space-add", QlcIcon::Add, add, self.can_edit()).on_click(
                        cx.listener(|this, _, window, cx| {
                            places::add(this.session.clone(), window, cx)
                        }),
                    ))
                    .child(
                        tool(
                            "space-remove",
                            QlcIcon::Remove,
                            remove,
                            self.can_edit() && !self.selected.is_empty(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.remove_selected(cx))),
                    )
                    .child(
                        switch(
                            "space-names",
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
            .child(group().child(sides))
            .children(light.map(|light| group().child(light)))
            .child(div().flex_1())
            .children(dimmed_sign(&self.session, cx))
    }

    /// The light of the room and the haze in it.
    fn light(&self, window: &Window) -> Option<Div> {
        // Whoever aims needs the room for the points.
        let is_folded = self.is_busy() && window.viewport_size().height < LOW;
        (!is_folded).then(|| {
            let room_light = slider(tr!("Room light"), &self.room_light);
            h_flex().gap_x_2().child(room_light).child(slider(tr!("Haze"), &self.haze))
        })
    }

    /// The same above the picture.
    fn light_in_picture(&self, window: &Window, cx: &App) -> Option<Div> {
        let light = self.light(window).filter(|_| has_panels(cx))?;
        let (look, sizes) = (colours(cx), sizes(cx));
        let light = light.absolute().left(sizes.page_gap).bottom(sizes.page_gap).h(sizes.row);
        Some(light.px_3().rounded(sizes.radius_page).bg(look.surface).occlude())
    }

    /// Keeps the size of the room, and follows the mouse everywhere in the window.
    fn watch_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, picture) = (cx.weak_entity(), self.picture.clone());
        let measured = this.clone();
        canvas(
            move |room, _, cx| {
                // This frame has its sizes already.
                cx.defer(move |cx| {
                    _ = measured.update(cx, |this, cx| this.measured(room, cx));
                });
            },
            move |room, (), window, _| {
                if let Some(picture) = picture {
                    // It only fails for a picture that is too large.
                    _ = window.paint_image(room, room, Corners::default(), picture, 0, false);
                }
                hold::follow(this, window);
            },
        )
        .absolute()
        .size_full()
    }
}

/// What reacts to the mouse, also for a fixture that is far away.
fn around(area: Bounds<Pixels>) -> Bounds<Pixels> {
    let sides = size(area.size.width.max(TARGET), area.size.height.max(TARGET));
    Bounds::centered_at(area.center(), sides + size(px(6.0), px(6.0)))
}

fn slider(name: &'static str, of: &Entity<SliderState>) -> Div {
    h_flex()
        .gap_2()
        .child(div().text_sm().child(name))
        .child(div().w(rems(6.0)).child(Slider::new(of).accessibility_label(name)))
}

impl Render for Space {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let mut areas: Vec<Spot> =
            self.drawn().filter_map(|id| Some((*id, self.area(*id)?))).collect();
        // The nearest ones are above the others.
        areas.sort_by(|(_, (_, a)), (_, (_, b))| b.total_cmp(a));
        let names = self.name_spots(&areas).into_iter();
        let names: Vec<_> = names.filter_map(|(id, top)| self.name(id, top, cx)).collect();
        let selected = areas.iter().filter(|(id, _)| self.selected.contains(id));
        let frames: Vec<_> = selected.map(|(_, (area, _))| self.frame(*area, cx)).collect();
        let fixtures: Vec<_> =
            areas.iter().filter_map(|(id, (area, _))| self.fixture(*id, *area, cx)).collect();
        let room = div()
            .id("space")
            .test_support()
            .key_context(super::stage::CONTEXT)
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
                this.select(this.lamps.keys().copied().collect(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| this.step([-1.0, 0.0], cx)))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| this.step([1.0, 0.0], cx)))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.step([0.0, -1.0], cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.step([0.0, 1.0], cx)))
            .on_action(cx.listener(|this, _: &RemoveFixtures, _, cx| this.remove_selected(cx)))
            .on_action(cx.listener(|this, _: &LetGo, window, cx| this.let_go(window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_orbit))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::start_shift))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::start_shift))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let way = f32::from(event.delta.pixel_delta(px(20.0)).y);
                let point = this.point_under(event.position);
                this.steer(|camera| camera.zoom((-way / 400.0).exp(), point), cx);
            }))
            .relative()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(GROUND))
            .child(self.watch_mouse(cx))
            .children(fixtures)
            .children(frames)
            .children(names)
            .children(self.marks(cx))
            .children(self.fit_marks(cx))
            .children(self.missing_scan())
            .children(self.light_in_picture(window, cx))
            .when(is_focused, |room| {
                let ring = div().absolute().inset_0().border_2();
                room.child(ring.border_color(on_dark(cx).edit_ink))
            })
            .when(self.lamps.is_empty() && self.show.scan.is_none(), |room| {
                let text = div().text_color(white()).child(tr!("No fixtures on the stage"));
                room.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(text),
                )
            });
        let back = cx.listener(|this, _: &Undo, window, cx| {
            match (&this.measure, &this.scanned.fitting) {
                // Nobody sees what the last edit before was.
                (Some(_), _) => this.step_back(window, cx),
                (None, Some(_)) => this.step_fit_back(cx),
                (None, None) => cx.propagate(),
            }
        });
        let side = (!self.is_operating).then(|| self.side(cx));
        in_window(self.tools(window, cx), room, side, cx).on_action(back)
    }
}

/// The corners of a fixture that it may have, so that the plan from above still shows all of it.
fn inside(stage: Vector, size: Vector, corner: Vector) -> Vector {
    let within = |at: f32, most: f32| at.clamp(0.0, most.max(0.0));
    Vector::new(
        within(corner.x, stage.x - size.x),
        // Lamps often hang above what is called the stage.
        corner.y.clamp(0.0, HIGHEST),
        within(corner.z, stage.z - size.z),
    )
}

/// In metres.
const HIGHEST: f32 = 100.0;
