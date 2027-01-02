//! Finds functions, widgets and fixtures of the whole show by their names, in the modern look.

use std::ops::Range;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::tab::TabBar;
use qlcrs_core::{FunctionId, Part, Show, Widget, WidgetKind};

use super::*;
use crate::console::{kind_name, names};
use crate::shared::function_rows::search_hint;
use crate::shared::function_tree::{FunctionSearch, kind_of};
use crate::shared::parts::address_of;
use crate::shared::tree::fits;
use crate::shared::trigger::names_of;
use crate::theme::colours;

const CONTEXT_OF_FINDER: &str = "Finder";
const WIDTH: Rems = rems(46.0);
/// So many lines are in sight.
const LINES: f32 = 12.0;
/// The field, the keys and the margins of the dialog.
const AROUND: Rems = rems(9.0);

actions!(finder, [Next, Previous, NextKind, PreviousKind, Open, Run]);

pub(super) fn bindings() -> Vec<KeyBinding> {
    let typing = format!("{CONTEXT_OF_FINDER} > Input");
    let place = Some(typing.as_str());
    vec![
        KeyBinding::new("down", Next, place),
        KeyBinding::new("up", Previous, place),
        KeyBinding::new("tab", NextKind, place),
        KeyBinding::new("shift-tab", PreviousKind, place),
        KeyBinding::new("enter", Open, place),
        KeyBinding::new(main_key!("enter"), Run, place),
    ]
}

/// What the tabs narrow it to.
const KINDS: [&str; 4] =
    [text!("All"), text!("Functions"), text!("Virtual Console"), text!("Fixtures")];

#[derive(Clone)]
enum Line {
    /// What the next ones are.
    Title(&'static str),
    Found(Found),
}

#[derive(Clone)]
struct Found {
    part: Part,
    icon: QlcIcon,
    name: SharedString,
    /// Where it is.
    place: SharedString,
}

/// The best ones first: those whose name starts with what is searched.
fn sorted(mut found: Vec<Found>, search: &str) -> Vec<Found> {
    let search = search.trim().to_lowercase();
    found.sort_by_cached_key(|it| {
        let name = it.name.to_lowercase();
        (!name.starts_with(&search), name)
    });
    found
}

fn functions(show: &Show, search: &str) -> Vec<Found> {
    let search = FunctionSearch::new(show, search);
    let fitting = show.functions.iter();
    let fitting = fitting.filter(|(id, it)| !it.hidden && search.finds(**id, &it.name));
    let found = fitting.map(|(&id, function)| Found {
        part: Part::Function(id),
        icon: kind_of(&function.kind).icon,
        name: function.name.clone().into(),
        place: function.folder.clone().into(),
    });
    sorted(found.collect(), &search.words)
}

/// What it is called, or what it does.
fn name_of(show: &Show, widget: &Widget) -> Option<String> {
    let caption = widget.caption.trim();
    if !caption.is_empty() {
        return Some(caption.into());
    }
    Some(show.functions.get(&widget.function()?)?.name.clone())
}

fn widgets(show: &Show, search: &str) -> Vec<Found> {
    let found = show.console.iter().filter_map(|(&id, widget)| {
        let name = name_of(show, widget).filter(|name| fits(name, search))?;
        let pad = match &widget.kind {
            WidgetKind::Button(button) => button.trigger.control,
            _ => None,
        };
        let around = widget.parent.map(|parent| names(show, &[parent]));
        let pad = pad.map(|pad| names_of(show, Some(pad)).1);
        let kind = kind_name(&widget.kind).to_owned();
        let place: Vec<_> = [Some(kind), around, pad].into_iter().flatten().collect();
        Some(Found {
            part: Part::Widget(id),
            icon: QlcIcon::Console,
            name: name.into(),
            place: place.join(", ").into(),
        })
    });
    sorted(found.collect(), search)
}

fn fixtures(show: &Show, search: &str) -> Vec<Found> {
    let fitting = show.fixtures.iter().filter(|(_, fixture)| fits(&fixture.name, search));
    let found = fitting.map(|(&id, fixture)| Found {
        part: Part::Fixture(id),
        icon: QlcIcon::Fixture,
        name: fixture.name.clone().into(),
        place: address_of(fixture).into(),
    });
    sorted(found.collect(), search)
}

fn lines(show: &Show, search: &str, kind: usize) -> Vec<Line> {
    type Search = fn(&Show, &str) -> Vec<Found>;
    let all: [Search; 3] = [functions, widgets, fixtures];
    let wanted = all.iter().zip(&KINDS[1..]).enumerate();
    let wanted = wanted.filter(|(index, _)| kind == 0 || kind == index + 1);
    let lines = wanted.flat_map(|(_, (find, title))| {
        let found = find(show, search);
        let title = (!found.is_empty()).then_some(Line::Title(title));
        title.into_iter().chain(found.into_iter().map(Line::Found))
    });
    lines.collect()
}

struct Finder {
    app: WeakEntity<App>,
    session: Entity<Session>,
    search: Entity<InputState>,
    /// Of [`KINDS`].
    kind: usize,
    lines: Rc<[Line]>,
    /// The line that the keys are for. Never a title.
    chosen: usize,
    scroll: UniformListScrollHandle,
}

impl Finder {
    fn new(
        app: WeakEntity<App>,
        session: Entity<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        // What runs is shown.
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        let scroll = UniformListScrollHandle::new();
        let mut this =
            Self { app, session, search, kind: 0, lines: Rc::default(), chosen: 0, scroll };
        this.list(cx);
        this
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let show = &self.session.read(cx).now().show;
        self.lines = lines(show, &self.search.read(cx).value(), self.kind).into();
        // The first one is a title.
        self.choose(1, cx);
    }

    fn choose(&mut self, line: usize, cx: &mut Context<Self>) {
        self.chosen = line;
        // The title above the first one comes along.
        let shown = if line == 1 { 0 } else { line };
        self.scroll.scroll_to_item(shown, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let is_found = |line: &usize| matches!(self.lines.get(*line), Some(Line::Found(_)));
        let next = match forward {
            true => (self.chosen + 1..self.lines.len()).find(is_found),
            false => (0..self.chosen).rev().find(is_found),
        };
        if let Some(next) = next {
            self.choose(next, cx);
        }
    }

    fn narrow(&mut self, kind: usize, cx: &mut Context<Self>) {
        self.kind = kind % KINDS.len();
        self.list(cx);
    }

    fn found(&self, line: usize) -> Option<&Found> {
        match self.lines.get(line)? {
            Line::Found(found) => Some(found),
            Line::Title(_) => None,
        }
    }

    fn open(&self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(part) = self.found(line).map(|found| found.part.clone()) else { return };
        let app = self.app.clone();
        window.close_dialog(cx);
        // The dialog gives the focus back first.
        window.defer(cx, move |_, cx| _ = app.update(cx, |app, cx| app.show_part(part, cx)));
    }

    /// Of a widget, the function that it starts.
    fn function(&self, line: usize, cx: &gpui_kit::App) -> Option<FunctionId> {
        match self.found(line)?.part {
            Part::Function(id) => Some(id),
            Part::Widget(id) => {
                let show = &self.session.read(cx).now().show;
                show.console.get(&id)?.function().filter(|id| show.functions.contains_key(id))
            }
            _ => None,
        }
    }

    fn run(&self, line: usize, cx: &mut Context<Self>) {
        let Some(id) = self.function(line, cx) else { return };
        self.session.update(cx, |session, cx| {
            let action = match session.is_active(id) {
                true => LiveAction::Stop(id),
                false => LiveAction::Start(id),
            };
            session.act(action, cx);
        });
    }

    fn line(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let colours = colours(cx);
        let row = h_flex().h(sizes(cx).row).w_full().px_3().gap_2();
        let found = match &self.lines[index] {
            Line::Title(name) => {
                let name = div().text_xs().text_color(colours.ink_muted).child(translate(name));
                return row.child(name).into_any_element();
            }
            Line::Found(found) => found,
        };
        let is_chosen = index == self.chosen;
        let function = self.function(index, cx);
        let runs = function.is_some_and(|id| self.session.read(cx).is_active(id));
        let start = function.filter(|_| is_chosen).map(|_| {
            let name = if runs { tr!("Stop") } else { tr!("Start") };
            Button::new("run-found").xsmall().label(name).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.run(index, cx);
                },
            ))
        });
        let whole = match found.place.is_empty() {
            true => found.name.clone(),
            false => SharedString::from(format!("{}\n{}", found.name, found.place)),
        };
        row.id(("found", index))
            .test_support()
            .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
            .role(Role::ListBoxOption)
            .aria_label(found.name.clone())
            .aria_selected(is_chosen)
            .rounded(sizes(cx).radius_sm)
            .when(is_chosen, |row| row.bg(colours.edit_soft))
            .hover(|row| row.bg(if is_chosen { colours.edit_soft } else { colours.hover }))
            .child(found.icon.image())
            .child(div().flex_shrink_0().max_w(relative(0.75)).truncate().child(found.name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .text_color(colours.ink_muted)
                    .child(found.place.clone()),
            )
            .children(runs.then(|| play_sign(colours)))
            .children(start)
            .on_click(cx.listener(move |this, _, window, cx| this.open(index, window, cx)))
            .into_any_element()
    }
}

impl Render for Finder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kinds = TabBar::new("found-kinds")
            .segmented()
            .selected_index(self.kind)
            .children(KINDS.map(translate))
            .on_click(cx.listener(|this, kind: &usize, window, cx| {
                this.narrow(*kind, cx);
                this.search.update(cx, |search, cx| search.focus(window, cx));
            }));
        let row = sizes(cx).row.to_pixels(window.rem_size());
        let around = (AROUND + sizes(cx).bar).to_pixels(window.rem_size());
        let height = (row * LINES).min(window.viewport_size().height - around).max(row * 2.0);
        let draw = cx.processor(|this, range: Range<usize>, _, cx| {
            range.map(|index| this.line(index, cx)).collect()
        });
        let list = match self.lines.is_empty() {
            true => div()
                .p_3()
                .text_sm()
                .text_color(colours(cx).ink_muted)
                .child(tr!("Nothing found"))
                .into_any_element(),
            false => uniform_list("found", self.lines.len(), draw)
                .track_scroll(&self.scroll)
                .size_full()
                .into_any_element(),
        };
        let key = |key: &'static str, name: &'static str| {
            let key = Keystroke::parse(key).ok().map(Kbd::new);
            h_flex().gap_1().children(key).child(name)
        };
        let keys = h_flex()
            .gap_4()
            .text_xs()
            .text_color(colours(cx).ink_muted)
            .child(key("enter", tr!("Open")))
            .child(key(main_key!("enter"), tr!("Start or stop")))
            .child(key("tab", tr!("Next kind")));
        v_flex()
            .key_context(CONTEXT_OF_FINDER)
            .gap_2()
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &NextKind, _, cx| this.narrow(this.kind + 1, cx)))
            .on_action(cx.listener(|this, _: &PreviousKind, _, cx| {
                this.narrow(this.kind + KINDS.len() - 1, cx);
            }))
            .on_action(cx.listener(|this, _: &Open, window, cx| {
                this.open(this.chosen, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Run, _, cx| this.run(this.chosen, cx)))
            .child(
                h_flex()
                    .gap_2()
                    .pr_8()
                    .child(
                        div().id("find-field").test_support().flex_1().tooltip(search_hint).child(
                            Input::new(&self.search)
                                .aria_label(tr!("Search"))
                                .prefix(Icon::new(IconName::Search).small()),
                        ),
                    )
                    .child(kinds),
            )
            .child(div().h(height).child(list))
            .child(keys)
    }
}

impl App {
    /// During a show the keys belong to the console, which may have this one on a button.
    pub(super) fn finds_by_key(&self, cx: &gpui_kit::App) -> bool {
        theme::skin(cx) == Skin::Modern && !self.session.read(cx).now().live.operating
    }

    pub(super) fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        let (app, session) = (cx.weak_entity(), self.session.clone());
        let finder = cx.new(|cx| Finder::new(app, session, window, cx));
        let search = finder.read(cx).search.clone();
        let width = WIDTH.to_pixels(window.rem_size());
        // Blackout and Stop all stay within reach.
        let top = (sizes(cx).bar + rems(0.5)).to_pixels(window.rem_size());
        window.open_dialog(cx, move |dialog, window, cx| {
            let top = top.max(window.viewport_size().height / 10.0);
            dialog.bg(colours(cx).surface).w(width).margin_top(top).child(finder.clone())
        });
        search.update(cx, |search, cx| search.focus(window, cx));
    }
}
