//! Draws the animation widgets of the console, which change an RGB matrix, and lets the mouse use them.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::Select;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_core::{
    Command, DeskAction, FunctionKind, MATRIX_COLOURS, MatrixAction, MatrixControl, MatrixPart,
    MatrixPicture, MatrixSetting, MatrixState, MatrixWidget, PatternRef, Primary, Show, Widget,
    WidgetId, WidgetKind, WidgetState,
};
use qlcrs_language::tr;

use super::Console;
use super::fade::Fader;
use super::go::opens_colours;
use super::widgets::{Around, rim};
use crate::session::Session;
use crate::shared::choice::{ManyChoices, many_choices, show};
use crate::shared::parts::number;
use crate::shared::patterns::{self, entry};
use crate::shared::scaled::unit;
use crate::theme::{colours, readable_on, sizes};

/// How high its buttons are, and how wide those with a colour.
const HEIGHT: f32 = 36.0;
const WIDTH: f32 = 36.0;
/// The most room for the name of a pattern, as in QLC+.
const NAME: f32 = 80.0;

pub(super) fn lamp(part: Primary) -> (u32, &'static str) {
    match part {
        Primary::Red => (0xff_0000, tr!("Red")),
        Primary::Green => (0x00_ff00, tr!("Green")),
        Primary::Blue => (0x00_00ff, tr!("Blue")),
    }
}

/// A pattern with its settings, such as `Fill (Right, 2)`.
pub(super) fn title_of(pattern: &PatternRef, settings: impl Iterator<Item = String>) -> String {
    let settings = settings.collect::<Vec<_>>().join(", ");
    match pattern {
        PatternRef::Text(text) => text.text.clone(),
        _ if settings.is_empty() => patterns::name_of(pattern).into(),
        _ => format!("{} ({settings})", patterns::name_of(pattern)),
    }
}

fn name_of(setting: &MatrixSetting) -> String {
    match setting {
        MatrixSetting::Colour(index, Some(_)) => tr!("Color {number}", number = index + 1),
        MatrixSetting::Colour(index, None) => tr!("Color {number} Reset", number = index + 1),
        MatrixSetting::Knob(index, part) => {
            tr!("Color {number} {lamp} component", number = index + 1, lamp = lamp(*part).1)
        }
        MatrixSetting::Pattern(pattern, settings) => title_of(pattern, settings.values().cloned()),
    }
}

impl Console {
    pub(super) fn draw_animation(
        &self,
        id: WidgetId,
        widget: &Widget,
        matrix: &MatrixWidget,
        around: &Around,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let own = around.inside(&widget.style, true);
        let state = match self.session.read(cx).now().desk.get(&id) {
            Some(WidgetState::Matrix(state)) => state.clone(),
            _ => MatrixState {
                value: 0,
                colours: Vec::new(),
                pattern: PatternRef::Plain,
                on: Default::default(),
            },
        };
        let works = self.operating && own.enabled;
        let has = |part| matrix.parts.contains(&part);
        let fader = has(MatrixPart::Fader).then(|| {
            let value = self.faded(id, state.value);
            v_flex()
                .id(("animation-fader", id.0 as usize))
                .test_support()
                .role(Role::Slider)
                .aria_label(tr!("Intensity"))
                .aria_numeric_value(f64::from(value))
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(255.0)
                .w(unit(32.0))
                .h_full()
                .flex_shrink_0()
                .child(self.fader_track(id, f32::from(value) / 255.0, &own, cx))
                .when(works, |fader| self.with_fade(fader, id, value, cx))
        });
        let this = cx.weak_entity();
        let pickers = (0..MATRIX_COLOURS).filter(|index| has(MatrixPart::Colour(*index)));
        let pickers = pickers.map(|index| {
            let this = this.clone();
            ColourButton {
                key: format!("animation-colour-{}-{index}", id.0).into(),
                index,
                colour: state.colours.get(usize::from(index)).copied().flatten(),
                works,
                pick: Rc::new(move |colour, cx| {
                    let action = MatrixAction::Colour(index, Some(colour));
                    _ = this.update(cx, |this, cx| {
                        this.use_widget(DeskAction::Matrix(id, action), cx);
                    });
                }),
            }
        });
        let pickers: Vec<_> = pickers.collect();
        let choice = has(MatrixPart::Patterns).then(|| PatternBox {
            id,
            session: self.session.clone(),
            console: cx.weak_entity(),
            works,
        });
        let controls = (0..).zip(&matrix.controls).map(|(number, control)| {
            self.animation_control((id, number), control, &state, (works, &own), cx)
        });
        let controls: Vec<_> = controls.collect();
        let caption = has(MatrixPart::Caption).then(|| {
            let text = SharedString::from(widget.caption.replace('\n', " "));
            div().w_full().flex_shrink_0().text_center().truncate().child(text)
        });
        self.base(id, widget, &own, cx)
            .test_support()
            .role(Role::Group)
            .aria_label(widget.caption.clone())
            .child(
                h_flex()
                    .size_full()
                    .items_stretch()
                    .p(unit(4.0))
                    .gap(unit(4.0))
                    .children(fader)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(unit(4.0))
                            .children(caption)
                            .when(!pickers.is_empty(), |all| {
                                all.child(h_flex().flex_shrink_0().gap(unit(2.0)).children(pickers))
                            })
                            .children(choice)
                            .child(h_flex().flex_wrap().gap(unit(4.0)).children(controls)),
                    ),
            )
            .children(rim(widget, &own))
            .into_any_element()
    }

    /// A button or knob that the user added.
    fn animation_control(
        &self,
        (id, place): (WidgetId, u16),
        control: &MatrixControl,
        state: &MatrixState,
        (works, own): (bool, &Around),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = name_of(&control.sets);
        let key = SharedString::from(format!("animation-control-{}-{place}", id.0));
        if let MatrixSetting::Knob(index, part) = control.sets {
            let fader = Fader { widget: id, knob: Some(place) };
            let value = self.faded(fader, state.knob(index, part));
            let fill = rgb(lamp(part).0);
            let tip = name.clone();
            return div()
                .id(key)
                .test_support()
                .role(Role::Slider)
                .aria_label(name)
                .aria_numeric_value(f64::from(value))
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(255.0)
                .relative()
                .flex()
                .flex_col()
                .size(unit(WIDTH))
                .child(self.knob(f32::from(value) / 255.0, false, Some(fill), own, cx))
                .child(
                    // In the gap of the arc, because the knobs of all colours look the same.
                    div()
                        .absolute()
                        .bottom(unit(-3.0))
                        .w_full()
                        .text_center()
                        .text_size(unit(10.0))
                        .child(number((index + 1).to_string())),
                )
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .when(works, |knob| self.with_fade(knob, fader, value, cx))
                .into_any_element();
        }
        let look = colours(cx);
        let is_on = state.on.contains(&place);
        let (label, colour) = match &control.sets {
            MatrixSetting::Colour(index, Some(colour)) => {
                ((index + 1).to_string(), Some(rgb(*colour)))
            }
            _ => (name.clone(), None),
        };
        let (fill, ink) = match colour {
            Some(colour) => (colour, readable_on(colour)),
            None if is_on => (look.edit_soft, look.edit_ink),
            None => (look.raised, look.ink),
        };
        // Also under the pointer, where the kit would paint the button grey.
        let paint = ButtonCustomVariant::new(cx)
            .color(fill.into())
            .foreground(ink.into())
            .hover(fill.into())
            .active(fill.into());
        let button = Button::new(key)
            .custom(paint)
            .small()
            .h(unit(HEIGHT))
            .px(unit(4.0))
            .border_1()
            .border_color(look.edge)
            .toggled(is_on)
            .map(|button| match colour {
                Some(_) => button.w(unit(WIDTH)),
                None => button.max_w(unit(NAME)),
            })
            .bg(fill)
            .text_color(ink)
            .child(div().min_w_0().truncate().child(label))
            .accessibility_label(name.clone())
            .tooltip(name)
            .disabled(!works)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.use_widget(DeskAction::Matrix(id, MatrixAction::Press(place)), cx);
            }));
        // Above the button, because the kit takes the button's own border away under the pointer.
        // The line inside keeps it visible on any colour.
        let round = sizes(cx).radius_sm;
        let ring = div().absolute().inset_0().rounded(round).border_2().border_color(look.edit_ink);
        let ring = ring.child(div().size_full().rounded(round).border_1().border_color(ink));
        div()
            .relative()
            .child(button)
            .when(is_on, |button| button.child(ring))
            .when(!works, |button| button.opacity(0.5))
            .into_any_element()
    }
}

type Pick = Rc<dyn Fn(u32, &mut App)>;

/// Shows a colour of the matrix and changes it.
#[derive(IntoElement)]
struct ColourButton {
    key: SharedString,
    index: u8,
    colour: Option<u32>,
    works: bool,
    pick: Pick,
}

impl RenderOnce for ColourButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { key, index, colour, works, pick } = self;
        let name = match colour {
            Some(_) => tr!("Color {number}", number = index + 1),
            None => tr!("Color {number}: none", number = index + 1),
        };
        let sign = div().w_full().h(unit(HEIGHT - 8.0)).rounded(sizes(cx).radius_sm);
        let sign = sign.when_some(colour, |sign, colour| {
            sign.bg(rgb(colour)).border_1().border_color(colours(cx).edge)
        });
        let button = Button::new(key.clone()).outline().w_full().h(unit(HEIGHT)).px(unit(3.0));
        let button = button.accessibility_label(name.clone()).tooltip(name).child(sign);
        let around = div().flex_1().min_w_0().max_w(unit(48.0));
        if works {
            around.child(opens_colours(key, button, colour, window, cx, move |it, cx| pick(it, cx)))
        } else {
            around.child(button.disabled(true))
        }
    }
}

/// Makes a [`PatternChoice`] the first time that the widget is drawn.
#[derive(IntoElement)]
struct PatternBox {
    id: WidgetId,
    session: Entity<Session>,
    console: WeakEntity<Console>,
    works: bool,
}

impl RenderOnce for PatternBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, session, console, works } = self;
        let choice = window.use_keyed_state(("animation-pattern-of", id.0 as usize), cx, {
            |window, cx| PatternChoice::new(session, console, id, window, cx)
        });
        choice.update(cx, |choice, cx| {
            if choice.works != works {
                choice.works = works;
                cx.notify();
            }
        });
        choice
    }
}

/// Shows the pattern of the matrix and changes it.
struct PatternChoice {
    session: Entity<Session>,
    console: WeakEntity<Console>,
    id: WidgetId,
    works: bool,
    field: Entity<ManyChoices<PatternRef>>,
    /// The names of all patterns that come with QLC+. `None` until the engine has answered.
    library: Option<Vec<String>>,
    asking: Option<Task<()>>,
    /// Reads the script of a pattern that was chosen.
    reading: Option<Task<()>>,
    /// What the list was made from, and whether it has the picture of the matrix.
    listed: Option<(Arc<Show>, bool)>,
    _heard: [Subscription; 2],
}

impl PatternChoice {
    fn new(
        session: Entity<Session>,
        console: WeakEntity<Console>,
        id: WidgetId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (field, chosen) =
            many_choices(Vec::new(), window, cx, |this: &mut Self, pattern, window, cx| {
                this.take(pattern, window, cx);
            });
        let changed = cx.observe_in(&session, window, |this, _, window, cx| {
            this.follow(window, cx);
        });
        let mut this = Self {
            session,
            console,
            id,
            works: false,
            field,
            library: None,
            asking: None,
            reading: None,
            listed: None,
            _heard: [chosen, changed],
        };
        this.follow(window, cx);
        this
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Asks again until there is an answer, because the engine may be away.
        if self.library.is_none() && self.asking.is_none() {
            let names = patterns::names(&self.session, cx);
            self.asking = Some(cx.spawn_in(window, async move |this, cx| {
                let names = names.await;
                // The widget may be gone by now.
                _ = this.update_in(cx, |this, window, cx| {
                    this.asking = None;
                    if names.is_some() {
                        (this.library, this.listed) = (names, None);
                        this.follow(window, cx);
                    }
                });
            }));
        }
        let now = self.session.read(cx).now();
        let all = now.show.clone();
        let pattern = match now.desk.get(&self.id) {
            Some(WidgetState::Matrix(state)) => entry(&state.pattern),
            _ => return,
        };
        let picture = PatternRef::Picture(MatrixPicture::default());
        let has_picture = pattern == picture || own_of(&all, self.id, &picture).is_some();
        let is_listed = |(before, had_picture): &(Arc<Show>, bool)| {
            *had_picture == has_picture
                && (Arc::ptr_eq(before, &all) || before.scripts == all.scripts)
        };
        if !self.listed.as_ref().is_some_and(is_listed) {
            let mut entries = patterns::all(&all, self.library.as_ref());
            // The widget cannot ask for a file.
            entries.retain(|choice| has_picture || choice.value != picture);
            let items = SearchableVec::new(entries);
            self.field.update(cx, |field, cx| field.set_items(items, window, cx));
        }
        self.listed = Some((all, has_picture));
        show(&self.field, &pattern, window, cx);
    }

    fn take(&mut self, pattern: PatternRef, window: &mut Window, cx: &mut Context<Self>) {
        // The letters are for the show again.
        _ = self.console.update(cx, |console, cx| console.focus.focus(window, cx));
        let all = self.session.read(cx).now().show.clone();
        let pattern = own_of(&all, self.id, &pattern).unwrap_or(pattern);
        let new = match &pattern {
            PatternRef::Script(name) if !all.scripts.contains_key(name) => name.clone(),
            _ => {
                self.reading = None;
                return self.send(pattern, cx);
            }
        };
        let session = self.session.clone();
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let script = patterns::script(&session, &new, cx).await;
            // The widget may be gone by now.
            _ = this.update_in(cx, |this, window, cx| {
                // Without a script, the matrix keeps the pattern that it has.
                let Some(script) = script else { return this.follow(window, cx) };
                // The engine only plays scripts that are in the show.
                let label = tr!("Add the pattern {new}", new);
                let commands = vec![Command::PutScript(new, script)];
                this.session.update(cx, |session, cx| session.edit(label, commands, cx));
                this.send(pattern, cx);
            });
        }));
    }

    fn send(&self, pattern: PatternRef, cx: &mut Context<Self>) {
        let action = DeskAction::Matrix(self.id, MatrixAction::Pattern(pattern));
        _ = self.console.update(cx, |console, cx| console.use_widget(action, cx));
    }
}

/// The text or the picture that the matrix has in the show, when it gets that kind of pattern back.
fn own_of(all: &Show, widget: WidgetId, chosen: &PatternRef) -> Option<PatternRef> {
    let WidgetKind::Matrix(MatrixWidget { function, .. }) = &all.console.get(&widget)?.kind else {
        return None;
    };
    let FunctionKind::Matrix(matrix) = &all.functions.get(&(*function)?)?.kind else { return None };
    (entry(&matrix.pattern) == *chosen).then(|| matrix.pattern.clone())
}

impl Render for PatternChoice {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let field = Select::new(&self.field)
            .search_placeholder(tr!("Search"))
            .small()
            .accessibility_label(tr!("Pattern"));
        let element = div().id(("animation-pattern", self.id.0 as usize)).test_support();
        element.w_full().flex_shrink_0().child(field.disabled(!self.works))
    }
}
