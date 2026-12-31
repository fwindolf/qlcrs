//! The window that chooses fixtures, by universe.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FixtureId, Show};

use crate::icons::QlcIcon;
use crate::parts::{address_of, empty, number, tree_row, universe_name};
use crate::theme::colours;

pub struct FixturePicker {
    show: Arc<Show>,
    /// In use already, so they are not offered.
    without: BTreeSet<FixtureId>,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    is_empty: bool,
    /// Selected before, but hidden by the search now.
    hidden: BTreeSet<FixtureId>,
}

fn item_of(id: FixtureId) -> SharedString {
    format!("#{}", id.0).into()
}

fn fixture_of(item: &str) -> Option<FixtureId> {
    item.strip_prefix('#')?.parse().ok().map(FixtureId)
}

impl FixturePicker {
    fn new(
        show: Arc<Show>,
        without: BTreeSet<FixtureId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search fixtures"));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
        let mut this =
            Self { show, without, search, tree, is_empty: true, hidden: BTreeSet::new() };
        this.list(cx);
        this
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let chosen: BTreeSet<_> = self.chosen(cx).into_iter().collect();
        let search = self.search.read(cx).value().to_lowercase();
        let mut universes: BTreeMap<u16, Vec<_>> = BTreeMap::new();
        for (&id, fixture) in self.show.fixtures.iter().filter(|(id, _)| !self.without.contains(id))
        {
            let name = fixture.name.to_lowercase();
            if search.split_whitespace().all(|word| name.contains(word)) {
                universes.entry(fixture.universe).or_default().push((fixture.address, id, fixture));
            }
        }
        self.is_empty = universes.is_empty();
        let items: Vec<_> = universes
            .into_iter()
            .map(|(universe, mut fixtures)| {
                fixtures.sort_by_key(|(address, id, _)| (*address, *id));
                let fixtures = fixtures
                    .into_iter()
                    .map(|(_, id, fixture)| TreeItem::new(item_of(id), fixture.name.clone()));
                TreeItem::new(format!("universe {universe}"), universe_name(&self.show, universe))
                    .expanded(true)
                    .children(fixtures)
            })
            .collect();
        self.hidden = chosen.clone();
        let hidden = &mut self.hidden;
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let rows = (0..).map_while(|row| Some((row, fixture_of(&tree.entry(row)?.item().id))));
            let rows = rows.filter(|(_, id)| id.is_some_and(|id| hidden.remove(&id)));
            let rows: Vec<_> = rows.map(|(row, _)| row).collect();
            tree.set_selected_indices(rows, cx);
        });
        cx.notify();
    }

    /// A universe stands for all fixtures below it that the search shows.
    fn chosen(&self, cx: &App) -> Vec<FixtureId> {
        let tree = self.tree.read(cx);
        let rows = tree.selected_indices();
        let items = rows.iter().filter_map(|&row| tree.entry(row)).map(|entry| entry.item());
        let mut seen = self.hidden.clone();
        let hidden = self.hidden.iter().copied();
        hidden
            .chain(
                items
                    .flat_map(|item| std::iter::once(item).chain(&item.children))
                    .filter_map(|item| fixture_of(&item.id))
                    .filter(|id| seen.insert(*id)),
            )
            .collect()
    }
}

impl Render for FixturePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show = self.show.clone();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let colours = colours(cx);
            let fixture = fixture_of(&entry.item().id);
            let address = fixture.and_then(|id| show.fixtures.get(&id)).map(address_of);
            let sign = match entry.is_expanded() {
                true => IconName::ChevronDown,
                false => IconName::ChevronRight,
            };
            let line = h_flex()
                .id(entry.item().id.clone())
                .test_support()
                .w_full()
                .gap_2()
                .child(match fixture {
                    Some(_) => QlcIcon::Fixture.image().ml_5().into_any_element(),
                    None => Icon::new(sign).small().into_any_element(),
                })
                .child(div().flex_1().min_w_0().truncate().child(entry.item().label.clone()))
                .children(
                    address.map(|address| number(address).text_sm().text_color(colours.ink_muted)),
                );
            tree_row(row).child(line)
        });
        v_flex()
            .h_96()
            .gap_2()
            .child(
                Input::new(&self.search)
                    .prefix(Icon::new(IconName::Search).small())
                    .cleanable(true),
            )
            .child(match self.is_empty {
                true => empty("No fixtures", None, cx).into_any_element(),
                false => div().flex_1().min_h_0().child(list).into_any_element(),
            })
    }
}

/// Asks for fixtures. `then` gets at least one.
pub fn pick_fixtures(
    show: Arc<Show>,
    without: BTreeSet<FixtureId>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<FixtureId>, &mut App) + 'static,
) {
    let picker = cx.new(|cx| FixturePicker::new(show, without, window, cx));
    let then = Rc::new(then);
    let shown = picker.clone();
    window.open_dialog(cx, move |dialog, _, _| {
        let (picker, then) = (shown.clone(), then.clone());
        let take = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let chosen = picker.read(cx).chosen(cx);
            let any = !chosen.is_empty();
            if any {
                then(chosen, cx);
            }
            any
        };
        let footer = DialogFooter::new()
            .child(div().child(DialogClose::new().trigger(|button| button.label("Cancel"))))
            .child(
                div().child(DialogAction::new().child(Button::new("add").primary().label("Add"))),
            );
        dialog
            .title("Add fixtures")
            .child(shown.clone())
            .button_props(DialogButtonProps::default().on_ok(take))
            .footer(footer)
    });
    picker.read(cx).search.clone().update(cx, |search, cx| search.focus(window, cx));
}
