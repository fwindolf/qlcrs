//! The wizard that makes scenes, chasers and matrices for the chosen fixtures, and widgets for them.

pub mod plan;
#[cfg(test)]
mod tests;
mod ticks;
mod widgets;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::tree::{TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{Disableable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Command, DefKey, FixtureId, Show};
use qlcrs_language::{count, text, tr, translate};

use self::plan::{COLOURS, Choice, FixtureType, Kind, Makes, Palette};
use self::ticks::{Node, Ticked, Ticks};
use self::widgets::Look;
use super::Functions;
use crate::console::edits::{MOST, suit_qlc5};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::{ask_in_steps, choose};
use crate::shared::fixture_picker::pick_fixtures;
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::empty;
use crate::shared::patterns;
use crate::shared::tree::{folder_sign, id_of, item_of, replace_items, tree_row};
use crate::theme::{colours, sizes};

const TABS: [&str; 4] =
    [text!("Introduction"), text!("Fixtures"), text!("Functions"), text!("Virtual Console")];

const WIDTH: Rems = rems(60.0);

struct Wizard {
    session: Entity<Session>,
    tab: usize,
    choice: Choice,
    types: Vec<FixtureType>,
    /// How many functions could be made, how many of them will be, and how many widgets.
    counts: (usize, usize, usize),
    fixtures: Entity<TreeState>,
    /// The types whose fixtures are folded.
    folded: BTreeSet<SharedString>,
    results: Entity<Ticks>,
    widgets: Entity<Ticks>,
    /// Height, width and widgets in a line.
    numbers: [Entity<NumberField>; 3],
    /// What everything was worked out for.
    seen: Arc<Show>,
    /// Of the page that is open.
    focus: FocusHandle,
}

impl Wizard {
    fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let look = Look::default();
        let mut number = |label, value, range| {
            cx.new(|cx| NumberField::new(label, translate(label), value, range, window, cx))
        };
        let numbers = [
            number(text!("Slider height"), look.height, 100..=9999),
            number(text!("Slider width"), look.width, 20..=9999),
            number(text!("Widgets per line"), look.per_line, 1..=50),
        ];
        for field in &numbers {
            cx.subscribe(field, |this, _, _: &Chosen, cx| this.refresh(cx)).detach();
        }
        let (results, widgets) =
            (cx.new(|cx| Ticks::new(true, cx)), cx.new(|cx| Ticks::new(false, cx)));
        for ticks in [&results, &widgets] {
            cx.subscribe(ticks, |this, _, _: &Ticked, cx| this.refresh(cx)).detach();
        }
        let fixtures = cx.new(|cx| TreeState::new(cx).multiple(true));
        cx.observe(&fixtures, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&fixtures, |this, _, event: &TreeEvent, _| {
            match event {
                TreeEvent::Expanded(row) => this.folded.remove(row),
                TreeEvent::Collapsed(row) => this.folded.insert(row.clone()),
            };
        })
        .detach();
        // Somebody else can change the show meanwhile. What plays does not matter here.
        cx.observe(&session, |this, _, cx| {
            if !Arc::ptr_eq(&this.seen, &this.show(cx)) {
                this.refresh(cx);
            }
        })
        .detach();
        let names = patterns::names(&session, cx);
        cx.spawn(async move |this, cx| {
            let Some(names) = names.await else { return };
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.choice.patterns = names;
                this.refresh(cx);
            });
        })
        .detach();
        let choice = Choice {
            fixtures: Vec::new(),
            kinds: BTreeSet::new(),
            odd_even: BTreeSet::new(),
            colours: BTreeSet::new(),
            patterns: Vec::new(),
            without: BTreeSet::new(),
            widgets: BTreeSet::new(),
            look,
        };
        let (types, counts, folded) = Default::default();
        let (seen, focus) = (session.read(cx).ahead(), cx.focus_handle());
        Self {
            session,
            tab: 0,
            choice,
            types,
            counts,
            fixtures,
            folded,
            results,
            widgets,
            numbers,
            seen,
            focus,
        }
    }

    fn show(&self, cx: &App) -> Arc<Show> {
        self.session.read(cx).ahead()
    }

    /// Everything that follows from the choice.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let show = self.show(cx);
        let [height, width, per_line] = [0, 1, 2].map(|at| self.numbers[at].read(cx).value(cx));
        self.choice.look = Look { height, width, per_line, ..self.choice.look };
        self.choice.without = self.results.read(cx).changed().clone();
        self.choice.widgets = self.widgets.read(cx).changed().clone();
        self.types = self.choice.types(&show);
        let all = self.choice.palettes(&show);
        let wanted = self.choice.wanted(&show);
        let functions = |palettes: &[Palette]| palettes.iter().map(|it| it.functions.len()).sum();
        let widgets = widgets::count(&self.choice, &show, &wanted);
        self.counts = (functions(&all), functions(&wanted), widgets);
        let nodes =
            widgets::items(&self.choice, &show, &wanted).iter().map(|it| it.node()).collect();
        self.widgets.update(cx, |ticks, cx| ticks.show(nodes, cx));
        self.results.update(cx, |ticks, cx| ticks.show(by_kind(all), cx));
        let row = |of| type_item(&show, of, &self.folded);
        let rows = self.types.iter().map(row).collect();
        replace_items(&self.fixtures, rows, cx);
        self.seen = show;
        cx.notify();
    }

    fn is_ready(&self) -> bool {
        let (_, functions, widgets) = self.counts;
        functions + widgets > 0 && widgets <= MOST as usize
    }

    fn is_last(&self) -> bool {
        self.tab + 1 == TABS.len()
    }

    fn open(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab.min(TABS.len() - 1);
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Enter goes on to the next page, unless a button or a tick has claimed it.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_enter = event.keystroke.key == "enter" && !event.keystroke.modifiers.modified();
        if is_enter && !event.is_held && !self.is_last() && !window.default_prevented() {
            self.open(self.tab + 1, window, cx);
            cx.stop_propagation();
        }
    }

    /// Whether the wizard can close without asking first.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.choice.fixtures.is_empty() {
            return true;
        }
        let question = tr!("Discard what you have chosen?");
        let answer =
            choose(question, None, (&[text!("Discard"), text!("Keep editing")], 1), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                // It may be closed by now.
                _ = this.update_in(cx, |_, window, cx| {
                    window.defer(cx, |window, cx| window.close_dialog(cx));
                });
            }
        })
        .detach();
        false
    }

    fn add_fixtures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let without = self.choice.fixtures.iter().copied().collect();
        let this = cx.weak_entity();
        pick_fixtures(self.show(cx), without, window, cx, move |chosen, cx| {
            // The wizard may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.choice.fixtures.extend(chosen);
                this.refresh(cx);
            });
        });
    }

    /// A type stands for all its fixtures.
    fn selected(&self, cx: &App) -> BTreeSet<FixtureId> {
        let tree = self.fixtures.read(cx);
        let rows = tree.selected_indices();
        let rows = rows.iter().filter_map(|&row| tree.entry(row));
        let fixtures = rows.flat_map(|entry| match id_of(&entry.item().id) {
            Some(id) => vec![FixtureId(id)],
            None => {
                let of = self.types.iter().find(|of| of.def.0 == *entry.item().id);
                of.map_or(Vec::new(), |of| of.fixtures.clone())
            }
        });
        fixtures.collect()
    }

    fn remove_fixtures(&mut self, cx: &mut Context<Self>) {
        let selected = self.selected(cx);
        self.choice.fixtures.retain(|id| !selected.contains(id));
        self.fixtures.update(cx, |tree, cx| tree.set_selected_indices(Vec::new(), cx));
        self.refresh(cx);
    }

    fn introduction(&self) -> Div {
        let text = tr!(
            "Creates scenes, chasers and matrices for the fixtures you choose, and buttons for \
                    them on the virtual console."
        );
        h_flex()
            .size_full()
            .gap_6()
            .items_center()
            .justify_center()
            .child(QlcIcon::Wizard.image().size_12())
            .child(
                v_flex()
                    .max_w(rems(28.0))
                    .gap_2()
                    .child(div().text_lg().font_semibold().child(tr!("Function Wizard")))
                    .child(text),
            )
    }

    fn fixtures_tab(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let list = tree(&self.fixtures, move |row, entry, is_selected, _, cx| {
            let item = entry.item();
            let wizard = this.read(cx);
            let of = wizard.types.iter().find(|of| of.def.0 == *item.id);
            let kinds = of.map(|of| match of.kinds.is_empty() {
                true => div()
                    .text_color(colours(cx).ink_muted)
                    .child(tr!("nothing in a list" => "None")),
                false => {
                    let names: Vec<_> = of.kinds.iter().map(|kind| kind.name()).collect();
                    div().child(names.join(", "))
                }
            });
            let icon = match id_of(&item.id) {
                Some(id) => {
                    let fixture = wizard.seen.fixtures.get(&FixtureId(id));
                    let icon = fixture.map(|it| QlcIcon::of_fixture(&wizard.seen, it).image());
                    icon.map(IntoElement::into_any_element)
                }
                None => Some(folder_sign(entry, cx).into_any_element()),
            };
            let name = h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .pl(rems(entry.depth() as f32))
                .children(icon)
                .child(div().min_w_0().truncate().child(item.label.clone()));
            let line = h_flex().id(SharedString::from(format!("row {}", item.id))).test_support();
            let kinds = div().flex_1().min_w_0().truncate().children(kinds);
            tree_row(row, is_selected, cx).child(line.w_full().gap_3().child(name).child(kinds))
        });
        let list = match self.types.is_empty() {
            true => empty(tr!("Add the fixtures that need functions"), None, cx).into_any_element(),
            false => div().flex_1().min_h_0().text_sm().child(list).into_any_element(),
        };
        let titles = title(cx)
            .gap_3()
            .child(div().flex_1().child(tr!("Fixtures")))
            .child(div().flex_1().child(tr!("Supported capabilities")));
        let none = self.selected(cx).is_empty();
        let tools = h_flex()
            .gap_2()
            .child(
                Button::new("wizard-add")
                    .outline()
                    .label(tr!("Add…"))
                    .on_click(cx.listener(|this, _, window, cx| this.add_fixtures(window, cx))),
            )
            .child(
                Button::new("wizard-remove")
                    .outline()
                    .label(tr!("Remove"))
                    .disabled(none)
                    .on_click(cx.listener(|this, _, _, cx| this.remove_fixtures(cx))),
            );
        let keys = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let in_list = this.fixtures.focus_handle(cx).is_focused(window);
            if event.keystroke.key == "delete" && in_list {
                this.remove_fixtures(cx);
            }
        });
        let list = panel(cx).on_key_down(keys).child(titles).child(list);
        v_flex().size_full().gap_2().child(tools).child(list)
    }

    fn kind_line(&self, of: &FixtureType, kind: Kind, cx: &mut Context<Self>) -> Div {
        let key = (of.def.clone(), kind);
        let id = |what: &str| SharedString::from(format!("{what} {} {kind:?}", of.def.0));
        let (chosen, halved) = (key.clone(), key.clone());
        let on = self.choice.kinds.contains(&key);
        let tick = Checkbox::new(id("kind")).label(kind.name()).checked(on).on_change(cx.listener(
            move |this, on: &bool, _, cx| {
                set(&mut this.choice.kinds, chosen.clone(), *on);
                this.refresh(cx);
            },
        ));
        let halves = Checkbox::new(id("halves"))
            .accessibility_label(tr!("{name} for odd and even fixtures", name = kind.name()))
            .checked(self.choice.odd_even.contains(&key))
            .disabled(!on)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                set(&mut this.choice.odd_even, halved.clone(), *on);
                this.refresh(cx);
            }));
        let can_halve = of.fixtures.len() > 1 && kind != Kind::Animations;
        h_flex()
            .h(sizes(cx).row_sm)
            .px_2()
            .child(div().flex_1().child(tick))
            .child(div().w_32().children(can_halve.then_some(halves)))
    }

    fn colour_ticks(&self, def: &DefKey, cx: &mut Context<Self>) -> Div {
        let ticks = COLOURS.iter().enumerate().map(|(at, &(name, colour))| {
            let of = def.clone();
            let swatch = div().size_4().flex_shrink_0().rounded_sm().border_1();
            let switch = move |this: &mut Self, cx: &mut Context<Self>| {
                let colour = (of.clone(), at);
                if !this.choice.colours.remove(&colour) {
                    this.choice.colours.insert(colour);
                }
                this.refresh(cx);
            };
            let by_swatch = switch.clone();
            let swatch = swatch
                .id(SharedString::from(format!("swatch {} {name}", def.0)))
                .border_color(colours(cx).edge)
                .bg(rgb(colour))
                .on_click(cx.listener(move |this, _, _, cx| by_swatch(this, cx)));
            let tick = Checkbox::new(SharedString::from(format!("colour {} {name}", def.0)))
                .label(translate(name))
                .checked(self.choice.has_colour(def, at))
                .on_change(cx.listener(move |this, _: &bool, _, cx| switch(this, cx)));
            h_flex().w(relative(0.5)).h(sizes(cx).row_sm).gap_2().child(swatch).child(tick)
        });
        h_flex().flex_wrap().pl_8().pb_1().children(ticks.collect::<Vec<_>>())
    }

    fn functions_tab(&self, cx: &mut Context<Self>) -> Div {
        let mut lines = Vec::new();
        for of in &self.types {
            let name = div().px_2().pt_2().truncate().font_semibold().child(of.title());
            lines.push(name.into_any_element());
            if of.kinds.is_empty() {
                let none = div().px_2().text_color(colours(cx).ink_muted);
                lines.push(none.child(tr!("No supported capability")).into_any_element());
            }
            for &kind in &of.kinds {
                lines.push(self.kind_line(of, kind, cx).into_any_element());
                let is_on = self.choice.kinds.contains(&(of.def.clone(), kind));
                if is_on && kind == Kind::Colours {
                    lines.push(self.colour_ticks(&of.def, cx).into_any_element());
                }
            }
        }
        let available = title(cx).child(div().flex_1().child(tr!("Available")));
        let available = available.child(div().w_32().child(tr!("Odd/Even")));
        let (all, wanted, _) = self.counts;
        let results = title(cx).id("wizard-results").test_support();
        let results = results.child(tr!("Results ({wanted} of {all})", wanted, all));
        let list = div().id("wizard-kinds").flex_1().min_h_0().overflow_y_scroll().children(lines);
        let left = match self.types.is_empty() {
            true => empty(tr!("Add fixtures first"), None, cx).into_any_element(),
            false => list.into_any_element(),
        };
        h_flex()
            .size_full()
            .gap_3()
            .items_stretch()
            .text_sm()
            .child(panel(cx).child(available).child(left))
            .child(
                panel(cx)
                    .child(results)
                    .child(div().flex_1().min_h_0().child(self.results.clone())),
            )
    }

    fn page_tick(
        &self,
        id: &'static str,
        name: &'static str,
        value: fn(&mut Look) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> Checkbox {
        let mut look = self.choice.look;
        Checkbox::new(id).label(name).checked(*value(&mut look)).on_change(cx.listener(
            move |this, on: &bool, _, cx| {
                *value(&mut this.choice.look) = *on;
                this.refresh(cx);
            },
        ))
    }

    fn console_tab(&self, cx: &mut Context<Self>) -> Div {
        let muted = colours(cx).ink_muted;
        let pages = h_flex()
            .gap_4()
            .child(div().text_sm().text_color(muted).child(tr!("Pages of frames for channels")))
            .child(self.page_tick("pages-all", tr!("All"), |look| &mut look.all, cx))
            .child(self.page_tick("pages-heads", tr!("Heads"), |look| &mut look.each_head, cx))
            .child(self.page_tick(
                "pages-fixtures",
                tr!("Fixtures"),
                |look| &mut look.each_fixture,
                cx,
            ));
        let widgets = self.counts.2;
        let too_many = (widgets > MOST as usize).then(|| {
            let text = tr!(
                "These are {widgets} widgets, but {most} can be made at once.",
                widgets,
                most = MOST
            );
            div().text_sm().text_color(colours(cx).danger_ink).child(text)
        });
        let list = match self.types.is_empty() {
            true => empty(tr!("Add fixtures first"), None, cx).into_any_element(),
            false => div().flex_1().min_h_0().child(self.widgets.clone()).into_any_element(),
        };
        let (ticked, all) = self.widgets.read(cx).count();
        let titles = title(cx).child(tr!("Widgets ({ticked} of {all})", ticked, all));
        v_flex()
            .size_full()
            .gap_2()
            .child(h_flex().gap_6().flex_wrap().children(self.numbers.iter().cloned()))
            .child(pages)
            .children(too_many)
            .child(panel(cx).child(titles).child(list))
    }
}

fn set<T: Ord>(all: &mut BTreeSet<T>, one: T, on: bool) {
    match on {
        true => all.insert(one),
        false => all.remove(&one),
    };
}

fn panel(cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .rounded_md()
        .border_1()
        .border_color(colours(cx).line)
}

fn title(cx: &App) -> Div {
    h_flex()
        .h(sizes(cx).row_sm)
        .flex_shrink_0()
        .px_2()
        .border_b_1()
        .border_color(colours(cx).line)
        .text_sm()
        .text_color(colours(cx).ink_muted)
}

fn type_item(show: &Show, of: &FixtureType, folded: &BTreeSet<SharedString>) -> TreeItem {
    let fixtures = of
        .fixtures
        .iter()
        .filter_map(|id| Some(TreeItem::new(item_of(id.0), show.fixtures.get(id)?.name.clone())));
    TreeItem::new(of.def.0.clone(), tr!("{title} group", title = of.title()))
        .expanded(!folded.contains(&*of.def.0))
        .children(fixtures)
}

/// Like in QLC+, by what the functions are.
fn by_kind(palettes: Vec<Palette>) -> Vec<Node> {
    let mut folders = [
        (tr!("Scene"), QlcIcon::Scene, Vec::new()),
        (tr!("Chaser"), QlcIcon::Chaser, Vec::new()),
        (tr!("RGB Matrix"), QlcIcon::Matrix, Vec::new()),
    ];
    for planned in palettes.into_iter().flat_map(|palette| palette.functions) {
        let (_, icon, inside) = &mut folders[match planned.makes {
            Makes::Scene(_) => 0,
            Makes::Chaser => 1,
            Makes::Matrix(_) => 2,
        }];
        let (key, name) = (planned.key, planned.name);
        inside.push(Node { key, name, icon: *icon, inside: Vec::new() });
    }
    let folders = folders.into_iter().filter(|(.., inside)| !inside.is_empty());
    folders
        .map(|(name, icon, inside)| Node { key: name.into(), name: name.into(), icon, inside })
        .collect()
}

impl Render for Wizard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = TabBar::new("wizard-tabs")
            .segmented()
            .selected_index(self.tab)
            .children(TABS.map(translate))
            .on_click(cx.listener(|this, open: &usize, window, cx| this.open(*open, window, cx)));
        let page = match self.tab {
            0 => self.introduction(),
            1 => self.fixtures_tab(cx),
            2 => self.functions_tab(cx),
            _ => self.console_tab(cx),
        };
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(16.0).to_pixels(rem);
        let height = rems(28.0).to_pixels(rem).min(room.max(rems(10.0).to_pixels(rem)));
        v_flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .gap_3()
            .child(h_flex().child(tabs))
            .child(div().h(height).child(page))
    }
}

impl Functions {
    /// The widgets go to the console in use, or to the other one.
    pub fn open_wizard(&mut self, in_spare: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.read(cx).now().live.operating || window.has_active_dialog(cx) {
            return;
        }
        self.finish_typing(cx);
        let wizard = cx.new(|cx| Wizard::new(self.session.clone(), window, cx));
        let (next, shown, done, left) =
            (wizard.clone(), wizard.clone(), wizard.clone(), wizard.downgrade());
        let opened = self.opened;
        let step = move |cx: &App| {
            let next = next.clone();
            let is_last = next.read(cx).is_last();
            let button =
                Button::new("wizard-next").label(tr!("Next")).on_click(move |_, window, cx| {
                    next.update(cx, |this, cx| this.open(this.tab + 1, window, cx));
                });
            (!is_last).then_some(button)
        };
        let ready = move |cx: &App| shown.read(cx).is_ready();
        let this = cx.weak_entity();
        let take = move |_: &mut Window, cx: &mut App| {
            let wizard = done.read(cx);
            let is_ready = wizard.is_ready();
            if is_ready {
                let choice = wizard.choice.clone();
                // The page may be closed by now.
                _ = this.update(cx, |this, cx| this.take_wizard(choice, in_spare, opened, cx));
            }
            is_ready
        };
        let width = WIDTH.to_pixels(window.rem_size());
        let leave = move |window: &mut Window, cx: &mut App| {
            left.update(cx, |this, cx| this.leave(window, cx)).unwrap_or(true)
        };
        let focus = wizard.read(cx).focus.clone();
        let end = (take, leave);
        ask_in_steps(
            tr!("Function Wizard"),
            wizard,
            step,
            (tr!("OK"), ready),
            width,
            window,
            cx,
            end,
        );
        focus.focus(window, cx);
    }

    /// Gets the patterns from the library, and then makes everything in one step.
    fn take_wizard(&mut self, choice: Choice, in_spare: bool, opened: u64, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let missing = choice.missing_patterns(&session.read(cx).ahead());
        cx.spawn(async move |this, cx| {
            let mut scripts = BTreeMap::new();
            for name in missing {
                let script = patterns::script(&session, &name, cx).await;
                scripts.extend(script.map(|script| (name, script)));
            }
            // The window may be closed by now, or show another project than when the wizard opened.
            _ = this.update(cx, |this, cx| {
                if this.opened == opened {
                    this.make_all(&choice, in_spare, &scripts, cx);
                }
            });
        })
        .detach();
    }

    fn make_all(
        &mut self,
        choice: &Choice,
        in_spare: bool,
        scripts: &BTreeMap<String, Arc<str>>,
        cx: &mut Context<Self>,
    ) {
        let session = self.session.read(cx);
        if session.now().live.operating {
            // It changed while the wizard was open.
            let text = tr!("The function wizard cannot change the show in operate mode.");
            return self.session.update(cx, |session, cx| session.tell(text, cx));
        }
        let mut show = session.ahead();
        if in_spare && !Arc::make_mut(&mut show).swap_consoles() {
            // Somebody has deleted it while the wizard was open.
            let text = tr!("The second console is gone.");
            return self.session.update(cx, |session, cx| session.tell(text, cx));
        }
        let mut made = choice.make(&show, scripts);
        if session.now().is_qlc5 {
            suit_qlc5(&mut made.commands);
        }
        if in_spare {
            made.commands = made.commands.into_iter().map(Command::for_spare).collect();
        }
        let label = match made.functions.len() {
            0 => tr!("Add widgets").into(),
            functions => tr!(
                "Add {functions}",
                functions = count!(functions, "{count} function", "{count} functions")
            ),
        };
        self.awaited = made.functions.into_iter().collect();
        self.edit(label, made.commands, cx);
    }
}
