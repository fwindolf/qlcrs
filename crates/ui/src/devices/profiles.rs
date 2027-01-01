//! Chooses the input profile of a universe, which names the faders and buttons of its controller.

use std::sync::Arc;

use gpui_kit::component::radio::Radio;
use gpui_kit::component::tree::{TreeItem, TreeState, tree};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, Request};
use qlcrs_core::{Command, Show};

use super::lines::universe;
use crate::session::{Session, Status};
use crate::shared::parts::universe_name;
use crate::shared::tree::tree_row;
use crate::theme::colours;

actions!(profiles, [PressProfile]);

const LIST: &str = "ProfileList";
const NONE: &str = "None";

pub fn bindings() -> Vec<KeyBinding> {
    ["space", "enter"].map(|key| KeyBinding::new(key, PressProfile, Some(LIST))).into()
}

pub struct Profiles {
    session: Entity<Session>,
    /// What the list was made from.
    show: Arc<Show>,
    universe: u16,
    /// Those of the library.
    names: Vec<String>,
    /// The first one is no profile.
    rows: Vec<Option<String>>,
    /// The universe and its profile when the list last went to the chosen one.
    shown: Option<(u16, Option<String>)>,
    tree: Entity<TreeState>,
    /// Passes the focus on to the tree.
    way_in: FocusHandle,
    is_open: bool,
    is_connected: bool,
    /// Chosen, but its content is not here yet.
    wanted: Option<(u16, String)>,
}

/// The names of the library, and those that only the show has.
fn all_names(names: &[String], show: &Show, now: Option<&String>) -> Vec<String> {
    let mut all: Vec<_> = names.iter().chain(show.profiles.keys()).chain(now).cloned().collect();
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
        })
        .detach();
        // The tree itself cannot be reached with Tab.
        let way_in = cx.focus_handle().tab_stop(true);
        cx.on_focus(&way_in, window, |this, window, cx| {
            this.tree.update(cx, |tree, cx| tree.focus(window, cx));
        })
        .detach();
        let mut this = Self {
            show: Arc::default(),
            universe: 0,
            names: Vec::new(),
            rows: Vec::new(),
            shown: None,
            tree: cx.new(|cx| TreeState::new(cx)),
            way_in,
            is_open: false,
            is_connected: false,
            wanted: None,
            session,
        };
        this.list(cx);
        this
    }

    pub fn show(&mut self, universe: u16, cx: &mut Context<Self>) {
        if self.universe != universe {
            self.universe = universe;
            self.list(cx);
        }
    }

    /// The names are asked for again, because files may be new.
    pub fn open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        self.is_open = is_open;
        self.is_connected = self.session.read(cx).status == Status::Connected;
        if is_open && self.is_connected {
            self.ask_for_names(cx);
        }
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
        let names = all_names(&self.names, &self.show, chosen.as_ref());
        self.rows = [None].into_iter().chain(names.into_iter().map(Some)).collect();
        let target = selected.filter(|_| !is_new).unwrap_or_else(|| chosen.clone());
        let at = self.rows.iter().position(|row| *row == target);
        let items = self.rows.iter().enumerate();
        let items: Vec<_> = items
            .map(|(at, name)| {
                TreeItem::new(at.to_string(), name.clone().unwrap_or_else(|| NONE.into()))
            })
            .collect();
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            tree.set_selected_index(at, cx);
            if is_new || at != before {
                tree.scroll_to_item(at.unwrap_or_default(), ScrollStrategy::Nearest);
            }
        });
        cx.notify();
    }

    fn ask_for_names(&mut self, cx: &mut Context<Self>) {
        let answer = self.session.update(cx, |session, cx| session.question(Request::Library, cx));
        cx.spawn(async move |this, cx| {
            if let Ok(Answer::Library(library)) = answer.await {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| {
                    this.names = library.profiles.clone();
                    this.list(cx);
                });
            }
        })
        .detach();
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
        let Some(name) = name else { return self.put(id, None, None, cx) };
        // The one in the show counts, because the show was made with it.
        if self.session.read(cx).ahead().profiles.contains_key(&name) {
            return self.put(id, Some(name), None, cx);
        }
        let request = Request::LibraryItem(LibraryKey::Profile(name.clone()));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        let opened = self.session.read(cx).opened;
        cx.spawn(async move |this, cx| {
            let Ok(Answer::LibraryItem(LibraryItem::Profile(profile))) = answer.await else {
                return;
            };
            _ = this.update(cx, |this, cx| {
                // Another one or another project may be open by now.
                if this.wanted.as_ref() == Some(&(id, name.clone()))
                    && this.session.read(cx).opened == opened
                {
                    this.put(id, Some(name), Some(Command::PutProfile(profile)), cx);
                }
            });
        })
        .detach();
    }

    fn put(
        &mut self,
        id: u16,
        name: Option<String>,
        profile: Option<Command>,
        cx: &mut Context<Self>,
    ) {
        self.wanted = None;
        self.session.update(cx, |session, cx| {
            let show = session.ahead();
            if universe(&show, id).profile == name {
                return;
            }
            let label = format!("Profile of {}", universe_name(&show, id));
            let commands = show.change_universe(id, |universe| universe.profile = name);
            session.edit(label, profile.into_iter().chain(commands).collect(), cx);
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
            let Some(name) = this.read(cx).rows.get(row).cloned() else { return tree_row(row) };
            let (label, this) = (entry.item().label.clone(), this.clone());
            let radio = Radio::new(SharedString::from(format!("profile {label}")))
                .label(label)
                // The list takes the keys.
                .tab_stop(false)
                .checked(name == chosen)
                .disabled(!can_choose)
                .on_click(move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.tree.update(cx, |tree, cx| tree.focus(window, cx));
                        this.choose(name.clone(), cx);
                    });
                });
            tree_row(row).child(h_flex().child(radio))
        });
        let hint = (!can_choose).then(|| {
            let text = "A profile needs an input. Choose one in \"Mapping\".";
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
        v_flex().size_full().children(hint).child(list)
    }
}

#[cfg(test)]
mod tests {
    use qlcrs_core::Show;

    use super::all_names;

    #[test]
    fn a_profile_that_only_the_project_has_is_in_the_list() {
        let library = ["Beta".to_owned(), "alpha".to_owned()];
        let own = "Gamma".to_owned();
        let all = all_names(&library, &Show::default(), Some(&own));
        assert_eq!(all, ["alpha", "Beta", "Gamma"]);
    }
}
