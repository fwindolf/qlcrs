//! Chooses the input profile of a universe, which names the faders and buttons of its controller, and
//! keeps the profiles that the user made.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::radio::Radio;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, ProfileEntry, Request};
use qlcrs_core::{
    ButtonState, Command, ControllerLayout, InputProfile, InputProtocol, Show, WidgetKind,
    WidgetState,
};
use qlcrs_language::{text, tr, translate};

use super::lines::universe;
use super::profile_editor::edit_profile;
use crate::icons::QlcIcon;
use crate::session::{ControlUsed, Session, Status};
use crate::shared::controller::{ControlLook, controller, shows_layouts};
use crate::shared::dialog::choose;
use crate::shared::parts::{tool, toolbar, universe_name};
use crate::shared::tree::tree_row;
use crate::theme::colours;

actions!(profiles, [PressProfile]);

const LIST: &str = "ProfileList";
const NONE: &str = text!("None");

/// How long the control that was used last is marked, as in QLC+.
const USED: Duration = Duration::from_millis(300);

pub fn bindings() -> Vec<KeyBinding> {
    ["space", "enter"].map(|key| KeyBinding::new(key, PressProfile, Some(LIST))).into()
}

/// The controller of the selected profile.
struct Picture {
    name: String,
    /// Not there as long as the library has not answered.
    parts: Option<(Arc<ControllerLayout>, Arc<InputProfile>)>,
}

pub struct Profiles {
    session: Entity<Session>,
    /// What the list was made from.
    show: Arc<Show>,
    universe: u16,
    /// Those of the library.
    library: Vec<ProfileEntry>,
    /// The first one is no profile.
    rows: Vec<Option<String>>,
    /// The universe and its profile when the list last went to the chosen one.
    shown: Option<(u16, Option<String>)>,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    is_open: bool,
    is_connected: bool,
    /// Was saved, and is selected as soon as the list has it.
    awaited: Option<String>,
    /// Chosen, but its content is not here yet.
    wanted: Option<(u16, String)>,
    /// The profiles of the library that have a layout.
    layouts: BTreeSet<String>,
    picture: Option<Picture>,
    /// The pads whose buttons are on.
    lit: BTreeSet<u32>,
    /// What the controller of the universe has sent since it is shown.
    values: BTreeMap<u32, u8>,
    /// The control that was used last, until its mark goes.
    used: Option<(u32, Task<()>)>,
}

/// The names of the library, and those that only the show has.
fn all_names(library: &[ProfileEntry], show: &Show, now: Option<&String>) -> Vec<String> {
    let names = library.iter().map(|entry| &entry.name);
    let mut all: Vec<_> = names.chain(show.profiles.keys()).chain(now).cloned().collect();
    all.sort_by_key(|name| name.to_lowercase());
    all.dedup();
    all
}

impl Profiles {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, session, cx| {
            let session = session.read(cx);
            let is_connected = session.status == Status::Connected;
            let is_new = !Arc::ptr_eq(&this.show, &session.now().show);
            if is_connected && !this.is_connected && this.is_open {
                this.ask_for_names(cx);
            }
            this.is_connected = is_connected;
            if is_new {
                this.list(cx);
            }
            this.light_up(cx);
        })
        .detach();
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| {
            this.tree.update(cx, |tree, cx| tree.focus(window, cx));
        })
        .detach();
        cx.subscribe(&session, |this, _, used: &ControlUsed, cx| this.hear(used, cx)).detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.observe(&tree, |this, _, cx| this.draw(cx)).detach();
        let mut this = Self {
            show: Arc::default(),
            universe: 0,
            library: Vec::new(),
            rows: Vec::new(),
            shown: None,
            tree,
            way_in,
            is_open: false,
            is_connected: false,
            awaited: None,
            wanted: None,
            layouts: BTreeSet::new(),
            picture: None,
            lit: BTreeSet::new(),
            values: BTreeMap::new(),
            used: None,
            session,
        };
        this.list(cx);
        this
    }

    pub fn show(&mut self, universe: u16, cx: &mut Context<Self>) {
        if self.universe != universe {
            self.universe = universe;
            self.forget_values();
            self.light_up(cx);
            self.list(cx);
        }
    }

    /// The names are asked for again, because files may be new.
    pub fn open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        self.is_open = is_open;
        self.forget_values();
        self.light_up(cx);
        self.is_connected = self.session.read(cx).status == Status::Connected;
        if is_open && self.is_connected {
            self.ask_for_names(cx);
        }
    }

    fn light_up(&mut self, cx: &mut Context<Self>) {
        let now = self.session.read(cx).now();
        let lit = now.show.console.iter().filter_map(|(id, widget)| {
            let WidgetKind::Button(button) = &widget.kind else { return None };
            let control = button.trigger.control.filter(|it| it.universe == self.universe)?;
            let is_on = now.desk.get(id) == Some(&WidgetState::Button(ButtonState::On));
            is_on.then_some(control.channel)
        });
        let lit = lit.collect();
        if self.is_open && self.lit != lit {
            self.lit = lit;
            cx.notify();
        }
    }

    fn forget_values(&mut self) {
        self.values.clear();
        self.used = None;
    }

    fn hear(&mut self, used: &ControlUsed, cx: &mut Context<Self>) {
        if !self.is_open || used.universe != self.universe {
            return;
        }
        self.values.insert(used.channel, used.value);
        let ends = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(USED).await;
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.used = None;
                cx.notify();
            });
        });
        self.used = Some((used.channel, ends));
        cx.notify();
    }

    /// Gets the picture of the selected profile, if it has one.
    fn draw(&mut self, cx: &mut Context<Self>) {
        let selected = self.selected(cx);
        let Some(name) = selected
            .filter(|name| self.show.layouts.contains_key(name) || self.layouts.contains(name))
        else {
            if self.picture.take().is_some() {
                cx.notify();
            }
            return;
        };
        let layout = self.show.layouts.get(&name).cloned();
        let profile = self.show.profiles.get(&name).cloned();
        if let Some(parts) = layout.clone().zip(profile.clone()) {
            if self.picture.as_ref().is_none_or(|picture| picture.name != name) {
                self.keep_in_sight(cx);
            }
            self.picture = Some(Picture { name, parts: Some(parts) });
            return cx.notify();
        }
        if self.picture.as_ref().is_some_and(|picture| picture.name == name) {
            return;
        }
        self.picture = Some(Picture { name: name.clone(), parts: None });
        cx.notify();
        let (layout_answer, profile_answer) = self.session.update(cx, |session, cx| {
            let mut ask = |key| session.question(Request::LibraryItem(key), cx);
            (ask(LibraryKey::Layout(name.clone())), ask(LibraryKey::Profile(name.clone())))
        });
        cx.spawn(async move |this, cx| {
            let layout = match (layout, layout_answer.await) {
                (Some(layout), _) => layout,
                (None, Ok(Answer::LibraryItem(LibraryItem::Layout(layout)))) => layout,
                _ => return,
            };
            let profile = match (profile, profile_answer.await) {
                (Some(profile), _) => profile,
                (None, Ok(Answer::LibraryItem(LibraryItem::Profile(profile)))) => profile,
                _ => return,
            };
            // The window may be closed by now, or show another one.
            _ = this.update(cx, |this, cx| {
                let picture = this.picture.as_mut().filter(|picture| picture.name == name);
                if let Some(picture) = picture {
                    picture.parts = Some((layout, profile));
                    this.keep_in_sight(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The picture takes its room from the list.
    fn keep_in_sight(&mut self, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, _| {
            tree.scroll_to_item(tree.selected_index().unwrap_or_default(), ScrollStrategy::Nearest);
        });
    }

    fn chosen(&self) -> Option<String> {
        universe(&self.show, self.universe).profile
    }

    /// Lists the profiles, and brings the chosen one in sight if it is another one now.
    fn list(&mut self, cx: &mut Context<Self>) {
        self.show = self.session.read(cx).now().show.clone();
        let chosen = self.chosen();
        let before = self.tree.read(cx).selected_index();
        let selected = before.and_then(|at| self.rows.get(at).cloned());
        let shown = Some((self.universe, chosen.clone()));
        let is_new = std::mem::replace(&mut self.shown, shown.clone()) != shown;
        let names = all_names(&self.library, &self.show, chosen.as_ref());
        self.rows = [None].into_iter().chain(names.into_iter().map(Some)).collect();
        let awaited = self.awaited.take_if(|name| self.rows.contains(&Some(name.clone())));
        let is_awaited = awaited.is_some();
        let target = match awaited {
            Some(name) => Some(name),
            None => selected.filter(|_| !is_new).unwrap_or_else(|| chosen.clone()),
        };
        let at = self.rows.iter().position(|row| *row == target);
        let items = self.rows.iter().enumerate();
        let items: Vec<_> = items
            .map(|(at, name)| {
                TreeItem::new(
                    at.to_string(),
                    name.clone().unwrap_or_else(|| translate(NONE).into()),
                )
            })
            .collect();
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            tree.set_selected_index(at, cx);
            if is_new || is_awaited || at != before {
                tree.scroll_to_item(at.unwrap_or_default(), ScrollStrategy::Nearest);
            }
        });
        self.draw(cx);
        cx.notify();
    }

    fn ask_for_names(&mut self, cx: &mut Context<Self>) {
        let answer = self.session.update(cx, |session, cx| session.question(Request::Library, cx));
        cx.spawn(async move |this, cx| {
            if let Ok(Answer::Library(library)) = answer.await {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| {
                    this.library = library.profiles.clone();
                    this.layouts = library.layouts.clone();
                    // It can be another one by now.
                    this.picture = None;
                    this.list(cx);
                });
            }
        })
        .detach();
    }

    fn selected(&self, cx: &App) -> Option<String> {
        self.rows.get(self.tree.read(cx).selected_index()?)?.clone()
    }

    fn entry(&self, name: &str) -> Option<&ProfileEntry> {
        self.library.iter().find(|entry| entry.name == name)
    }

    /// The type, in the words of QLC+.
    fn kind(&self, name: &str) -> &'static str {
        let known = self.entry(name).map(|entry| entry.protocol);
        // The one in the show counts, as when it is chosen.
        let protocol = self.show.profiles.get(name).map(|profile| profile.protocol).or(known);
        protocol.map_or("", InputProtocol::name)
    }

    /// Gets the content of a profile, for as long as the project stays open.
    fn fetch(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Arc<InputProfile>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let request = Request::LibraryItem(LibraryKey::Profile(name));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        let opened = self.session.read(cx).opened;
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Answer::LibraryItem(LibraryItem::Profile(profile))) = answer.await else {
                return;
            };
            _ = this.update_in(cx, |this, window, cx| {
                if this.session.read(cx).opened == opened {
                    then(this, profile, window, cx);
                }
            });
        })
        .detach();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(None, window, cx);
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.selected(cx) else { return };
        match self.session.read(cx).ahead().profiles.get(&name).cloned() {
            Some(profile) => self.open_editor(Some(profile), window, cx),
            None => self.fetch(name, window, cx, |this, profile, window, cx| {
                this.open_editor(Some(profile), window, cx);
            }),
        }
    }

    fn open_editor(
        &mut self,
        profile: Option<Arc<InputProfile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = self.rows.iter().flatten().cloned().collect();
        let this = cx.weak_entity();
        edit_profile(self.session.clone(), profile, names, window, cx, move |name, cx| {
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.awaited = Some(name.to_owned());
                this.ask_for_names(cx);
            });
        });
    }

    fn can_delete(&self, cx: &App) -> bool {
        let selected = self.selected(cx);
        selected.and_then(|name| self.entry(&name)).is_some_and(|entry| entry.is_own)
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.selected(cx).filter(|_| self.can_delete(cx)) else { return };
        let show = self.session.read(cx).ahead();
        let uses = show.universes.iter();
        let uses = uses.filter(|(_, universe)| universe.profile.as_ref() == Some(&name));
        let uses: Vec<_> = uses.map(|(&id, _)| universe_name(&show, id)).collect();
        let mut question = tr!("Do you wish to permanently delete profile “{name}”?", name);
        if !uses.is_empty() {
            question =
                tr!("{question} Used by: {universes}.", question, universes = uses.join(", "));
        }
        let answer = choose(question, None, (&[text!("Delete"), text!("Cancel")], 1), window, cx);
        let opened = self.session.read(cx).opened;
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let deleted = this.update(cx, |this, cx| {
                let request = Request::DeleteProfile(name.clone());
                this.session.update(cx, |session, cx| session.question(request, cx))
            });
            // Otherwise the user was told why.
            let Ok(Ok(Answer::Done)) = (match deleted {
                Ok(answer) => Ok(answer.await),
                Err(error) => Err(error),
            }) else {
                return;
            };
            _ = this.update(cx, |this, cx| {
                if this.session.read(cx).opened == opened {
                    this.forget(&name, cx);
                }
                this.ask_for_names(cx);
            });
        })
        .detach();
    }

    /// As in QLC+, the universes lose a profile that was deleted.
    fn forget(&mut self, name: &str, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            let mut commands = Vec::new();
            for (&id, universe) in &show.universes {
                if universe.profile.as_deref() == Some(name) {
                    commands.extend(show.change_universe(id, |universe| universe.profile = None));
                }
            }
            if show.profiles.contains_key(name) {
                commands.push(Command::RemoveProfile(name.to_owned()));
            }
            if !commands.is_empty() {
                session.edit(tr!("Delete input profile {name}", name), commands, cx);
            }
        });
    }

    /// QLC+ keeps a profile only together with an input.
    fn can_choose(&self) -> bool {
        universe(&self.show, self.universe).input.is_some()
    }

    fn press(&mut self, cx: &mut Context<Self>) {
        let at = self.tree.read(cx).selected_index();
        if let Some(name) = at.and_then(|at| self.rows.get(at)).filter(|_| self.can_choose()) {
            self.choose(name.clone(), cx);
        }
    }

    fn choose(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let id = self.universe;
        self.wanted = name.clone().map(|name| (id, name));
        let Some(name) = name else { return self.put(id, None, Vec::new(), cx) };
        // The one in the show counts, because the show was made with it.
        let show = self.session.read(cx).ahead();
        if show.profiles.contains_key(&name) {
            return self.put(id, Some(name), Vec::new(), cx);
        }
        let key = self.layouts.contains(&name).then(|| LibraryKey::Layout(name.clone()));
        let (answer, layout) = self.session.update(cx, |session, cx| {
            let mut ask = |key| session.question(Request::LibraryItem(key), cx);
            (ask(LibraryKey::Profile(name.clone())), key.map(ask))
        });
        let opened = self.session.read(cx).opened;
        cx.spawn(async move |this, cx| {
            let Ok(Answer::LibraryItem(LibraryItem::Profile(profile))) = answer.await else {
                return;
            };
            let mut commands = vec![Command::PutProfile(profile.clone())];
            if let Some(layout) = layout
                && let Ok(Answer::LibraryItem(LibraryItem::Layout(layout))) = layout.await
                && layout.check(&profile).is_ok()
            {
                commands.push(Command::PutLayout(layout));
            }
            _ = this.update(cx, |this, cx| {
                // Another one or another project may be open by now.
                if this.wanted.as_ref() == Some(&(id, name.clone()))
                    && this.session.read(cx).opened == opened
                {
                    this.put(id, Some(name), commands, cx);
                }
            });
        })
        .detach();
    }

    fn put(
        &mut self,
        id: u16,
        name: Option<String>,
        mut commands: Vec<Command>,
        cx: &mut Context<Self>,
    ) {
        self.wanted = None;
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            if universe(&show, id).profile == name {
                return;
            }
            let label = tr!("Profile of {universe}", universe = universe_name(&show, id));
            commands.extend(show.change_universe(id, |universe| universe.profile = name));
            session.edit(label, commands, cx);
        });
        cx.notify();
    }
}

impl Render for Profiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_choose = self.can_choose();
        let chosen = self.chosen();
        let this = cx.entity();
        let list = tree(&self.tree, move |row, entry, _, _, cx| {
            let Some(name) = this.read(cx).rows.get(row).cloned() else { return tree_row(row, cx) };
            let label = entry.item().label.clone();
            let chooses = this.clone();
            let kind = name.as_ref().map_or("", |name| this.read(cx).kind(name));
            let radio = Radio::new(SharedString::from(format!("profile {label}")))
                .accessibility_label(label.clone())
                // The list takes the keys.
                .tab_stop(false)
                .checked(name == chosen)
                .disabled(!can_choose)
                .on_click(move |_, window, cx| {
                    chooses.update(cx, |this, cx| {
                        this.tree.update(cx, |tree, cx| tree.focus(window, cx));
                        this.choose(name.clone(), cx);
                    });
                });
            let edits = this.clone();
            tree_row(row, cx).child(
                h_flex()
                    .id(SharedString::from(format!("profile-row {label}")))
                    .test_support()
                    .w_full()
                    .gap_2()
                    .child(radio)
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .child(
                        div()
                            .w_20()
                            .flex_shrink_0()
                            .text_sm()
                            .text_color(colours(cx).ink_muted)
                            .child(kind),
                    )
                    .on_click(move |event, window, cx| {
                        if event.click_count() == 2 {
                            edits.update(cx, |this, cx| this.edit(window, cx));
                        }
                    }),
            )
        });
        let hint = (!can_choose).then(|| {
            let text = tr!("A profile needs an input. Choose one in “Mapping”.");
            div().px_3().py_2().text_sm().text_color(colours(cx).ink_muted).child(text)
        });
        let list = div()
            .key_context(LIST)
            // Shift and Tab would come back to the tree otherwise.
            .when(!self.tree.focus_handle(cx).contains_focused(window, cx), |list| {
                list.track_focus(&self.way_in)
            })
            .on_action(cx.listener(|this, _: &PressProfile, _, cx| this.press(cx)))
            .flex_1()
            .min_h_0()
            .child(list);
        let is_any = self.selected(cx).is_some();
        let can_delete = self.can_delete(cx);
        let why_not = match is_any && !can_delete {
            true => tr!("Only profiles that were made here can be deleted"),
            false => tr!("Delete the selected input profile"),
        };
        let bar = toolbar(cx)
            .child(
                tool("add-profile", QlcIcon::Add, tr!("Create a new input profile"), true)
                    .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
            )
            .child(
                tool("delete-profile", QlcIcon::Delete, why_not, can_delete)
                    .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
            )
            .child(
                tool("edit-profile", QlcIcon::Edit, tr!("Edit the selected input profile"), is_any)
                    .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx))),
            );
        let picture = self.picture.as_ref().filter(|_| shows_layouts(cx));
        let picture = picture.and_then(|picture| picture.parts.as_ref());
        let picture = picture.map(|(layout, profile)| {
            // The buttons of the console are for the controller that the universe has.
            let is_chosen = self.chosen().as_ref() == Some(&layout.profile);
            let lights = is_chosen.then(|| self.show.pad_colours(self.universe));
            let lights = lights.unwrap_or_default();
            let used = self.used.as_ref().map(|(channel, _)| *channel);
            let look = |channel| ControlLook {
                light: lights.get(&channel).copied().map(rgb),
                glows: is_chosen && self.lit.contains(&channel),
                value: self.values.get(&channel).copied(),
                is_used: used == Some(channel),
            };
            // The list needs its room, too.
            let rem = window.rem_size();
            let high =
                ((window.viewport_size().height - rem * 17.5) * 0.5).clamp(rem * 6.0, rem * 28.0);
            let most = size(rem * 40.0, high);
            h_flex()
                .flex_shrink_0()
                .justify_center()
                .p_3()
                .border_t_1()
                .border_color(colours(cx).line)
                .child(controller("controller", layout, profile, most, &look, cx))
        });
        v_flex().size_full().child(bar).children(hint).child(list).children(picture)
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_api::ProfileEntry;
    use qlcrs_core::{InputProtocol, Show};

    use super::all_names;

    #[test]
    fn a_profile_that_only_the_project_has_is_in_the_list() {
        let library = ["Beta", "alpha"].map(|name| ProfileEntry {
            name: name.into(),
            protocol: InputProtocol::Midi,
            is_own: false,
        });
        let own = "Gamma".to_owned();
        let all = all_names(&library, &Show::default(), Some(&own));
        assert_eq!(all, ["alpha", "Beta", "Gamma"]);
    }
}
