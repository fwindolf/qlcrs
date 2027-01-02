//! The window that adds fixtures, or changes one: its type, name and address.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::button::Button;
use gpui_kit::component::group_box::GroupBox;
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::tree::{TreeEvent, TreeItem, TreeState, tree};
use gpui_kit::component::{
    Disableable as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::{Answer, FixtureType, LibraryItem, LibraryKey, OnlineState, OnlineType, Request};
use qlcrs_core::{
    Command, DefKey, Fixture, FixtureDef, FixtureId, FixtureLook, GenericMode, GroupId,
    NewFixtures, Obstacle, Show, UNIVERSE_SIZE, change_fixture,
};
use qlcrs_language::{count, heard, text, tr};

use super::address_tool::ask_for_address;
use super::definition::{Start, edit_definition};
use super::online::{FocusedRows, Online, problem_line, title_of, type_list};
use super::update_library::{update_library, what_moves};
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::shared::dialog::{ask_when, choose, tell};
use crate::shared::file::pick_file;
use crate::shared::number_field::NumberField;
use crate::shared::parts::{empty, form_line, number, tool, universe_name};
use crate::shared::tree::{fits, folder_sign, search_field, tree_row};
use crate::theme::{colours, sizes};

/// In rems.
const WIDTH: f32 = 60.0;
const HEIGHT: f32 = 34.0;
const HEAD_AND_FOOT: f32 = 13.0;

/// So many rows are in sight.
const ONLINE_ROWS: usize = 4;
const SMALL_ONLINE_ROWS: usize = 1;

/// The dimmers of QLC+, which have as many channels as the user wants.
const GENERIC: &str = "Generic";

type Then = Rc<dyn Fn(Filled, &mut App)>;

type Choice = SelectState<Vec<SharedString>>;

#[derive(Clone, Copy)]
pub enum Purpose {
    /// Adds fixtures, also to this group.
    Add(Option<GroupId>),
    Change(FixtureId),
}

/// What the next form starts with.
#[derive(Clone, Default)]
pub struct Remembered {
    universe: u16,
    /// The makers that are open.
    makers: BTreeSet<SharedString>,
}

/// What a form was filled with.
pub struct Filled {
    /// For undo.
    pub label: String,
    pub commands: Vec<Command>,
    /// The fixture to select.
    pub fixture: FixtureId,
    /// For the next form.
    pub remembered: Remembered,
}

pub struct FixtureForm {
    session: Entity<Session>,
    /// What the fixture is for: the open show, or fixtures that are still being put together.
    show: Arc<Show>,
    /// [`Session::opened`] of the project that the fixture is for.
    opened: u64,
    purpose: Purpose,
    then: Then,
    /// By maker, with the generic ones last, as in QLC+.
    types: Vec<(String, Vec<String>)>,
    /// What the library has. The show can have others.
    library: BTreeSet<DefKey>,
    /// The types that the library has a look for.
    looks: BTreeSet<DefKey>,
    /// What the type looks like, as soon as the library has answered.
    look: Option<Arc<FixtureLook>>,
    search: Entity<InputState>,
    tree: Entity<TreeState>,
    /// The makers that are open without a search.
    open: BTreeSet<SharedString>,
    /// How many types fit the search.
    found: usize,
    /// Those that the library does not have.
    online: Online,
    online_rows: FocusedRows,
    online_scroll: UniformListScrollHandle,
    /// Why the last search or download did not work.
    problem: Option<SharedString>,
    /// The file of the type that comes from there now.
    loading: Option<String>,
    /// The type that is selected, as soon as its definition is here.
    def: Option<Arc<FixtureDef>>,
    /// The type whose definition was asked for last.
    wanted: Option<DefKey>,
    name: Entity<InputState>,
    /// The user gave the name. Otherwise it is that of the type.
    is_named: bool,
    mode: Entity<Choice>,
    universe: Entity<Choice>,
    address: Entity<NumberField>,
    /// Of a dimmer.
    channels: Entity<NumberField>,
    amount: Entity<NumberField>,
    gap: Entity<NumberField>,
    _waits: Task<()>,
    /// Opens a file, or asks whether the show follows a change.
    _opens: Task<()>,
    _loads: Task<()>,
}

fn item_of(key: &DefKey) -> SharedString {
    format!("type {}", key.0).into()
}

fn type_of(item: &str) -> Option<DefKey> {
    item.strip_prefix("type ").map(|key| DefKey(key.to_owned()))
}

fn dimmers(channels: usize) -> Arc<FixtureDef> {
    let mut def = Arc::new(FixtureDef::generic(GENERIC, GENERIC));
    GenericMode::dimmers(channels).add_to(&mut def);
    def
}

fn is_dimmer(def: &FixtureDef) -> bool {
    def.manufacturer == GENERIC && def.model == GENERIC
}

/// Everything in the library and in the show, by maker.
fn by_maker(library: &[FixtureType], show: &Show) -> Vec<(String, Vec<String>)> {
    let mut makers: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let of_show = show.definitions.values().map(|def| (&*def.manufacturer, &*def.model));
    // Those are made for a panel, or for a fixture whose type is not known.
    let of_show = of_show.filter(|&it| it != (GENERIC, "RGBPanel") && it.0 != "Unknown");
    let of_library = library.iter().map(|it| (&*it.manufacturer, &*it.model));
    for (maker, model) in of_show.chain(of_library).chain([(GENERIC, GENERIC)]) {
        makers.entry(maker).or_default().insert(model);
    }
    let mut makers: Vec<_> = makers
        .into_iter()
        .map(|(maker, models)| (maker.to_owned(), models.into_iter().map(str::to_owned).collect()))
        .collect();
    let by_name = |name: &String| name.to_lowercase();
    makers.sort_by_key(|(maker, _): &(String, Vec<String>)| (maker == GENERIC, by_name(maker)));
    for (_, models) in &mut makers {
        models.sort_by_key(by_name);
    }
    makers
}

/// For a field that chooses one of them, up to `at` at least.
pub(super) fn universe_names(show: &Show, at: u16) -> Vec<SharedString> {
    let many = show.universe_range().end.max(at.saturating_add(1));
    (0..many).map(|universe| universe_name(show, universe).into()).collect()
}

impl FixtureForm {
    fn new(
        session: Entity<Session>,
        rig: Option<Arc<Show>>,
        purpose: Purpose,
        remembered: Remembered,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Quick search")));
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                this.list(window, cx);
            }
        })
        .detach();
        let tree = cx.new(|cx| TreeState::new(cx));
        cx.subscribe(&tree, |this, _, event: &TreeEvent, cx| {
            if this.search.read(cx).value().trim().is_empty() {
                match event {
                    TreeEvent::Expanded(maker) => this.open.insert(maker.clone()),
                    TreeEvent::Collapsed(maker) => this.open.remove(maker),
                };
            }
        })
        .detach();
        cx.observe_in(&tree, window, |this, tree, window, cx| {
            let Some(item) = tree.read(cx).selected_item().map(|item| item.id.clone()) else {
                return;
            };
            match type_of(&item) {
                Some(key) => this.want(key, window, cx),
                None => this.forget(window, cx),
            }
        })
        .detach();
        let follows = rig.is_none();
        let show = rig.unwrap_or_else(|| session.read(cx).now().show.clone());
        let before = match purpose {
            Purpose::Add(_) => None,
            Purpose::Change(id) => show.fixtures.get(&id).cloned(),
        };
        cx.observe(&session, move |this, session, cx| {
            let session = session.read(cx);
            // Another project has other fixtures. Then nothing fits any more.
            if follows && this.opened == session.opened {
                this.show = session.now().show.clone();
            }
            cx.notify();
        })
        .detach();

        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&name, |this, name, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.is_named = !name.read(cx).value().is_empty();
            }
        })
        .detach();
        // The first one with room, if the last one that was used is full.
        let at = match &before {
            Some(fixture) => fixture.universe,
            None => {
                let last =
                    Some(remembered.universe).filter(|it| show.universe_range().contains(it));
                let last = last.filter(|&it| show.free_address_in(it, 1, None).is_some());
                last.or_else(|| Some(show.free_address(1)?.0)).unwrap_or(0)
            }
        };
        let universes = universe_names(&show, at);
        let at = Some(IndexPath::default().row(at.into()));
        let universe = cx.new(|cx| SelectState::new(universes, at, window, cx));
        cx.subscribe_in(&universe, window, |this, _, _: &SelectEvent<Vec<SharedString>>, w, cx| {
            this.take_address(w, cx);
        })
        .detach();
        let mode = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe(&mode, |_, _, _: &SelectEvent<Vec<SharedString>>, cx| cx.notify()).detach();
        let last = UNIVERSE_SIZE as u32;
        let mut field = |id, label, value, range| {
            let field =
                cx.new(|cx| NumberField::new(id, label, value, range, window, cx).aligned());
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let address = before.as_ref().map_or(1, |fixture| u32::from(fixture.address) + 1);
        let channels = before.as_ref().map_or(1, |fixture| show.channel_count(fixture) as u32);
        let mut this = Self {
            address: field("address", tr!("Address"), address, 1..=last),
            channels: field("dimmer-channels", tr!("Channels"), channels, 1..=last),
            amount: field("quantity", tr!("Quantity"), 1, 1..=last),
            gap: field("gap", tr!("Address gap"), 0, 0..=last - 1),
            opened: session.read(cx).opened,
            session,
            purpose,
            then,
            types: Vec::new(),
            library: BTreeSet::new(),
            looks: BTreeSet::new(),
            look: None,
            search,
            tree,
            open: remembered.makers,
            found: 0,
            online: Online::default(),
            online_rows: FocusedRows::default(),
            online_scroll: UniformListScrollHandle::new(),
            problem: None,
            loading: None,
            def: None,
            wanted: None,
            name,
            is_named: before.is_some(),
            mode,
            universe,
            _waits: Task::ready(()),
            _opens: Task::ready(()),
            _loads: Task::ready(()),
            show,
        };
        this.types = by_maker(&[], &this.show);
        this.ask_for_library(window, cx);
        match before.and_then(|it| Some((this.show.definitions.get(&it.def)?.clone(), it))) {
            Some((def, before)) => {
                this.open.insert(def.manufacturer.clone().into());
                this.name.update(cx, |name, cx| name.set_value(before.name, window, cx));
                this.take(def, Some(&before.mode), window, cx);
            }
            None => {
                this.open.insert(GENERIC.into());
                this.take(dimmers(1), None, window, cx);
                this.take_free_address(window, cx);
            }
        }
        this.list(window, cx);
        this
    }

    fn ask_for_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_for_library_with(None, window, cx);
    }

    /// Selects a type that is new there.
    fn ask_for_library_with(
        &mut self,
        new: Option<DefKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = self.session.update(cx, |session, cx| session.question(Request::Library, cx));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Answer::Library(library)) = answer.await {
                // The window may be closed by now.
                _ = this.update_in(cx, |this, window, cx| {
                    this.types = by_maker(&library.fixtures, &this.show);
                    let all = library.fixtures.iter();
                    this.library = all.map(|it| DefKey::new(&it.manufacturer, &it.model)).collect();
                    this.looks = library.looks.clone();
                    this.ask_for_look(cx);
                    if let Some(new) = new {
                        let is_it =
                            |it: &&FixtureType| DefKey::new(&it.manufacturer, &it.model) == new;
                        let maker = library.fixtures.iter().find(is_it).map(|it| &it.manufacturer);
                        this.open.extend(maker.map(|maker| maker.clone().into()));
                        this.search.update(cx, |search, cx| search.set_value("", window, cx));
                        this.want(new, window, cx);
                    }
                    this.list(window, cx);
                });
            }
        })
        .detach();
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search.read(cx).value();
        let searching = !search.trim().is_empty();
        self.found = 0;
        let mut items = Vec::new();
        for (maker, models) in &self.types {
            let models: Vec<_> =
                models.iter().filter(|model| fits(&format!("{maker} {model}"), &search)).collect();
            if models.is_empty() {
                continue;
            }
            self.found += models.len();
            let is_open = searching || self.open.contains(maker.as_str());
            let models = models
                .into_iter()
                .map(|model| TreeItem::new(item_of(&DefKey::new(maker, model)), model.clone()));
            let item = TreeItem::new(maker.clone(), maker.clone());
            items.push(item.expanded(is_open).children(models));
        }
        let selected = self.wanted.as_ref().map(item_of);
        let is_listed = self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            let row = selected.and_then(|item| tree.index_of(&item));
            tree.set_selected_index(row, cx);
            tree.scroll_to_item(row.unwrap_or(0), ScrollStrategy::Center);
            row.is_some()
        });
        // Nobody adds what the search hides. An empty list has nothing to scroll to.
        if !is_listed {
            self.forget(window, cx);
        }
        cx.notify();
    }

    /// No type is selected any more. A fixture that is changed keeps the one it has.
    fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes().is_some() || self.wanted.is_none() {
            return;
        }
        (self.wanted, self.def, self._waits) = (None, None, Task::ready(()));
        if !self.is_named {
            self.name.update(cx, |field, cx| field.set_value("", window, cx));
        }
        self.mode.update(cx, |field, cx| {
            field.set_items(Vec::new(), window, cx);
            field.set_selected_index(None, window, cx);
        });
        cx.notify();
    }

    /// Gets the definition of a type that was selected.
    fn want(&mut self, key: DefKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.wanted.as_ref() == Some(&key) {
            return;
        }
        self.wanted = Some(key.clone());
        if key == DefKey::new(GENERIC, GENERIC) {
            self.take(dimmers(1), None, window, cx);
            self.take_address(window, cx);
            return;
        }
        // Until then nothing can be added, or it would be of the type before.
        self.def = None;
        let request = Request::LibraryItem(LibraryKey::Definition(key.clone()));
        // The library may not have it any more.
        let known = self.show.definitions.get(&key).cloned();
        let answer = known
            .is_none()
            .then(|| self.session.update(cx, |session, cx| session.question(request, cx)));
        self._waits = cx.spawn_in(window, async move |this, cx| {
            let def = match (known, answer) {
                (Some(known), _) => known,
                (None, Some(answer)) => {
                    let Ok(Answer::LibraryItem(LibraryItem::Definition(def))) = answer.await else {
                        // The user was told, and can try the same one again.
                        _ = this.update(cx, |this, _| this.wanted = None);
                        return;
                    };
                    def
                }
                (None, None) => return,
            };
            _ = this.update_in(cx, |this, window, cx| {
                this.take(def, None, window, cx);
                this.take_address(window, cx);
            });
        });
        cx.notify();
    }

    fn open_editor(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        let known = self.types.iter().flat_map(|(maker, models)| {
            models.iter().map(|model| DefKey::new(maker, model)).collect::<Vec<_>>()
        });
        let known = known.collect();
        let this = cx.weak_entity();
        edit_definition(self.session.clone(), start, known, window, cx, move |def, window, cx| {
            // The form may be closed by now.
            _ = this.update(cx, |this, cx| this.saved(def, window, cx));
        });
    }

    /// Edits the definition of the library. That of the show can be an older one, so the user is asked.
    fn edit_type(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(of_show) = self.def.clone() else { return };
        let key = DefKey::of(&of_show);
        if !self.library.contains(&key) {
            return self.open_editor(Start::Edit(of_show), window, cx);
        }
        let request = Request::LibraryItem(LibraryKey::Definition(key));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        self._opens = cx.spawn_in(window, async move |this, cx| {
            // Otherwise the user was told why.
            let Ok(Answer::LibraryItem(LibraryItem::Definition(def))) = answer.await else {
                return;
            };
            let start = if def == of_show {
                Start::Edit(def)
            } else {
                const ANSWERS: &[&str] = &[
                    text!("Edit that of the library"),
                    text!("Edit that of this show"),
                    text!("Cancel"),
                ];
                let question =
                    tr!("This show has another {title} than the library", title = def.title());
                let answer =
                    cx.update(|window, cx| choose(question, None, (ANSWERS, 2), window, cx));
                let Ok(answer) = answer else { return };
                match answer.await {
                    Ok(0) => Start::Edit(def),
                    Ok(1) => Start::Other(of_show),
                    _ => return,
                }
            };
            _ = this.update_in(cx, |this, window, cx| this.open_editor(start, window, cx));
        });
    }

    fn update_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        update_library(self.session.clone(), window, cx, move |window, cx| {
            // The form may be closed by now.
            _ = this.update(cx, |this, cx| {
                this.online = Online::Unasked;
                this.ask_for_library(window, cx);
            });
        });
    }

    fn search_online(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.online, self.problem) = (Online::Asked, None);
        let request = Request::OnlineTypes;
        let answer =
            self.session.update(cx, |session, cx| session.question_from_window(request, cx));
        self._loads = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            _ = this.update(cx, |this, cx| {
                this.online = match answer {
                    Ok(Answer::OnlineTypes(mut types)) => {
                        types.retain(|it| it.state == OnlineState::New);
                        Online::Here(types)
                    }
                    // The user can try again.
                    other => {
                        this.problem = other.err().map(SharedString::from);
                        Online::Unasked
                    }
                };
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Takes one type into the library and selects it.
    fn download(&mut self, file: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.loading, self.problem) = (Some(file.clone()), None);
        let request = Request::LoadOnlineTypes(vec![file.clone()]);
        let answer =
            self.session.update(cx, |session, cx| session.question_from_window(request, cx));
        self._loads = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            _ = this.update_in(cx, |this, window, cx| {
                this.loading = None;
                cx.notify();
                let (loaded, failed) = match answer {
                    Ok(Answer::LoadedTypes { loaded, failed }) => (loaded, failed),
                    other => {
                        this.problem = other.err().map(SharedString::from);
                        return;
                    }
                };
                let Some(key) = loaded.into_iter().next() else {
                    let failed = failed.iter().map(|it| heard(it)).collect();
                    return tell(tr!("The fixture could not be loaded"), failed, window, cx);
                };
                if let Online::Here(types) = &mut this.online {
                    types.retain(|it| it.file != file);
                }
                this.ask_for_library_with(Some(key), window, cx);
            });
        });
        cx.notify();
    }

    /// What stands beside and below the number of types during a search.
    fn online_part(
        &mut self,
        is_small: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Option<AnyElement>, Option<AnyElement>) {
        let search = self.search.read(cx).value();
        if search.trim().is_empty() {
            return (None, None);
        }
        let all = match &self.online {
            Online::Unasked => {
                let button = Button::new("search-online").label(tr!("Search online"));
                let button = button
                    .on_click(cx.listener(|this, _, window, cx| this.search_online(window, cx)));
                return (Some(button.into_any_element()), None);
            }
            Online::Asked => return (Some(tr!("Searching …").into_any_element()), None),
            Online::Here(types) => types,
        };
        let found: Vec<_> = all.iter().filter(|it| fits(&title_of(it), &search)).cloned().collect();
        if found.is_empty() {
            let none = div().id("none-online").test_support();
            let none = none.child(tr!("No other fixture online"));
            return (Some(none.into_any_element()), None);
        }
        let many = found.len();
        // A part of one more row shows that there are more.
        let most = if is_small { SMALL_ONLINE_ROWS } else { ONLINE_ROWS };
        let height = sizes(cx).row_sm * (many as f32).min(most as f32 + 0.5);
        // The rows beside the focused one have to be there, or the keyboard would leave the list.
        if let Some((at, before)) = self.online_rows.follow(many, window, cx) {
            let next = match before {
                Some(before) if before > at => at.saturating_sub(1),
                _ => (at + 1).min(many - 1),
            };
            self.online_scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        }
        let rows = self.online_rows.handles().to_vec();
        let (this, loading) = (cx.weak_entity(), self.loading.clone());
        let list = type_list("online-types", found, move |at, it: &OnlineType| {
            let (this, file) = (this.clone(), it.file.clone());
            let button = Button::new(SharedString::from(format!("download {file}")))
                .small()
                .label(tr!("Download"))
                .accessibility_label(tr!("Download {name}", name = title_of(it)))
                .loading(loading.as_ref() == Some(&file))
                .disabled(loading.is_some())
                .on_click(move |_, window, cx| {
                    // The form may be closed by now.
                    _ = this.update(cx, |this, cx| this.download(file.clone(), window, cx));
                });
            Some(div().track_focus(&rows[at]).child(button).into_any_element())
        });
        let list = list.track_scroll(&self.online_scroll).h(height);
        let about =
            div().id("found-online").test_support().child(tr!("{many} more from QLC+", many));
        (Some(about.into_any_element()), Some(list.into_any_element()))
    }

    fn open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file(tr!("Open fixture definition"), window, cx, |this, path, window, cx| {
            let request = Request::ReadDefinition(path);
            let answer = this.session.update(cx, |session, cx| session.question(request, cx));
            this._opens = cx.spawn_in(window, async move |this, cx| {
                // Otherwise the user was told why.
                if let Ok(Answer::LibraryItem(LibraryItem::Definition(def))) = answer.await {
                    _ = this.update_in(cx, |this, window, cx| {
                        this.open_editor(Start::Other(def), window, cx);
                    });
                }
            });
        });
    }

    /// A type was made or changed. It is selected, in the version that the show has from now on.
    fn saved(&mut self, def: Arc<FixtureDef>, window: &mut Window, cx: &mut Context<Self>) {
        self.open.insert(def.manufacturer.clone().into());
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        let key = DefKey::of(&def);
        let known = self.show.definitions.get(&key).filter(|known| **known != def).cloned();
        let mode = self.fixtures(cx).map(|new| new.mode);
        self.take(def.clone(), mode.as_deref(), window, cx);
        self.ask_for_library(window, cx);
        let Some(known) = known else { return };
        let title = def.title();
        let old = known.clone();
        let keep = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if this.wanted.as_ref() == Some(&DefKey::of(&known)) {
                this.take(known, mode.as_deref(), window, cx);
            }
        };
        let command = Command::PutDefinition(def.clone());
        // A mode may be gone that a fixture is in, or a channel that a scene sets.
        if let Err(error) = (*self.show).clone().apply(std::slice::from_ref(&command)) {
            let text = tr!(
                "This show goes on with the type as it was. {error}",
                error = heard(&error.to_string())
            );
            tell(tr!("{title} is saved", title), vec![text], window, cx);
            return keep(self, window, cx);
        }
        let users = self.show.fixtures.values().filter(|fixture| fixture.def == key).count();
        const ANSWERS: &[&str] = &[text!("Use the new one"), text!("Keep for this show")];
        let users = count!(users, "{count} fixture", "{count} fixtures");
        let question = tr!("{title} changed. This show uses it for {users}", title, users);
        let about = what_moves(&self.show, &old, &def);
        let answer = choose(question, about, (ANSWERS, 1), window, cx);
        self._opens = cx.spawn_in(window, async move |this, cx| {
            let takes = matches!(answer.await, Ok(0));
            _ = this.update_in(cx, |this, window, cx| match takes {
                true => this.session.update(cx, |session, cx| {
                    session.edit(tr!("Change type {title}", title), vec![command], cx);
                }),
                false => keep(this, window, cx),
            });
        });
    }

    /// Fills the form for a type.
    fn take(
        &mut self,
        def: Arc<FixtureDef>,
        mode: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wanted = Some(DefKey::of(&def));
        if !self.is_named {
            let name = if is_dimmer(&def) { tr!("Dimmers").to_owned() } else { def.model.clone() };
            self.name.update(cx, |field, cx| field.set_value(name, window, cx));
        }
        let modes: Vec<SharedString> =
            def.modes.iter().map(|mode| mode.name.clone().into()).collect();
        let at = mode.and_then(|mode| modes.iter().position(|it| it == mode)).unwrap_or(0);
        self.mode.update(cx, |field, cx| {
            field.set_items(modes, window, cx);
            field.set_selected_index(Some(IndexPath::default().row(at)), window, cx);
        });
        self.def = Some(def);
        self.ask_for_look(cx);
        cx.notify();
    }

    /// A fixture can be added before the answer is here. It then looks like others of its kind.
    fn ask_for_look(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.def.as_deref().map(DefKey::of) else { return };
        let is_known = self.look.as_ref().is_some_and(|look| look.key() == key);
        if is_known || self.show.looks.contains_key(&key) || !self.looks.contains(&key) {
            return;
        }
        let request = Request::LibraryItem(LibraryKey::Look(key));
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn(async move |this, cx| {
            if let Ok(Answer::LibraryItem(LibraryItem::Look(look))) = answer.await {
                // The window may be closed by now.
                _ = this.update(cx, |this, _| this.look = Some(look));
            }
        })
        .detach();
    }

    /// After another type or universe was chosen. A lamp that hangs already keeps its address if it
    /// can.
    fn take_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fits = |new| self.obstacle(&new).is_none();
        if self.changes().is_none() || !self.fixtures(cx).is_some_and(fits) {
            self.take_free_address(window, cx);
        }
    }

    fn take_free_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(address) = self.fixtures(cx).and_then(|new| self.free_address(&new)) {
            let address = u32::from(address) + 1;
            self.address.update(cx, |field, cx| field.set(address, window, cx));
        }
    }

    /// With the DIP switches of the fixture.
    fn look_up_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.address.clone();
        let address = field.read(cx).value(cx);
        ask_for_address(address, window, cx, move |address, window, cx| {
            field.update(cx, |field, cx| field.set(address, window, cx));
        });
    }

    fn free_address(&self, new: &NewFixtures) -> Option<u16> {
        let step = new.channels() + usize::from(new.gap);
        let all = step * usize::from(new.amount) - usize::from(new.gap);
        // Rather one of them than none.
        let free = |channels| self.show.free_address_in(new.universe, channels, self.changes());
        free(all).or_else(|| free(new.channels()))
    }

    /// What the form says. Nothing without a type.
    fn fixtures(&self, cx: &App) -> Option<NewFixtures> {
        let def = self.def.as_ref()?;
        let def = match is_dimmer(def) {
            true => dimmers(self.channels.read(cx).value(cx) as usize),
            false => def.clone(),
        };
        let row =
            |field: &Entity<Choice>| field.read(cx).selected_index(cx).map_or(0, |index| index.row);
        let mode = if is_dimmer(&def) { 0 } else { row(&self.mode) };
        let typed = self.name.read(cx).value().trim().to_owned();
        let name = match typed.as_str() {
            "" if is_dimmer(&def) => tr!("Generic Dimmer").to_owned(),
            "" => def.model.clone(),
            _ => typed,
        };
        let number = |field: &Entity<NumberField>| field.read(cx).value(cx) as u16;
        Some(NewFixtures {
            mode: def.modes.get(mode)?.name.clone(),
            def,
            name,
            universe: row(&self.universe) as u16,
            address: number(&self.address).saturating_sub(1),
            amount: if self.changes().is_some() { 1 } else { number(&self.amount) },
            gap: number(&self.gap),
        })
    }

    fn changes(&self) -> Option<FixtureId> {
        match self.purpose {
            Purpose::Add(_) => None,
            Purpose::Change(id) => Some(id),
        }
    }

    fn obstacle(&self, new: &NewFixtures) -> Option<Obstacle> {
        new.obstacle(&self.show, self.changes())
    }

    fn is_ready(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        if session.now().live.operating || session.opened != self.opened {
            return false;
        }
        self.fixtures(cx).is_some_and(|new| self.obstacle(&new).is_none())
    }
}

/// Whether the form was complete.
fn accept(form: &Entity<FixtureForm>, cx: &mut App) -> bool {
    let this = form.read(cx);
    let Some(new) = this.fixtures(cx).filter(|_| this.is_ready(cx)) else { return false };
    let (label, id, commands) = match this.purpose {
        Purpose::Add(group) => {
            let (last, mut commands) = new.commands(&this.show, group);
            let key = DefKey::of(&new.def);
            let look = this.look.as_ref().filter(|look| look.key() == key);
            let look = look.filter(|_| !this.show.looks.contains_key(&key));
            commands.extend(look.cloned().map(Command::PutLook));
            let label = match new.amount {
                1 => tr!("Add {name}", name = new.name),
                many => tr!(
                    "Add {fixtures}",
                    fixtures = count!(many, "{count} fixture", "{count} fixtures")
                ),
            };
            (label, last, commands)
        }
        Purpose::Change(id) => {
            let Some(before) = this.show.fixtures.get(&id) else { return false };
            let after = Fixture {
                name: new.name,
                mode: new.mode,
                universe: new.universe,
                address: new.address,
                ..before.clone()
            };
            let label = tr!("Change {name}", name = before.name);
            (label, id, change_fixture(&this.show, id, after, &new.def))
        }
    };
    let then = this.then.clone();
    let remembered = Remembered { universe: new.universe, makers: this.open.clone() };
    then(Filled { label, commands, fixture: id, remembered }, cx);
    true
}

impl Render for FixtureForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let is_small = room < rems(HEIGHT).to_pixels(rem);
        let height = room.min(rems(HEIGHT).to_pixels(rem));
        let look = colours(cx);
        let this = cx.entity();
        let new = self.fixtures(cx);
        let is_dimmer = self.def.as_ref().is_some_and(|def| is_dimmer(def));
        let list = tree(&self.tree, move |row, entry, is_selected, _, cx| {
            let this = this.clone();
            let is_type = !entry.is_folder();
            let line =
                h_flex().id(entry.item().id.clone()).test_support().w_full().gap_2().on_click(
                    move |event, window, cx| {
                        if is_type && event.click_count() == 2 && accept(&this, cx) {
                            window.defer(cx, |window, cx| window.close_dialog(cx));
                        }
                    },
                );
            let name = entry.item().label.clone();
            let name = div()
                .id("name")
                .flex_1()
                .min_w_0()
                .truncate()
                .child(name.clone())
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx));
            tree_row(row, is_selected, cx).child(match entry.is_folder() {
                true => {
                    let models = number(entry.item().children.len().to_string());
                    line.child(folder_sign(entry, cx))
                        .child(name)
                        .child(models.text_sm().text_color(colours(cx).ink_muted))
                }
                false => line.pl_6().child(QlcIcon::Fixture.image()).child(name),
            })
        });
        let (beside, online) = self.online_part(is_small, window, cx);
        let types = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .child(
                div()
                    .id("search-types")
                    .test_support()
                    .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                        cx.stop_propagation();
                        this.tree.update(cx, |tree, cx| tree.focus(window, cx));
                    }))
                    .child(search_field(&self.search)),
            )
            .child(match self.found {
                0 => empty(tr!("No fixture fits"), None, cx).into_any_element(),
                _ => div().flex_1().min_h_0().child(list).into_any_element(),
            })
            .child(
                h_flex()
                    .min_h(sizes(cx).row)
                    .justify_between()
                    .text_sm()
                    .text_color(look.ink_muted)
                    .child(tr!(
                        "{fixtures} found",
                        fixtures = count!(self.found, "{count} fixture", "{count} fixtures")
                    ))
                    .children(beside),
            )
            .children(self.problem.as_ref().map(|it| problem_line("online-problem", it, cx)))
            .children(online)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("new-type").label(tr!("New definition")).on_click(
                        cx.listener(|this, _, window, cx| this.open_editor(Start::New, window, cx)),
                    ))
                    .child(
                        Button::new("edit-type")
                            .label(tr!("Edit definition"))
                            .disabled(self.def.is_none() || is_dimmer)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.edit_type(window, cx);
                            })),
                    )
                    .child(
                        Button::new("open-type").label(tr!("Open file…")).on_click(
                            cx.listener(|this, _, window, cx| this.open_file(window, cx)),
                        ),
                    )
                    .child(Button::new("update-library").label(tr!("Update library…")).on_click(
                        cx.listener(|this, _, window, cx| this.update_library(window, cx)),
                    )),
            );
        let channels = new.as_ref().and_then(|new| new.def.mode_channels(&new.mode));
        let channels: Vec<SharedString> = channels
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, channel)| format!("{}: {}", at + 1, channel.name).into())
            .collect();
        let many = channels.len();
        let channel_list =
            uniform_list("type-channels", many, move |range: std::ops::Range<usize>, _, _| {
                range
                    .map(|at| div().px_2().text_sm().child(channels[at].clone()))
                    .collect::<Vec<_>>()
            });
        let problem =
            new.as_ref().and_then(|new| self.obstacle(new)).map(|obstacle| match obstacle {
                Obstacle::Fixture => tr!("Address already used").to_owned(),
                Obstacle::End(0) => tr!("Goes past channel {last}", last = UNIVERSE_SIZE),
                Obstacle::End(fit) => tr!("Only {fit} fit before the end of the universe", fit),
            });
        let has_room = new.as_ref().is_some_and(|new| self.free_address(new).is_some());
        let is_change = self.changes().is_some();
        let channel_rows = match (is_small, is_change) {
            (true, _) => 3.0,
            (false, true) => 20.0,
            (false, false) => 9.0,
        };
        let name = div().id("fixture-name").test_support();
        let properties = v_flex()
            .gap_2()
            .child(form_line(
                tr!("Name"),
                name.child(Input::new(&self.name).aria_label(tr!("Name"))),
                cx,
            ))
            .when(!is_dimmer, |form| {
                let mode =
                    Select::new(&self.mode).id("fixture-mode").accessibility_label(tr!("Mode"));
                form.child(form_line(tr!("Mode"), mode, cx))
            })
            .child(form_line(
                tr!("Universe"),
                Select::new(&self.universe)
                    .id("fixture-universe")
                    .accessibility_label(tr!("Universe")),
                cx,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.address.clone())
                    .child(
                        tool("dip-switches", QlcIcon::DipSwitches, tr!("Address tool"), true)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.look_up_address(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("next-free")
                            .label(tr!("Next free"))
                            .disabled(!has_room)
                            .when(new.is_some() && !has_room, |button| {
                                button.tooltip(tr!("No room in this universe"))
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.take_free_address(window, cx)
                            })),
                    ),
            )
            // Always there, so that nothing moves away from the pointer.
            .child(div().h_5().text_sm().text_color(look.danger_ink).children(
                problem.map(|problem| div().id("address-used").test_support().child(problem)),
            ))
            .map(|form| match is_dimmer {
                true => form.child(self.channels.clone()),
                false => form.child(form_line(tr!("Channels"), number(many.to_string()), cx)),
            })
            .child(channel_list.h(rems(channel_rows)));
        let names = new.as_ref().filter(|new| new.amount > 1).map(|new| {
            let names = new.names();
            let more = if names.len() > 3 { " …" } else { "" };
            format!("{}{more}", names[..names.len().min(3)].join(", "))
        });
        let several = v_flex()
            .gap_2()
            .child(h_flex().flex_wrap().gap_3().child(self.amount.clone()).child(self.gap.clone()))
            .children(names.map(|names| number(names).text_sm().text_color(look.ink_muted)));
        let form = v_flex()
            .id("fixture-form")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .gap_4()
            .child(properties)
            .when(!is_change, |form| {
                form.child(GroupBox::new().title(tr!("Multiple fixtures")).child(several))
            });
        h_flex().h(height).items_start().gap_4().child(types).child(form)
    }
}

/// Asks for new fixtures, which also go into the `group`, or for changes of one. `then` gets the
/// fixture to select, and what to start with the next time.
pub fn ask_for_fixture(
    session: Entity<Session>,
    purpose: Purpose,
    remembered: Remembered,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(FixtureId, Remembered, &mut App) + 'static,
) {
    let asked = session.clone();
    let then = move |filled: Filled, cx: &mut App| {
        session.update(cx, |session, cx| session.edit(filled.label, filled.commands, cx));
        then(filled.fixture, filled.remembered, cx);
    };
    open(asked, None, purpose, (remembered, Rc::new(then)), window, cx);
}

/// Asks for fixtures that come to those of `rig`, which is not the open show. `then` has to add them.
pub fn ask_for_fixture_in(
    session: Entity<Session>,
    rig: Arc<Show>,
    remembered: Remembered,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Filled, &mut App) + 'static,
) {
    open(session, Some(rig), Purpose::Add(None), (remembered, Rc::new(then)), window, cx);
}

fn open(
    session: Entity<Session>,
    rig: Option<Arc<Show>>,
    purpose: Purpose,
    (remembered, then): (Remembered, Then),
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| FixtureForm::new(session, rig, purpose, remembered, then, window, cx));
    let (asked, filled) = (form.clone(), form.clone());
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    let title = match purpose {
        Purpose::Add(_) => tr!("Add fixture"),
        Purpose::Change(_) => tr!("Fixture properties"),
    };
    ask_when(title, form.clone(), (tr!("OK"), ready), width, window, cx, move |_, cx| {
        accept(&asked, cx)
    });
    form.read(cx).search.clone().update(cx, |search, cx| search.focus(window, cx));
}

#[cfg(test)]
mod tests {
    use qlcrs_core::Show;

    use super::universe_names;

    #[test]
    fn only_universes_of_the_list_are_offered() {
        let mut show = Show::default();
        for _ in 0..2 {
            show.apply(&show.delete_last_universe().unwrap()).unwrap();
        }
        assert_eq!(universe_names(&show, 0).len(), 2);
        // A fixture can still be in one that was deleted.
        assert_eq!(universe_names(&show, 3).len(), 4);
    }
}
