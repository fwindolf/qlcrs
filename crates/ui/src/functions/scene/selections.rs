//! Groups of fixtures with a name, which one click selects. All scenes of the show have the same.

use std::collections::BTreeSet;

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use qlcrs_core::{Command, FixtureId, SelectionGroup, Show};
use qlcrs_language::{count, tr};

use super::{SceneEditor, View};
use crate::icons::QlcIcon;
use crate::shared::name_dialog::ask_name;
use crate::shared::parts::{stays_selected, tool};
use crate::shared::sent_dialog::Taken;

/// The groups after a name was typed, for the group that had the name `old` or for a new one of these fixtures.
fn named(
    groups: &[SelectionGroup],
    old: Option<&str>,
    fixtures: &BTreeSet<FixtureId>,
    name: String,
) -> Result<Vec<SelectionGroup>, String> {
    if name.chars().count() > SelectionGroup::LONGEST_NAME {
        return Err(tr!(
            "A name can have at most {most} characters here.",
            most = SelectionGroup::LONGEST_NAME
        ));
    }
    if old != Some(&name) && groups.iter().any(|group| group.name == name) {
        return Err(tr!("There is a selection group with this name already.").into());
    }
    let mut groups = groups.to_vec();
    match old {
        None => groups.push(SelectionGroup { name, fixtures: fixtures.clone() }),
        Some(old) => match groups.iter_mut().find(|group| group.name == old) {
            Some(group) => group.name = name,
            None => return Err(tr!("Somebody else has changed this selection group.").into()),
        },
    }
    Ok(groups)
}

fn find<'a>(show: &'a Show, name: &str) -> Option<&'a SelectionGroup> {
    show.selection_groups.iter().find(|group| group.name == name)
}

impl SceneEditor {
    /// The fixtures of a group that are in the scene.
    fn members(&self, group: &SelectionGroup, cx: &App) -> BTreeSet<FixtureId> {
        self.fixtures(cx).into_iter().filter(|id| group.fixtures.contains(id)).collect()
    }

    /// With Ctrl or Shift, what is selected stays selected.
    fn select_group(&mut self, name: &str, adds: bool, cx: &mut Context<Self>) {
        // A value that is still typed is for what is selected now.
        self.take_typed(None, cx);
        let Some(group) = find(self.show(cx), name) else { return };
        let members = self.members(group, cx);
        // Only the selected fixtures of a page with several of them can be seen.
        if self.view == View::Groups || self.tab(cx).is_some() {
            let has_tabs = self.session.read(cx).scene_tools.has_tabs;
            self.show_view(if has_tabs { View::General } else { View::Fixtures }, None, cx);
        }
        // Nobody may see them any more, and copying would still take them.
        self.picked.clear();
        self.anchor = members.first().copied();
        if !adds {
            self.selected.clear();
        }
        self.selected.extend(members);
        cx.notify();
    }

    fn ask_group_name(&self, old: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (session, fixtures) = (self.session.clone(), self.selected.clone());
        let texts = match old {
            Some(_) => (tr!("Rename the selection group"), tr!("Name"), tr!("Rename")),
            None => (tr!("New selection group"), tr!("Name"), tr!("Create")),
        };
        let (asked, now) = (session.clone(), old.clone().unwrap_or_default());
        let take = move |name: String, _, cx: &mut App| {
            let show = session.read(cx).ahead();
            match named(&show.selection_groups, old.as_deref(), &fixtures, name) {
                Ok(groups) if groups == show.selection_groups => Taken::Nothing,
                Ok(groups) => {
                    let what = match old {
                        Some(_) => tr!("Rename the selection group"),
                        None => tr!("New selection group"),
                    };
                    Taken::Change((what.into(), vec![Command::SetSelectionGroups(groups)]))
                }
                Err(why) => Taken::Refused(why),
            }
        };
        ask_name(texts, now, asked, window, cx, take, |_, _| {});
    }

    fn change_group(
        &self,
        what: &str,
        change: impl FnOnce(&mut Vec<SelectionGroup>),
        cx: &mut Context<Self>,
    ) {
        let known = &self.session.read(cx).ahead().selection_groups;
        let mut groups = known.clone();
        change(&mut groups);
        if groups == *known {
            return;
        }
        self.session.update(cx, |session, cx| {
            session.edit(what.into(), vec![Command::SetSelectionGroups(groups)], cx);
        });
    }

    /// A button for each group, and one that makes another group of what is selected.
    pub(super) fn group_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let show = self.show(cx).clone();
        let sees_selection = self.tab(cx).is_none();
        let selected = Some(&self.selected).filter(|all| sees_selection && !all.is_empty());
        let mut buttons: Vec<_> = show
            .selection_groups
            .iter()
            .map(|group| self.group_button(group, selected, cx).into_any_element())
            .collect();
        let is_full = show.selection_groups.len() >= SelectionGroup::MOST;
        let name = match (is_full, selected) {
            (true, _) => tr!("New selection group: at most {most}", most = SelectionGroup::MOST),
            (false, None) => tr!("New selection group: select fixtures first").into(),
            (false, Some(_)) => tr!("Keep the selected fixtures as a selection group").into(),
        };
        let add = tool("new-selection", QlcIcon::Add, name, !is_full && selected.is_some());
        let add = add.small().on_click(cx.listener(|this, _, window, cx| {
            this.ask_group_name(None, window, cx);
        }));
        buttons.push(add.into_any_element());
        buttons
    }

    fn group_button(
        &self,
        group: &SelectionGroup,
        selected: Option<&BTreeSet<FixtureId>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let members = self.members(group, cx);
        let hint = match members.len() {
            0 => tr!("{name}: none of its fixtures is in this scene", name = group.name),
            count => {
                let fixtures = count!(count, "{count} fixture", "{count} fixtures");
                tr!("{name}: selects {fixtures}", name = group.name, fixtures)
            }
        };
        let is_on = selected == Some(&members);
        let name = SharedString::from(group.name.clone());
        let clicked = name.clone();
        let button = Button::new(SharedString::from(format!("selection-{name}")))
            .small()
            .label(name.clone())
            .tooltip(hint)
            .disabled(members.is_empty())
            .toggled(is_on)
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let modifiers = event.modifiers();
                this.select_group(&clicked, modifiers.secondary(cx) || modifiers.shift, cx);
            }));
        let button = if is_on { stays_selected(button, cx) } else { button };
        let this = cx.entity();
        div()
            .id(SharedString::from(format!("selection-menu-{name}")))
            .test_support()
            .child(button)
            .context_menu(move |menu, _, cx| {
                let can_take = this.read(cx).tab(cx).is_none() && !this.read(cx).selected.is_empty();
                let entry = |text: &'static str, act: fn(&mut Self, String, &mut Window, &mut Context<Self>)| {
                    let (this, name) = (this.clone(), name.to_string());
                    PopupMenuItem::new(text).on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| act(this, name.clone(), window, cx));
                    })
                };
                menu.item(entry(tr!("Rename…"), |this, name, window, cx| {
                    this.ask_group_name(Some(name), window, cx);
                }))
                .item(entry(tr!("Replace with the selected fixtures"), Self::refill_group).disabled(!can_take))
                .item(entry(tr!("Delete"), Self::delete_group))
            })
    }

    fn refill_group(&mut self, name: String, _: &mut Window, cx: &mut Context<Self>) {
        let mut fixtures = self.selected.clone();
        if let Some(group) = find(self.show(cx), &name) {
            // Nobody sees here those that are not in this scene.
            let members = self.members(group, cx);
            fixtures.extend(group.fixtures.difference(&members));
        }
        let change = |groups: &mut Vec<SelectionGroup>| {
            if let Some(group) = groups.iter_mut().find(|group| group.name == name) {
                group.fixtures = fixtures;
            }
        };
        self.change_group(tr!("Change the selection group"), change, cx);
    }

    fn delete_group(&mut self, name: String, _: &mut Window, cx: &mut Context<Self>) {
        let change = |groups: &mut Vec<SelectionGroup>| groups.retain(|group| group.name != name);
        self.change_group(tr!("Delete the selection group"), change, cx);
    }
}
