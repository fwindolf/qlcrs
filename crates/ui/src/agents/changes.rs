//! The window with what agents have changed and want to change. It stays open beside the main window.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    Disableable as _, Icon, Sizable as _, StyledExt as _, VirtualListScrollHandle, h_flex, v_flex,
    v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{AgentState, Answer, Request};
use qlcrs_core::{FixtureId, Part, Show};
use qlcrs_language::tr;

use super::compare::{Side, looks_of};
use super::ledger::Mark;
use super::rows::{
    ItemRow, Key, Row, TaskRow, Ticks, by_change, names_of_parts, names_of_scopes, rows, shows_of,
    to_release,
};
use super::{mark_sign, words_of};
use crate::app::{Redo, Undo};
use crate::console::compare_consoles;
use crate::icons::QlcIcon;
use crate::main_key;
use crate::monitor::GoBack;
use crate::session::{Session, Status};
use crate::shared::controller::{ControlLook, controller, shows_layouts};
use crate::shared::function_rows::hint_sign;
use crate::shared::look::Look;
use crate::shared::panel::{has_panels, whole};
use crate::shared::parts::empty;
use crate::theme::{colours, sizes};

const CONTEXT: &str = "AgentChanges";
const SIZE: Size<Pixels> = size(px(920.0), px(560.0));
const SMALLEST: Size<Pixels> = size(px(640.0), px(320.0));
/// Each of the two columns that are compared.
const COLUMN: DefiniteLength = relative(0.28);

pub fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(main_key!("z"), Undo, Some(CONTEXT)),
        KeyBinding::new(main_key!("shift-z"), Redo, Some(CONTEXT)),
    ]
}

/// A controller that is shown under the mouse.
const DRAWING: Size<Pixels> = size(px(400.0), px(300.0));

/// Goes to a function or a widget in the main window.
type Open = Rc<dyn Fn(Part, &mut App)>;

pub struct Changes {
    session: Entity<Session>,
    go_back: GoBack,
    open_part: Open,
    /// What the rows were made from.
    show: Option<Arc<Show>>,
    agents: AgentState,
    looks: BTreeMap<FixtureId, Look>,
    rows: Rc<Vec<Row>>,
    ticks: Ticks,
    /// What the last request led to, and whether it failed.
    told: Option<Message>,
    scroll: VirtualListScrollHandle,
    focus: FocusHandle,
    _followed: Subscription,
}

/// Opens it. The caller keeps the window, to show it again instead of a second one.
pub fn open(
    session: Entity<Session>,
    go_back: GoBack,
    open_part: Open,
    cx: &mut App,
) -> Task<Result<AnyWindowHandle>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, SIZE, cx)),
        window_min_size: Some(SMALLEST),
        titlebar: Some(TitlebarOptions {
            title: Some(tr!("Changes by agents").into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        window.observe_window_appearance(|_, cx| crate::theme::apply(cx)).detach();
        cx.new(|cx| Changes::new(session, go_back, open_part, window, cx))
    });
    cx.spawn(async move |_| Ok(opened.await?.0))
}

impl Changes {
    fn new(
        session: Entity<Session>,
        go_back: GoBack,
        open_part: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let followed = cx.observe(&session, |this, _, cx| {
            this.follow(cx);
            cx.notify();
        });
        let mut this = Self {
            session,
            go_back,
            open_part,
            show: None,
            agents: AgentState::default(),
            looks: BTreeMap::new(),
            rows: Rc::default(),
            ticks: Ticks::default(),
            told: None,
            scroll: VirtualListScrollHandle::new(),
            focus,
            _followed: followed,
        };
        this.follow(cx);
        this
    }

    fn is_undone(&self, task: u64, cx: &App) -> bool {
        let tasks = &self.session.read(cx).now().agents.tasks;
        tasks.get(&task).is_some_and(|info| info.is_undone)
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let now = session.now();
        let is_same_show = self.show.as_ref().is_some_and(|show| Arc::ptr_eq(show, &now.show));
        if is_same_show && self.agents == now.agents {
            return;
        }
        if !is_same_show {
            self.looks = looks_of(&now.show);
            self.show = Some(now.show.clone());
        }
        self.agents = now.agents.clone();
        self.ticks.follow(now);
        // What stayed of a task is no news any more once the task is back or the rest is gone, too.
        let is_old = |told: &Message| {
            told.task.is_some_and(|task| {
                now.agents.tasks.get(&task).is_none_or(|info| info.has_left || !info.is_undone)
            })
        };
        self.told = self.told.take().filter(|told| !is_old(told));
        self.rows = Rc::new(rows(now, &session.agents, &self.looks));
    }

    /// Asks for one thing after the other. The first that is refused is told.
    fn ask(&mut self, requests: Vec<Request>, cx: &mut Context<Self>) {
        self.told = None;
        let undone = requests.iter().find_map(|request| match request {
            Request::UndoTask(task) => Some(*task),
            _ => None,
        });
        let answers: Vec<_> = self.session.update(cx, |session, cx| {
            requests.into_iter().map(|request| session.question_from_window(request, cx)).collect()
        });
        cx.spawn(async move |this, cx| {
            let mut told = None;
            for answer in answers {
                match answer.await {
                    Ok(Answer::TaskUndone { kept }) if !kept.is_empty() => {
                        told = told.or(Some(Told::Kept(kept)));
                    }
                    Ok(_) => {}
                    Err(error) => told = Some(Told::Failed(error)),
                }
            }
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.told = told.map(|told| match told {
                    Told::Failed(text) => Message { is_failure: true, text, task: None },
                    Told::Kept(kept) => Message {
                        is_failure: false,
                        text: this.about_kept(&kept, cx),
                        // If nothing could be undone, the task is not gone from the list either.
                        task: undone.filter(|task| this.is_undone(*task, cx)),
                    },
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn about_kept(&self, kept: &BTreeSet<Part>, cx: &App) -> String {
        let names = names_of_parts(&self.session.read(cx).now().show, kept);
        tr!("These stay, because they were changed again since: {names}", names)
    }

    fn decide(&mut self, decide: impl Fn(Chosen) -> Request, cx: &mut Context<Self>) {
        let chosen = by_change(self.session.read(cx).now(), &self.ticks.chosen);
        self.ask(chosen.into_iter().map(decide).collect(), cx);
    }

    fn accept(&mut self, always: bool, cx: &mut Context<Self>) {
        self.decide(|(change, parts)| Request::AcceptChange { change, parts, always }, cx);
    }

    fn undo(&mut self, request: Request, cx: &mut Context<Self>) {
        let go_back = self.go_back.clone();
        // The main window may ask this one for something.
        cx.defer(move |cx| go_back(request, cx));
    }

    fn can_decide(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        session.status == Status::Connected && !session.now().live.operating
    }

    fn titles(&self, cx: &App) -> impl IntoElement + use<> {
        let title = |text: &'static str| div().min_w_0().truncate().child(text);
        h_flex()
            .h(sizes(cx).row)
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .border_b_1()
            .border_color(colours(cx).line)
            .bg(colours(cx).surface)
            .text_sm()
            .text_color(colours(cx).ink_muted)
            .child(title(tr!("Name")).flex_1())
            .child(title(tr!("Before")).w(COLUMN))
            .child(title(tr!("After")).w(COLUMN))
            // As wide as the button in the rows.
            .child(div().w(sizes(cx).control_sm).flex_shrink_0())
    }

    fn row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let line = h_flex().w_full().h(sizes(cx).row).px_4().gap_2();
        match row {
            Row::Waiting => line.child(heading(tr!("Waiting for you"))).into_any_element(),
            Row::Made => line.child(heading(tr!("Already made"))).into_any_element(),
            Row::Task(task) => self.task(line, task, cx).into_any_element(),
            Row::Item(item) => self.item(line, index, item, cx).into_any_element(),
        }
    }

    fn tick(
        &self,
        id: SharedString,
        name: String,
        keys: &BTreeSet<Key>,
        cx: &mut Context<Self>,
    ) -> Checkbox {
        let on = keys.iter().filter(|key| self.ticks.chosen.contains(*key)).count();
        let is_all = on == keys.len();
        let keys = keys.clone();
        Checkbox::new(id)
            .accessibility_label(name)
            .checked(is_all)
            .indeterminate(on > 0 && !is_all)
            .on_change(cx.listener(move |this, _: &bool, _, cx| {
                this.ticks.set(&keys, !is_all);
                cx.notify();
            }))
    }

    fn task(&self, line: Div, task: &TaskRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let number = task.number;
        let id = match task.waiting {
            Some(_) => ("waiting-task", number as usize),
            None => ("made-task", number as usize),
        };
        let about = task.name.clone();
        let tick = task.waiting.as_ref().map(|keys| {
            self.tick(format!("tick-task-{number}").into(), task.name.to_string(), keys, cx)
        });
        let is_designing = self.can_decide(cx);
        let undo = task.waiting.is_none().then(|| {
            Button::new(SharedString::from(format!("undo-task-{number}")))
                .small()
                .icon(IconName::Undo2)
                .label(tr!("Undo {count}", count = task.made))
                .tooltip(match is_designing {
                    true => tr!("Undo all changes of this task, and reject what waits of it"),
                    false => tr!("In design mode only"),
                })
                .disabled(!is_designing)
                .on_click(once(cx, move |this, cx| {
                    this.ask(vec![Request::UndoTask(number)], cx);
                }))
        });
        let (waits, name) = (task.waiting.is_some(), task.name.clone());
        let on_console = task.is_on_console.then(|| {
            let kind = if waits { "waiting" } else { "made" };
            let button = Button::new(SharedString::from(format!("console-{kind}-{number}")));
            button
                .small()
                .child(QlcIcon::Console.image())
                .accessibility_label(tr!("Show the console before and after"))
                .tooltip(tr!("Show the console before and after"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let session = this.session.read(cx);
                    let shows = shows_of(session.now(), &session.agents, number, waits);
                    compare_consoles(name.clone(), shows, window, cx);
                }))
        });
        line.id(id)
            .test_support()
            .bg(if has_panels(cx) { colours(cx).hover } else { colours(cx).ground })
            .children(tick)
            .child(
                // Not on the row, which would hide the tooltips of its buttons.
                div()
                    .id("task-name")
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(task.name.clone())
                    .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(colours(cx).ink_muted)
                    .child(task.sum.clone()),
            )
            .children(on_console)
            .children(undo)
    }

    fn item(
        &self,
        line: Div,
        index: usize,
        item: &ItemRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (number, part) = (item.task, &item.part);
        let tick = item.key.clone().map(|key| {
            let id = format!("tick-{}-{part}", key.0);
            self.tick(id.into(), item.name.to_string(), &BTreeSet::from([key]), cx)
        });
        let mark = Mark { does: item.does, waits: item.waits };
        let along = item.waits && item.key.is_none();
        let name = div().min_w_0().truncate().child(item.name.clone());
        let about: SharedString = match along {
            true => tr!("{name}, goes along with the rest", name = item.name).into(),
            false => format!("{}, {}", item.name, words_of(mark)).into(),
        };
        let first = h_flex()
            .id(("about-item", index))
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(match tick {
                Some(tick) => tick.into_any_element(),
                // In line with those that have a tick.
                None => div().size_4().flex_shrink_0().into_any_element(),
            })
            .child(mark_sign(mark, cx))
            .children(item.icon.map(QlcIcon::image))
            .child(name)
            .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx));
        let [before, after] = &item.sides;
        let show = item.is_there.then(|| {
            let part = part.clone();
            let name = tr!("Open in the main window");
            Button::new(("show-part", index))
                .ghost()
                .xsmall()
                .icon(IconName::ArrowRight)
                .tooltip(name)
                .accessibility_label(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let show = this.open_part.clone();
                    // The main window may ask this one for something.
                    let part = part.clone();
                    cx.defer(move |cx| show(part, cx));
                }))
        });
        let kind = if item.waits { "waiting" } else { "made" };
        let words = match before.text.is_empty() && after.text.is_empty() {
            true => format!("{}, {}", item.name, words_of(mark)),
            false => tr!(
                "{name}, before: {before}, after: {after}",
                name = item.name,
                before = before.text,
                after = after.text
            ),
        };
        line.id(SharedString::from(format!("{kind}-{number}-{part}")))
            .test_support()
            .role(Role::ListItem)
            .aria_label(words)
            .when(!has_panels(cx), |line| line.border_b_1().border_color(colours(cx).line))
            .child(first)
            .child(
                side(("before", index), &item.sides, 0, cx)
                    .w(COLUMN)
                    .text_color(colours(cx).ink_muted),
            )
            .child(side(("after", index), &item.sides, 1, cx).w(COLUMN))
            .child(div().w(sizes(cx).control_sm).flex_shrink_0().children(show))
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = self.session.read(cx);
        let count = self.ticks.chosen.len();
        let can = count > 0 && self.can_decide(cx);
        let released = to_release(session.now(), &self.ticks.chosen);
        let released = released.map(|it| names_of_scopes(&session.now().show, &it));
        let why = session.now().live.operating.then(|| tr!("In design mode only"));
        let button = |id, label| {
            Button::new(id).label(label).disabled(!can).when_some(why, |it, why| it.tooltip(why))
        };
        let always = released.map(|names| {
            button("accept-always", tr!("Accept & always allow").to_owned())
                .when(why.is_none(), |button| {
                    button.tooltip(tr!("Agents do not ask again for: {names}", names))
                })
                .on_click(once(cx, |this, cx| this.accept(true, cx)))
        });
        h_flex()
            .h(sizes(cx).bar)
            .flex_shrink_0()
            .px_4()
            .gap_2()
            .map(|footer| match has_panels(cx) {
                true => footer.rounded(sizes(cx).radius_page),
                false => footer.border_t_1().border_color(colours(cx).line),
            })
            .bg(colours(cx).surface)
            .child(
                button(
                    "reject",
                    match count {
                        0 => tr!("Reject").to_owned(),
                        _ => tr!("Reject {count}", count),
                    },
                )
                .on_click(once(cx, |this, cx| {
                    this.decide(|(change, parts)| Request::RejectChange { change, parts }, cx);
                })),
            )
            .child(div().flex_1())
            .children(always)
            .child(
                button(
                    "accept",
                    match count {
                        0 => tr!("Accept").to_owned(),
                        _ => tr!("Accept {count}", count),
                    },
                )
                .primary()
                .on_click(once(cx, |this, cx| this.accept(false, cx))),
            )
    }

    fn told(&self, cx: &mut Context<Self>) -> Option<Div> {
        let is_lost = self.session.read(cx).status != Status::Connected;
        let (is_failure, text) = match (is_lost, &self.told) {
            (true, _) => (true, tr!("No connection to QLCrs. Trying again.").to_owned()),
            (false, told) => told.as_ref().map(|told| (told.is_failure, told.text.clone()))?,
        };
        let colours = colours(cx);
        let (back, ink) = match is_failure {
            true => (colours.danger_soft, colours.danger_ink),
            false => (colours.raised, colours.ink),
        };
        let close = (!is_lost).then(|| {
            let close = Button::new("dismiss").small().ghost().icon(IconName::X);
            close.tooltip(tr!("Close")).on_click(cx.listener(|this, _, _, cx| {
                this.told = None;
                cx.notify();
            }))
        });
        Some(
            h_flex()
                .flex_shrink_0()
                .map(|told| match has_panels(cx) {
                    true => told.rounded(sizes(cx).radius_page),
                    false => told.border_t_1().border_color(colours.line),
                })
                .px_4()
                .py_2()
                .gap_3()
                .text_sm()
                .bg(back)
                .child(Icon::new(IconName::TriangleAlert).small().text_color(ink))
                .child(
                    div()
                        .id("told")
                        .test_support()
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .flex_1()
                        .min_w_0()
                        .child(text),
                )
                .children(close),
        )
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.rows.is_empty() {
            return empty(tr!("No changes by agents"), None, cx).into_any_element();
        }
        let height = sizes(cx).row.to_pixels(window.rem_size());
        let heights = Rc::new(vec![size(px(0.0), height); self.rows.len()]);
        let rows = self.rows.clone();
        let list = v_virtual_list(cx.entity(), "changes", heights, move |this, range, _, cx| {
            range.map(|index| this.row(index, &rows[index], cx)).collect::<Vec<_>>()
        });
        let list = list.track_scroll(&self.scroll).size_full();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(list)
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }
}

type Chosen = (qlcrs_api::ChangeRef, BTreeSet<Part>);

/// What stands above the buttons until it is closed.
struct Message {
    is_failure: bool,
    text: String,
    /// The task that something stayed of.
    task: Option<u64>,
}

/// For buttons after which the list moves, so that the second click of a double click would hit something else.
fn once<A: Fn(&mut Changes, &mut Context<Changes>) + 'static>(
    cx: &Context<Changes>,
    act: A,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<A> {
    let this = cx.weak_entity();
    move |event, _, cx| {
        if event.click_count() <= 1 {
            _ = this.update(cx, |this, cx| act(this, cx));
        }
    }
}

enum Told {
    Failed(String),
    Kept(BTreeSet<Part>),
}

fn heading(text: &'static str) -> Div {
    div().text_lg().font_semibold().child(text)
}

/// One of the two sides: a colour where there is one, and otherwise words. Under the mouse it shows both.
pub fn side(id: impl Into<ElementId>, sides: &[Side; 2], index: usize, cx: &App) -> Stateful<Div> {
    let side = &sides[index];
    let sign = hint_sign(&side.hint, cx).filter(|_| side.has_colours());
    let has_drawing = shows_layouts(cx) && sides.iter().any(|side| side.drawing.is_some());
    let has_picture = has_drawing && side.drawing.is_some();
    let has_text = sides.iter().any(|side| !side.text.is_empty());
    let both = Rc::new(sides.clone());
    h_flex()
        .id(id)
        .min_w_0()
        .gap_2()
        .text_sm()
        .children(sign)
        .when(has_picture, |line| line.child(Icon::new(IconName::Eye).small().flex_shrink_0()))
        .child(div().min_w_0().truncate().child(SharedString::from(side.text.clone())))
        .when(has_text || has_drawing, |line| {
            line.tooltip(move |window, cx| {
                let both = both.clone();
                let most = picture_size(window, &both);
                Tooltip::element(move |_, cx| both_sides(&both, most, has_drawing, cx))
                    .build(window, cx)
            })
        })
}

/// So that the pictures of both sides fit into the window.
fn picture_size(window: &Window, sides: &[Side; 2]) -> Size<Pixels> {
    let count = sides.iter().filter(|side| side.drawing.is_some()).count().max(1);
    let room = window.viewport_size();
    let width = (room.width - px(64.0)) / count as f32;
    size(width.min(DRAWING.width), (room.height - px(112.0)).min(DRAWING.height))
}

fn both_sides(sides: &[Side; 2], most: Size<Pixels>, has_drawing: bool, cx: &App) -> Div {
    let titles = [tr!("Before"), tr!("After")];
    let sides = sides.iter().zip(titles).enumerate().map(|(index, (side, title))| {
        let drawing = side.drawing.as_ref().filter(|_| has_drawing).map(|drawing| {
            let look = |channel| ControlLook {
                is_used: drawing.changed.contains(&channel),
                ..ControlLook::default()
            };
            let id = format!("drawing-{index}");
            controller(&id, &drawing.layout, &drawing.profile, most, &look, cx)
        });
        let title = div().text_color(colours(cx).ink_muted).child(title);
        // The picture takes what room it gets.
        let width = side.drawing.as_ref().filter(|_| has_drawing).map(|drawing| {
            let [width, height] = drawing.layout.size;
            most.width.min(most.height * (width / height))
        });
        // Also without words, so that both pictures start at the same height.
        let text = div().min_h(rems(1.25)).child(side.text.clone());
        let column = v_flex().gap_1().max_w(DRAWING.width).child(title).child(text);
        column.when_some(width, |column, width| column.w(width)).children(drawing)
    });
    h_flex().items_start().gap_4().children(sides)
}

impl Render for Changes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (look, sizes) = (*colours(cx), *sizes(cx));
        let has_panels = has_panels(cx);
        let has_rows = !self.rows.is_empty();
        let titles = has_rows.then(|| self.titles(cx));
        let list = v_flex().size_full().children(titles).child(self.list(window, cx));
        v_flex()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(Request::Undo, cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.undo(Request::Redo, cx)))
            .size_full()
            .bg(if has_panels { look.page } else { look.surface })
            .text_color(look.ink)
            .p(sizes.page_gap)
            .gap(sizes.page_gap)
            .child(div().flex_1().min_h_0().child(whole(list, cx)))
            .children(self.told(cx))
            // Without anything to decide it stays, too, or the list would move below the pointer.
            .when(!self.rows.is_empty(), |view| view.child(self.footer(cx)))
    }
}
