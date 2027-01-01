//! The window that chooses the curve of a channel, and draws new ones.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, Request};
use qlcrs_core::{Command, Modifier};
use qlcrs_language::tr;

use super::curve::{Curve, Point};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::ask_when;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::tool;
use crate::theme::{colours, sizes};

/// In rems.
const WIDTH: f32 = 54.0;
const HEAD_AND_FOOT: f32 = 13.0;
const PLOT: f32 = 24.0;
const HANDLE: f32 = 0.75;
/// How far from a point it can be taken.
const REACH: f32 = 0.875;
const LABEL: f32 = 8.5;

/// What happened in the window.
pub enum Done {
    /// The channel has this curve from now on, if any.
    Chosen(Option<Arc<Modifier>>),
    /// There is a new version of a curve, also if nobody chooses it.
    Saved(Arc<Modifier>),
}

type Then = Rc<dyn Fn(Done, &mut App)>;

struct CurveEditor {
    session: Entity<Session>,
    /// Everything that can be chosen, and what of it nobody can change.
    names: Vec<String>,
    built_in: BTreeSet<String>,
    /// What "OK" gives the channel.
    chosen: Option<Arc<Modifier>>,
    /// The name that was asked for last.
    wanted: Option<String>,
    curve: Curve,
    /// What was drawn and not saved before another one was chosen, with its name.
    draft: Option<(Curve, String)>,
    name: Entity<InputState>,
    input: Entity<NumberField>,
    output: Entity<NumberField>,
    /// Where the square with the curve is on the screen.
    plot: Rc<Cell<Bounds<Pixels>>>,
    is_dragging: bool,
    templates: ScrollHandle,
    focus: FocusHandle,
    then: Then,
    _saves: Task<()>,
}

/// Where a point is in the square, as parts of its sides from the top left.
fn place((input, output): Point) -> (f32, f32) {
    (f32::from(input) / 255.0, 1.0 - f32::from(output) / 255.0)
}

fn point_at(position: gpui_kit::Point<Pixels>, plot: Bounds<Pixels>) -> gpui_kit::Point<u8> {
    let part = |at: Pixels, size: Pixels| (at / size.max(px(1.0))).clamp(0.0, 1.0) * 255.0;
    let position = position - plot.origin;
    point(
        part(position.x, plot.size.width).round() as u8,
        255 - part(position.y, plot.size.height).round() as u8,
    )
}

impl CurveEditor {
    fn new(
        session: Entity<Session>,
        before: Option<Arc<Modifier>>,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let curve = Curve::new(before.as_ref().map_or(&[], |modifier| &modifier.points));
        let (_, (input, output)) = curve.selected();
        let name = before.as_ref().map(|modifier| modifier.name.clone());
        let name_field = cx
            .new(|cx| InputState::new(window, cx).default_value(name.clone().unwrap_or_default()));
        cx.subscribe(&name_field, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let mut field = |id, label, value: u8| {
            let value = value.into();
            let field = cx.new(|cx| {
                NumberField::new(id, label, value, 0..=255, window, cx).aligned_to(rems(LABEL))
            });
            cx.subscribe_in(&field, window, move |this, _, _: &Chosen, window, cx| {
                let number = |field: &Entity<NumberField>| field.read(cx).value(cx) as u8;
                let point = (number(&this.input), number(&this.output));
                this.curve.put(point);
                this.show_point(window, cx);
            })
            .detach();
            field
        };
        let mut this = Self {
            input: field("curve-input", tr!("Original DMX value"), input),
            output: field("curve-output", tr!("Modified DMX value"), output),
            session,
            names: Vec::new(),
            built_in: BTreeSet::new(),
            chosen: before,
            wanted: name,
            curve,
            draft: None,
            name: name_field,
            plot: Rc::default(),
            is_dragging: false,
            templates: ScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            then,
            _saves: Task::ready(()),
        };
        this.show_point(window, cx);
        this.ask_for_names(window, cx);
        this
    }

    fn ask_for_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = self.session.update(cx, |session, cx| session.question(Request::Library, cx));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Answer::Library(library)) = answer.await {
                // The window may be closed by now.
                _ = this.update_in(cx, |this, window, cx| {
                    this.names = library.modifiers.clone();
                    let is_built_in = |name: &&String| !library.own_modifiers.contains(*name);
                    this.built_in = this.names.iter().filter(is_built_in).cloned().collect();
                    // A curve of the show that is not in the library, such as that of somebody else.
                    let show = this.session.read(cx).now().show.clone();
                    this.names.extend(show.modifiers.keys().cloned());
                    this.names.sort();
                    this.names.dedup();
                    // As in QLC+, the first one is there to begin with.
                    if let (None, Some(first)) = (&this.wanted, this.names.first().cloned()) {
                        this.want(first, window, cx);
                    }
                    this.show_name();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn want(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_drawn() {
            self.draft = Some((self.curve.clone(), self.typed_name(cx)));
        }
        self.wanted = Some(name.clone());
        // The show counts, because its channels follow that one.
        if let Some(known) = self.session.read(cx).now().show.modifiers.get(&name).cloned() {
            self.take(known, window, cx);
            return;
        }
        let request = Request::LibraryItem(LibraryKey::Modifier(name.clone()));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Answer::LibraryItem(LibraryItem::Modifier(modifier))) = answer.await {
                _ = this.update_in(cx, |this, window, cx| {
                    // Another one may have been selected meanwhile.
                    if this.wanted.as_ref() == Some(&name) {
                        this.take(modifier, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn take(&mut self, modifier: Arc<Modifier>, window: &mut Window, cx: &mut Context<Self>) {
        self.curve = Curve::new(&modifier.points);
        self.name.update(cx, |name, cx| name.set_value(modifier.name.clone(), window, cx));
        self.chosen = Some(modifier);
        self.show_point(window, cx);
    }

    /// Fills the fields for the selected point.
    fn show_point(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, (input, output)) = self.curve.selected();
        let is_end = self.curve.is_end();
        self.input.update(cx, |field, cx| {
            field.set(input.into(), window, cx);
            field.disable(is_end, window, cx);
        });
        self.output.update(cx, |field, cx| field.set(output.into(), window, cx));
        cx.notify();
    }

    /// Moves the list to the one that is selected.
    fn show_name(&self) {
        if let Some(at) = self.names.iter().position(|name| Some(name) == self.wanted.as_ref()) {
            self.templates.scroll_to_item(at);
        }
    }

    fn typed_name(&self, cx: &App) -> String {
        self.name.read(cx).value().split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((curve, name)) = self.draft.take() {
            self.curve = curve;
            self.name.update(cx, |field, cx| field.set_value(name, window, cx));
            self.show_point(window, cx);
        }
    }

    /// The up and down keys in the list.
    fn step(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.names.iter().position(|name| Some(name) == self.wanted.as_ref());
        let to = match (event.keystroke.key.as_str(), at) {
            ("down", at) => at.map_or(0, |at| at + 1),
            ("up", Some(at)) if at > 0 => at - 1,
            _ => return,
        };
        cx.stop_propagation();
        if let Some(name) = self.names.get(to).cloned() {
            self.want(name, window, cx);
            self.show_name();
        }
    }

    fn is_drawn(&self) -> bool {
        self.chosen
            .as_ref()
            .is_some_and(|chosen| Curve::new(&chosen.points).points() != self.curve.points())
    }

    /// The curve was drawn or named, and nobody has saved that.
    fn is_changed(&self, cx: &App) -> bool {
        let is_named = |chosen: &Arc<Modifier>| chosen.name != self.typed_name(cx);
        self.is_drawn() || self.chosen.as_ref().is_none_or(is_named)
    }

    /// Saving would replace another curve than the one that was chosen.
    fn replaces_another(&self, cx: &App) -> bool {
        let name = self.typed_name(cx);
        self.names.contains(&name) && self.chosen.as_ref().is_none_or(|chosen| chosen.name != name)
    }

    /// Those that came with QLC+ stay as they are.
    fn is_taken(&self, cx: &App) -> bool {
        self.built_in.contains(&self.typed_name(cx))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed_name(cx);
        let modifier = Arc::new(Modifier { name, points: self.curve.points().to_vec() });
        let request = Request::SaveModifier(modifier.clone());
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        self._saves = cx.spawn_in(window, async move |this, cx| {
            // Otherwise the user was told why.
            if let Ok(Answer::Done) = answer.await {
                _ = this.update_in(cx, |this, window, cx| this.saved(modifier, window, cx));
            }
        });
    }

    fn saved(&mut self, modifier: Arc<Modifier>, window: &mut Window, cx: &mut Context<Self>) {
        // As in QLC+, channels that have this curve follow it at once.
        self.session.update(cx, |session, cx| {
            let known = session.now().show.modifiers.get(&modifier.name);
            if known.is_some_and(|known| *known != modifier) {
                let label = tr!("Change curve {name}", name = modifier.name);
                session.edit(label, vec![Command::PutModifier(modifier.clone())], cx);
            }
        });
        if let Err(at) = self.names.binary_search(&modifier.name) {
            self.names.insert(at, modifier.name.clone());
        }
        self.draft = None;
        self.wanted = Some(modifier.name.clone());
        self.show_name();
        (self.then.clone())(Done::Saved(modifier.clone()), cx);
        self.name.update(cx, |name, cx| name.set_value(modifier.name.clone(), window, cx));
        self.chosen = Some(modifier);
        cx.notify();
    }

    fn is_ready(&self, cx: &App) -> bool {
        // Until the answer is there, what is drawn is still the one before.
        let is_there = self.chosen.as_ref().map(|chosen| &chosen.name) == self.wanted.as_ref();
        self.chosen.is_some() && is_there && !self.is_changed(cx)
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (at, (input, output)) = self.curve.selected();
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "left" => self.curve.select(at.saturating_sub(1)),
            "right" => self.curve.select(at + 1),
            "up" => self.curve.put((input, output.saturating_add(1))),
            "down" => self.curve.put((input, output.saturating_sub(1))),
            "delete" | "backspace" => self.curve.remove(),
            _ => return,
        }
        cx.stop_propagation();
        self.show_point(window, cx);
    }

    /// Takes the nearest point. It is small, so beside it is close enough.
    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let plot = self.plot.get();
        let distance = |&point: &Point| {
            let (x, y) = place(point);
            let at = plot.origin + gpui_kit::point(plot.size.width * x, plot.size.height * y);
            (event.position - at).magnitude() as f32
        };
        let points = self.curve.points().iter().map(distance).enumerate();
        let nearest = points.min_by(|(_, one), (_, other)| one.total_cmp(other));
        let reach = f32::from(rems(REACH).to_pixels(window.rem_size()));
        if let Some((at, _)) = nearest.filter(|&(_, distance)| distance <= reach) {
            self.curve.select(at);
            self.is_dragging = true;
            self.show_point(window, cx);
        }
    }

    fn drag_to(
        &mut self,
        to: gpui_kit::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_dragging {
            let to = point_at(to, self.plot.get());
            self.curve.put((to.x, to.y));
            self.show_point(window, cx);
        }
    }

    /// Follows the pointer everywhere in the window while a point is held.
    fn follow_drag(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moving = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        // The window may be closed by now.
                        _ = moving.update(cx, |this, cx| this.drag_to(event.position, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        _ = this.update(cx, |this, _| this.is_dragging = false);
                    }
                });
            },
        )
        .size_0()
        .absolute()
    }

    fn plot(&self, side: Rems, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let (selected, _) = self.curve.selected();
        let handles = self.curve.points().iter().enumerate().map(|(at, &point)| {
            let (x, y) = place(point);
            let half = rems(HANDLE / 2.0);
            let is_selected = at == selected;
            div()
                .id(("curve-point", at))
                .test_support()
                .absolute()
                .left(relative(x))
                .top(relative(y))
                .ml(-half)
                .mt(-half)
                .size(rems(HANDLE))
                .rounded_full()
                .border_2()
                .border_color(look.ink)
                .bg(if is_selected { look.edit_ink } else { look.raised })
                .cursor(CursorStyle::OpenHand)
        });
        let handles: Vec<_> = handles.collect();
        let points: Vec<_> = self.curve.points().iter().map(|&point| place(point)).collect();
        let plot = self.plot.clone();
        let (line, ink) = (look.edge, look.ink);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let mut stroke = |width: Pixels, points: &[(f32, f32)], colour: Rgba| {
                let mut path = PathBuilder::stroke(width);
                for (at, &(x, y)) in points.iter().enumerate() {
                    let to = bounds.origin
                        + gpui_kit::point(bounds.size.width * x, bounds.size.height * y);
                    if at == 0 { path.move_to(to) } else { path.line_to(to) }
                }
                // A path without an area is not worth an error.
                if let Ok(path) = path.build() {
                    window.paint_path(path, colour);
                }
            };
            for quarter in [0.25, 0.5, 0.75] {
                stroke(px(1.0), &[(quarter, 0.0), (quarter, 1.0)], line);
                stroke(px(1.0), &[(0.0, quarter), (1.0, quarter)], line);
            }
            stroke(px(2.0), &points, ink);
        };
        let is_focused = self.focus.is_focused(window);
        div()
            .id("curve")
            .test_support()
            .role(Role::Group)
            .aria_label(tr!("Curve"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .size(side)
            .flex_shrink_0()
            // Half of a handle is outside of the square.
            .p_3()
            .bg(look.well)
            .rounded_md()
            .border_1()
            .border_color(if is_focused { look.edit_ink } else { look.edge })
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(
                        canvas(move |bounds, _, _| plot.set(bounds), paint).absolute().size_full(),
                    )
                    .children(handles),
            )
    }

    fn templates(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let look = colours(cx);
        let rows = self.names.iter().map(|name| {
            let is_selected = self.wanted.as_ref() == Some(name);
            let wanted = name.clone();
            h_flex()
                .id(SharedString::from(format!("curve {name}")))
                .test_support()
                .role(Role::ListBoxOption)
                .aria_label(name.clone())
                .aria_selected(is_selected)
                .h(sizes(cx).row_sm)
                .flex_shrink_0()
                .px_2()
                .cursor_pointer()
                .map(|row| match is_selected {
                    true => row.bg(look.edit_soft),
                    false => row.hover(|row| row.bg(look.hover)),
                })
                .child(div().truncate().child(name.clone()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.want(wanted.clone(), window, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        // Above the list, because it is no template.
        let draft = self.draft.as_ref().map(|(_, name)| {
            Button::new("draft")
                .label(tr!("Back to {name}, not saved", name))
                .on_click(cx.listener(|this, _, window, cx| this.restore_draft(window, cx)))
        });
        let list = v_flex()
            .id("templates")
            .test_support()
            .tab_index(0)
            .on_key_down(cx.listener(Self::step))
            .focus_visible(|list| list.border_color(look.edit_ink))
            .role(Role::ListBox)
            .aria_label(tr!("Templates"))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.templates)
            .border_1()
            .border_color(look.line)
            .rounded_md()
            .children(rows);
        v_flex().flex_1().min_h_0().gap_2().children(draft).child(list)
    }
}

impl Render for CurveEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let side = rems((room / rem).min(PLOT));
        let is_taken = self.is_taken(cx);
        let is_changed = self.is_changed(cx);
        let can_save = is_changed && !is_taken && !self.typed_name(cx).is_empty();
        let (can_add, can_remove) = (self.curve.can_add(), !self.curve.is_end());
        let tools = h_flex()
            .gap_1()
            .child(tool("add-point", QlcIcon::Add, tr!("Add a new handler"), can_add).on_click(
                cx.listener(|this, _, window, cx| {
                    this.curve.add();
                    this.show_point(window, cx);
                }),
            ))
            .child(
                tool(
                    "remove-point",
                    QlcIcon::Remove,
                    tr!("Remove the selected handler"),
                    can_remove,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.curve.remove();
                    this.show_point(window, cx);
                })),
            )
            .child(div().flex_1())
            .child(
                Button::new("save-curve")
                    .label(tr!("Save"))
                    .disabled(!can_save)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            );
        let name = self.typed_name(cx);
        let note = match is_changed {
            false => None,
            true if is_taken => Some((
                "curve-taken",
                tr!("This one came with QLC+. Choose another name.").to_owned(),
            )),
            true if self.replaces_another(cx) => {
                Some(("curve-replaces", tr!("{name} exists. Save replaces it.", name)))
            }
            true => Some(("curve-unsaved", tr!("Save the curve to use it.").to_owned())),
        };
        let note = note.map(|(id, note)| div().id(id).test_support().truncate().child(note));
        let form = v_flex()
            .flex_1()
            .min_w_0()
            .h(side)
            .gap_2()
            .child(self.templates(cx))
            .child(
                div()
                    .id("curve-name")
                    .test_support()
                    .child(Input::new(&self.name).aria_label(tr!("Name"))),
            )
            .child(div().h_5().text_sm().children(note))
            .child(self.input.clone())
            .child(self.output.clone())
            .child(tools)
            .child(Button::new("unset-curve").label(tr!("Unset modifier")).on_click(cx.listener(
                |this, _, window, cx| {
                    let then = this.then.clone();
                    window.defer(cx, move |window, cx| {
                        then(Done::Chosen(None), cx);
                        window.close_dialog(cx);
                    });
                },
            )));
        h_flex()
            .items_start()
            .gap_4()
            .child(self.plot(side, window, cx))
            .child(form)
            .child(self.follow_drag(cx))
    }
}

/// `then` is called for each thing that happens.
pub fn ask_for_curve(
    session: Entity<Session>,
    (channel, before): (String, Option<Arc<Modifier>>),
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Done, &mut App) + 'static,
) {
    let form = cx.new(|cx| CurveEditor::new(session, before, Rc::new(then), window, cx));
    let (asked, shown) = (form.clone(), form.clone());
    let ready = move |cx: &App| shown.read(cx).is_ready(cx);
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let title = tr!("Channel modifier editor: {channel}", channel);
    ask_when(title, form.clone(), (tr!("OK"), ready), width, window, cx, move |_, cx| {
        let form = asked.read(cx);
        let is_ready = form.is_ready(cx);
        if is_ready {
            let (then, chosen) = (form.then.clone(), form.chosen.clone());
            then(Done::Chosen(chosen), cx);
        }
        is_ready
    });
    let focus = form.read(cx).focus.clone();
    focus.focus(window, cx);
}
