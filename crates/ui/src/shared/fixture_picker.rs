//! The windows that choose fixtures or single heads of them, by universe or fixture group.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{FixtureId, GroupHead, GroupId, Show};
use qlcrs_language::{count, tr};

use crate::icons::QlcIcon;
use crate::shared::dialog::ask_when;
use crate::shared::parts::{address_of, empty, number, universe_name};
use crate::shared::tree::{folder_sign, id_of, item_of, search_field, tree_row};
use crate::theme::colours;

pub type Head = (FixtureId, u16);

pub struct FixturePicker {
    show: Arc<Show>,
    /// By universe and address.
    offered: BTreeMap<u16, Vec<Offer>>,
    /// What can be taken with a fixture group at once.
    groups: BTreeMap<SharedString, Vec<Head>>,
    /// Fixtures open like folders to show their heads.
    has_heads: bool,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    is_empty: bool,
    /// Selected before, but hidden by the search now.
    hidden: BTreeSet<Head>,
}

/// A fixture with those of its heads that are not in use already.
struct Offer {
    id: FixtureId,
    heads: Vec<u16>,
}

fn fixture_of(item: &str) -> Option<FixtureId> {
    id_of(item).map(FixtureId)
}

/// The page below may have the same group in a list with other names.
fn item_of_group(id: GroupId) -> String {
    format!("all of group {}", id.0)
}

fn head_item((id, head): Head) -> SharedString {
    format!("head {} {head}", id.0).into()
}

fn head_of(item: &str) -> Option<Head> {
    let (id, head) = item.strip_prefix("head ")?.split_once(' ')?;
    Some((FixtureId(id.parse().ok()?), head.parse().ok()?))
}

impl FixturePicker {
    /// With `heads`, the user chooses heads and not whole fixtures. Nothing in `without` is offered.
    fn new(
        show: Arc<Show>,
        has_heads: bool,
        without: &BTreeSet<Head>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search fixtures")));
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(cx);
            }
        })
        .detach();
        let mut fixtures: Vec<_> = show.fixtures.iter().collect();
        fixtures.sort_by_key(|(id, fixture)| (fixture.address, **id));
        let mut offered: BTreeMap<u16, Vec<_>> = BTreeMap::new();
        for (&id, fixture) in fixtures {
            let heads = if has_heads { show.head_count(fixture) } else { 1 };
            let heads: Vec<_> = (0..heads).filter(|&head| !without.contains(&(id, head))).collect();
            if !heads.is_empty() {
                offered.entry(fixture.universe).or_default().push(Offer { id, heads });
            }
        }
        let groups = show.groups.iter().map(|(id, group)| {
            let head = |head: &GroupHead| (head.fixture, if has_heads { head.head } else { 0 });
            let is_offered = |(id, head): &Head| {
                let all = show.fixtures.get(id).and_then(|fixture| offered.get(&fixture.universe));
                all.is_some_and(|all| all.iter().any(|it| it.id == *id && it.heads.contains(head)))
            };
            let mut seen = BTreeSet::new();
            let heads = group.heads.iter().map(head).filter(is_offered);
            let heads: Vec<_> = heads.filter(|head| seen.insert(*head)).collect();
            (SharedString::from(item_of_group(*id)), heads)
        });
        let groups = groups.filter(|(_, heads)| !heads.is_empty()).collect();
        let tree = cx.new(|cx| TreeState::new(cx).multiple(true));
        let mut this = Self {
            show,
            offered,
            groups,
            has_heads,
            search,
            tree,
            is_empty: true,
            hidden: BTreeSet::new(),
        };
        this.list(cx);
        this
    }

    /// A fixture with one head stands for it.
    fn opens(&self, id: FixtureId) -> bool {
        self.has_heads
            && self.show.fixtures.get(&id).is_some_and(|fixture| self.show.head_count(fixture) > 1)
    }

    fn list(&mut self, cx: &mut Context<Self>) {
        let mut chosen: BTreeSet<_> = self.chosen(cx).into_iter().collect();
        let search = self.search.read(cx).value().to_lowercase();
        let fits = |offer: &&Offer| {
            let name = self.show.fixtures[&offer.id].name.to_lowercase();
            search.split_whitespace().all(|word| name.contains(word))
        };
        let item_of_fixture = |offer: &Offer| {
            let id = offer.id;
            let item = TreeItem::new(item_of(id.0), self.show.fixtures[&id].name.clone());
            if !self.opens(id) {
                return item;
            }
            // One of several chosen heads would be out of sight otherwise.
            let some = offer.heads.iter().filter(|&&head| chosen.contains(&(id, head))).count();
            let heads = offer.heads.iter().map(|&head| {
                TreeItem::new(
                    head_item((id, head)),
                    tr!("Head {number}", number = u32::from(head) + 1),
                )
            });
            item.folder(true).expanded(some > 0 && some < offer.heads.len()).children(heads)
        };
        let universes = self.offered.iter().map(|(&universe, offers)| {
            let fixtures: Vec<_> = offers.iter().filter(fits).map(item_of_fixture).collect();
            (universe, fixtures)
        });
        let items =
            universes.filter(|(_, fixtures)| !fixtures.is_empty()).map(|(universe, fixtures)| {
                TreeItem::new(format!("universe {universe}"), universe_name(&self.show, universe))
                    .expanded(true)
                    .children(fixtures)
            });
        let mut named: Vec<_> = (self.show.groups.iter())
            .map(|(id, group)| (item_of_group(*id), &group.name))
            .filter(|(item, name)| {
                let name = name.to_lowercase();
                self.groups.contains_key(&**item)
                    && search.split_whitespace().all(|word| name.contains(word))
            })
            .collect();
        named.sort_by_key(|(_, name)| name.to_lowercase());
        let groups = named.into_iter().map(|(item, name)| TreeItem::new(item, name.clone()));
        let groups: Vec<_> = groups.collect();
        let groups = (!groups.is_empty()).then(|| {
            TreeItem::new("groups", tr!("Fixture groups")).expanded(true).children(groups)
        });
        let items: Vec<_> = items.chain(groups).collect();
        self.is_empty = items.is_empty();
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let entries = (0..).map_while(|row| tree.entry(row)).enumerate();
            let rows = entries.filter(|(_, entry)| {
                // A universe or group is not selected again, only what it stood for.
                if fixture_of(&entry.item().id).is_none() && head_of(&entry.item().id).is_none() {
                    return false;
                }
                let heads = self.heads_in(entry.item());
                let all = heads.iter().all(|head| chosen.contains(head));
                if all {
                    heads.iter().for_each(|head| _ = chosen.remove(head));
                }
                all
            });
            let rows: Vec<_> = rows.map(|(row, _)| row).collect();
            tree.set_selected_indices(rows, cx);
        });
        self.hidden = chosen;
        cx.notify();
    }

    /// A universe or fixture stands for everything below it that the search shows, unless some of
    /// that is selected itself. So what is highlighted is what is taken.
    fn chosen(&self, cx: &App) -> Vec<Head> {
        let tree = self.tree.read(cx);
        let rows = tree.selected_indices();
        let selected: Vec<_> = rows.iter().filter_map(|&row| tree.entry(row)).collect();
        let ids: BTreeSet<_> = selected.iter().map(|entry| &entry.item().id).collect();
        fn any_in(item: &TreeItem, ids: &BTreeSet<&SharedString>) -> bool {
            item.children.iter().any(|item| ids.contains(&item.id) || any_in(item, ids))
        }
        let shown = selected.iter().filter(|entry| !any_in(entry.item(), &ids));
        let mut seen = self.hidden.clone();
        let hidden = self.hidden.iter().copied();
        hidden
            .chain(
                shown
                    .flat_map(|entry| self.heads_in(entry.item()))
                    .filter(|head| seen.insert(*head)),
            )
            .collect()
    }

    /// Without heads to choose from, a fixture is its first head.
    fn heads_in(&self, item: &TreeItem) -> Vec<Head> {
        if !item.children.is_empty() {
            return item.children.iter().flat_map(|item| self.heads_in(item)).collect();
        }
        if let Some(group) = self.groups.get(&item.id) {
            return group.clone();
        }
        let whole = fixture_of(&item.id).map(|id| (id, 0));
        head_of(&item.id).or(whole).into_iter().collect()
    }
}

impl Render for FixturePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (show, groups) = (self.show.clone(), self.groups.clone());
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let colours = colours(cx);
            let fixture = fixture_of(&entry.item().id);
            let group = groups.get(&entry.item().id).map(Vec::len);
            let address = fixture.and_then(|id| show.fixtures.get(&id)).map(address_of);
            let line = h_flex()
                .id(entry.item().id.clone())
                .test_support()
                .w_full()
                .gap_2()
                .pl(rems(entry.depth() as f32))
                .child(match entry.is_folder() {
                    true => folder_sign(entry, cx).into_any_element(),
                    false => div().size_4().flex_shrink_0().into_any_element(),
                })
                .children(fixture.map(|_| QlcIcon::Fixture.image()))
                .children(group.map(|_| QlcIcon::Group.image()))
                .child(div().flex_1().min_w_0().truncate().child(entry.item().label.clone()))
                .children(
                    group.map(|many| {
                        number(many.to_string()).text_sm().text_color(colours.ink_muted)
                    }),
                )
                .children(
                    address.map(|address| number(address).text_sm().text_color(colours.ink_muted)),
                );
            tree_row(row, cx).child(line)
        });
        let chosen = self.chosen(cx).len();
        let selected = match self.has_heads {
            true => count!(chosen, "{count} head selected", "{count} heads selected"),
            false => count!(chosen, "{count} fixture selected", "{count} fixtures selected"),
        };
        v_flex()
            .h_96()
            .gap_2()
            .child(search_field(&self.search))
            .child(match self.is_empty {
                true => empty(tr!("No fixtures"), None, cx).into_any_element(),
                false => div().flex_1().min_h_0().child(list).into_any_element(),
            })
            .child(div().text_sm().text_color(colours(cx).ink_muted).child(selected))
    }
}

fn pick(
    title: &'static str,
    picker: Entity<FixturePicker>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<Head>, &mut App) + 'static,
) {
    let (shown, asked) = (picker.clone(), picker.clone());
    let ready = move |cx: &App| !asked.read(cx).chosen(cx).is_empty();
    let width = rems(28.0).to_pixels(window.rem_size());
    ask_when(title, picker.clone(), (tr!("Add"), ready), width, window, cx, move |_, cx| {
        let chosen = shown.read(cx).chosen(cx);
        let any = !chosen.is_empty();
        if any {
            then(chosen, cx);
        }
        any
    });
    picker.read(cx).search.clone().update(cx, |search, cx| search.focus(window, cx));
}

/// Asks for fixtures. `then` gets at least one.
pub fn pick_fixtures(
    show: Arc<Show>,
    without: BTreeSet<FixtureId>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<FixtureId>, &mut App) + 'static,
) {
    let without = without.into_iter().map(|id| (id, 0)).collect();
    let picker = cx.new(|cx| FixturePicker::new(show, false, &without, window, cx));
    pick(tr!("Add fixtures"), picker, window, cx, move |chosen, cx| {
        then(chosen.into_iter().map(|(id, _)| id).collect(), cx);
    });
}

/// Asks for heads, in the order in which they are shown. `then` gets at least one.
pub fn pick_heads(
    title: &'static str,
    show: Arc<Show>,
    without: BTreeSet<Head>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<Head>, &mut App) + 'static,
) {
    let picker = cx.new(|cx| FixturePicker::new(show, true, &without, window, cx));
    pick(title, picker, window, cx, then);
}
