//! The window that takes what is new in the repository of QLC+ into the library.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, OnlineState, OnlineType, Request};
use qlcrs_core::{Command, DefKey, FixtureDef, Show};
use qlcrs_language::{count, heard, tr};

use super::online::{FocusedRows, fits, problem_line, title_of, type_list};
use crate::session::Session;
use crate::shared::dialog::{ask_when, tell};
use crate::shared::form::group;
use crate::shared::parts::empty;
use crate::shared::tree::search_field;
use crate::theme::colours;

/// In rems.
const WIDTH: f32 = 48.0;
const LIST: f32 = 18.0;
/// Of the part where the user chooses, if there is one.
const USED: f32 = 16.0;
const HEAD_AND_FOOT: f32 = 24.0;

/// So many types are loaded before the window says how far it is.
const STEP: usize = 20;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

const STATES: [OnlineState; 2] = [OnlineState::Changed, OnlineState::New];

/// What moves in the show with the new definition. Scenes know channels by their numbers, and addresses overlap
/// or stay free if a mode gets another size.
pub fn what_moves(show: &Show, old: &FixtureDef, new: &FixtureDef) -> Option<SharedString> {
    let key = DefKey::of(new);
    let modes: BTreeSet<_> =
        show.fixtures.values().filter(|it| it.def == key).map(|it| &it.mode).collect();
    let mut changes = Vec::new();
    let mut moves = false;
    for mode in modes {
        let channels = |def: &FixtureDef| -> Vec<String> {
            let channels = def.mode_channels(mode).into_iter().flatten();
            channels.map(|channel| channel.name.clone()).collect()
        };
        let (before, now) = (channels(old), channels(new));
        if before.len() != now.len() {
            let now = count!(now.len(), "{count} channel", "{count} channels");
            changes.push(tr!(
                "Mode {mode} now has {now} instead of {count}.",
                mode,
                now,
                count = before.len()
            ));
        }
        // The first one tells enough. The others follow from it most of the time.
        let moved = before.iter().enumerate().find_map(|(from, name)| {
            let to = now.iter().position(|it| it == name)?;
            (to != from).then(|| (name, from + 1, to + 1))
        });
        if let Some((name, from, to)) = moved {
            moves = true;
            changes.push(tr!(
                "In mode {mode}, {name} moves from channel {from} to {to}.",
                mode,
                name,
                from,
                to
            ));
            continue;
        }
        // Mostly a better name for the same thing. The user sees if it is not.
        let mut pairs = before.iter().zip(&now).zip(1..);
        if let Some(((old, new), at)) = pairs.find(|((old, new), _)| old != new) {
            changes.push(tr!(
                "In mode {mode}, channel {at} is {new} instead of {old}.",
                mode,
                at,
                new,
                old
            ));
        }
    }
    if moves {
        changes.push(tr!("Scenes may set the wrong channels then.").into());
    }
    (!changes.is_empty()).then(|| changes.join(" ").into())
}

/// A type whose definition in the show is not the newest one.
struct Used {
    new: Arc<FixtureDef>,
    fixtures: usize,
    moves: Option<SharedString>,
    /// Why the show cannot take it.
    refusal: Option<SharedString>,
    takes: bool,
}

struct UpdateForm {
    session: Entity<Session>,
    /// So that Enter updates, before the search is there.
    focus: FocusHandle,
    /// [`Session::opened`] of the project that `used` is about.
    opened: u64,
    /// New and changed ones.
    types: Vec<OnlineType>,
    used: Vec<Used>,
    /// The list and the types of the show are here.
    is_listed: bool,
    shown: OnlineState,
    search: Entity<InputState>,
    /// What did not work.
    problem: Option<SharedString>,
    rows: FocusedRows,
    scroll: ScrollHandle,
    /// How many of how many are loaded, while that goes on.
    loading: Option<(usize, usize)>,
    /// The library has more than before.
    then: Then,
    _waits: Task<()>,
}

async fn definition(
    session: &Entity<Session>,
    request: Request,
    cx: &mut AsyncWindowContext,
) -> Result<Arc<FixtureDef>, String> {
    let answer = session.update(cx, |session, cx| session.question_from_window(request, cx));
    match answer.await? {
        Answer::LibraryItem(LibraryItem::Definition(def)) => Ok(def),
        _ => Err(tr!("The engine gave another answer.").into()),
    }
}

impl UpdateForm {
    fn new(
        session: Entity<Session>,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search")));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            opened: session.read(cx).opened,
            focus: cx.focus_handle(),
            session,
            types: Vec::new(),
            used: Vec::new(),
            is_listed: false,
            shown: OnlineState::Changed,
            search,
            problem: None,
            rows: FocusedRows::default(),
            scroll: ScrollHandle::new(),
            loading: None,
            then,
            _waits: Task::ready(()),
        };
        this.ask(window, cx);
        this
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let show = session.read(cx).now().show.clone();
        let answer = session
            .update(cx, |session, cx| session.question_from_window(Request::OnlineTypes, cx));
        self._waits = cx.spawn_in(window, async move |this, cx| {
            let types = match answer.await {
                Ok(Answer::OnlineTypes(types)) => types,
                other => {
                    _ = this.update(cx, |this, cx| {
                        this.problem = other.err().map(SharedString::from);
                        cx.notify();
                    });
                    return;
                }
            };
            let mut problem = None;
            let mut users: BTreeMap<&DefKey, usize> = BTreeMap::new();
            for fixture in show.fixtures.values() {
                *users.entry(&fixture.def).or_default() += 1;
            }
            let mut used = Vec::new();
            for it in &types {
                let key = DefKey::new(&it.manufacturer, &it.model);
                let Some(&fixtures) = users.get(&key) else { continue };
                let Some(old) = show.definitions.get(&key) else { continue };
                let request = match it.state {
                    OnlineState::Changed | OnlineState::New => {
                        Request::ReadOnlineType(it.file.clone())
                    }
                    // The show can have an older one than the library.
                    OnlineState::Known => Request::LibraryItem(LibraryKey::Definition(key)),
                };
                let new = match definition(&session, request, cx).await {
                    Ok(new) => new,
                    Err(error) => {
                        problem.get_or_insert(format!("{}: {error}", title_of(it)).into());
                        continue;
                    }
                };
                if new == *old {
                    continue;
                }
                let command = Command::PutDefinition(new.clone());
                let refusal = (*show).clone().apply(&[command]).err();
                used.push(Used {
                    fixtures,
                    moves: what_moves(&show, old, &new),
                    refusal: refusal.map(|it| heard(&it.to_string()).into()),
                    takes: false,
                    new,
                });
            }
            _ = this.update(cx, |this, cx| {
                this.types =
                    types.into_iter().filter(|it| it.state != OnlineState::Known).collect();
                if this.of(OnlineState::Changed).next().is_none() {
                    this.shown = OnlineState::New;
                }
                (this.used, this.problem, this.is_listed) = (used, problem, true);
                cx.notify();
            });
        });
    }

    fn of(&self, state: OnlineState) -> impl Iterator<Item = &OnlineType> {
        self.types.iter().filter(move |it| it.state == state)
    }

    fn is_ready(&self, cx: &App) -> bool {
        let session = self.session.read(cx);
        let is_busy = self.loading.is_some() || session.now().live.operating;
        let has_any = !self.types.is_empty() || self.used.iter().any(|it| it.takes);
        self.is_listed && has_any && !is_busy && session.opened == self.opened
    }

    /// Loads everything, and closes the window after that.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let files: Vec<_> = self.types.iter().map(|it| it.file.clone()).collect();
        (self.loading, self.problem) = (Some((0, files.len())), None);
        let session = self.session.clone();
        self._waits = cx.spawn_in(window, async move |this, cx| {
            let mut failures = Vec::new();
            for some in files.chunks(STEP) {
                let request = Request::LoadOnlineTypes(some.into());
                let answer =
                    session.update(cx, |session, cx| session.question_from_window(request, cx));
                let answer = answer.await;
                let went_on = this.update_in(cx, |this, window, cx| {
                    // A part of them can be there although it failed.
                    (this.then.clone())(window, cx);
                    cx.notify();
                    let failed = match answer {
                        Ok(Answer::LoadedTypes { failed, .. }) => failed,
                        other => {
                            this.problem = other.err().map(SharedString::from);
                            this.loading = None;
                            return false;
                        }
                    };
                    failures.extend(failed.iter().map(|it| heard(it)));
                    this.types.retain(|it| !some.contains(&it.file));
                    if let Some((done, _)) = &mut this.loading {
                        *done += some.len();
                    }
                    true
                });
                if !matches!(went_on, Ok(true)) {
                    return;
                }
            }
            _ = this.update_in(cx, |this, window, cx| {
                this.change_show(cx);
                window.close_dialog(cx);
                if !failures.is_empty() {
                    let many = count!(failures.len(), "{count} fixture", "{count} fixtures");
                    tell(tr!("{many} could not be updated", many), failures, window, cx);
                }
            });
        });
        cx.notify();
    }

    /// Gives the show the new definitions that the user wants for it, in one step.
    fn change_show(&self, cx: &mut Context<Self>) {
        let takes = self.used.iter().filter(|it| it.takes);
        let commands: Vec<_> = takes.map(|it| Command::PutDefinition(it.new.clone())).collect();
        self.session.update(cx, |session, cx| {
            if !commands.is_empty() && session.opened == self.opened {
                let many = count!(
                    commands.len(),
                    "{count} fixture definition",
                    "{count} fixture definitions"
                );
                session.edit(tr!("Update {many}", many), commands, cx);
            }
        });
    }

    fn used_row(&self, at: usize, it: &Used, cx: &mut Context<Self>) -> Div {
        let look = colours(cx);
        let title = SharedString::from(it.new.title());
        let about = match &it.refusal {
            Some(refusal) => Some(tr!("It keeps the one it has. {refusal}", refusal).into()),
            None => it.moves.clone().or_else(|| Some(tr!("No channel moves.").into())),
        };
        let about = about.map(|about: SharedString| {
            let line = div().id(("moves", at)).test_support().role(Role::Label);
            line.aria_label(about.clone()).text_sm().text_color(look.ink_muted).child(about)
        });
        let many = div().text_sm().text_color(look.ink_muted);
        let name = h_flex().gap_2().child(div().min_w_0().truncate().child(title)).child(
            many.flex_shrink_0().child(count!(it.fixtures, "{count} fixture", "{count} fixtures")),
        );
        let choice = it.refusal.is_none().then(|| {
            RadioGroup::horizontal(("version", at))
                .children([
                    Radio::new("keep-version").label(tr!("Keep for this show")),
                    Radio::new("new-version").label(tr!("Use the new one")),
                ])
                .selected_index(Some(usize::from(it.takes)))
                .on_change(cx.listener(move |this, chosen: &usize, _, cx| {
                    if let Some(it) = this.used.get_mut(at) {
                        it.takes = *chosen == 1;
                        cx.notify();
                    }
                }))
        });
        let row = v_flex().track_focus(&self.rows.handles()[at]);
        row.gap_1().child(name).children(about).children(choice)
    }
}

impl Render for UpdateForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let room = window.viewport_size().height - rems(HEAD_AND_FOOT).to_pixels(rem);
        let height = room.min(rems(LIST).to_pixels(rem)).max(rems(6.0).to_pixels(rem));
        let content = v_flex().track_focus(&self.focus);
        let problem = self.problem.as_ref().map(|it| problem_line("update-problem", it, cx));
        if !self.is_listed {
            let text = if problem.is_some() { tr!("No list") } else { tr!("Searching …") };
            return content.h(height).child(empty(text, None, cx)).children(problem);
        }
        if self.types.is_empty() && self.used.is_empty() {
            let text =
                if problem.is_some() { tr!("No list") } else { tr!("The library is up to date") };
            return content.h(height).child(empty(text, None, cx)).children(problem);
        }
        // What is left for the other list, which is only there to look at.
        let (used_height, height) = match self.used.is_empty() {
            true => (px(0.0), height),
            false => {
                let used = (height * 0.66).min(rems(USED).to_pixels(rem));
                (used, (height - used).max(rems(4.0).to_pixels(rem)))
            }
        };
        if let Some((at, _)) = self.rows.follow(self.used.len(), window, cx) {
            self.scroll.scroll_to_item(at);
        }
        let used = (!self.used.is_empty()).then(|| {
            let rows: Vec<_> =
                self.used.iter().enumerate().map(|(at, it)| self.used_row(at, it, cx)).collect();
            let list = v_flex().id("used").max_h(used_height).overflow_y_scroll().gap_3();
            // The focus ring needs the room.
            let list = list.track_scroll(&self.scroll).p_1();
            group(tr!("Used in this show ({count})", count = self.used.len()))
                .child(list.children(rows))
        });
        let tabs = STATES.map(|state| {
            let name = if state == OnlineState::New { tr!("New") } else { tr!("Changed") };
            SharedString::from(format!("{name} ({})", self.of(state).count()))
        });
        let shown = STATES.iter().position(|state| *state == self.shown).unwrap_or(0);
        let tabs =
            TabBar::new("update-tabs").segmented().selected_index(shown).children(tabs).on_click(
                cx.listener(|this, tab: &usize, _, cx| {
                    this.shown = STATES[*tab];
                    cx.notify();
                }),
            );
        let search = self.search.read(cx).value().to_lowercase();
        let all = self.of(self.shown).filter(|it| fits(&title_of(it), &search));
        let all: Vec<_> = all.cloned().collect();
        let list = match all.is_empty() {
            true => empty(tr!("No fixture fits"), None, cx).into_any_element(),
            false => type_list("online-types", all, |_, _| None).size_full().into_any_element(),
        };
        let progress = self.loading.map(|(done, all)| {
            let text = tr!("{done} of {all} loaded", done, all);
            div().id("loaded").test_support().text_sm().child(text)
        });
        // The search and the tabs only change what is in sight.
        let many = (progress.is_none() && problem.is_none() && !self.types.is_empty()).then(|| {
            let text = tr!("Update loads all {count}", count = self.types.len());
            div().text_sm().text_color(colours(cx).ink_muted).child(text)
        });
        content
            .gap_3()
            .children(used)
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(tabs)
                    .child(div().w(rems(16.0)).child(search_field(&self.search))),
            )
            .child(v_flex().h(height).child(list))
            .child(div().min_h_5().children(problem).children(progress).children(many))
    }
}

/// Opens the window. It asks the repository at once. `then` is called whenever the library got something.
pub fn update_library(
    session: Entity<Session>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(&mut Window, &mut App) + 'static,
) {
    let form = cx.new(|cx| UpdateForm::new(session, Rc::new(then), window, cx));
    let (loads, filled) = (form.clone(), form.clone());
    let focus = form.read(cx).focus.clone();
    let width = rems(WIDTH).to_pixels(window.rem_size());
    let ready = move |cx: &App| filled.read(cx).is_ready(cx);
    ask_when(
        tr!("Update library"),
        form,
        (tr!("Update"), ready),
        width,
        window,
        cx,
        move |window, cx| {
            loads.update(cx, |form, cx| form.load(window, cx));
            // It closes when everything is loaded.
            false
        },
    );
    focus.focus(window, cx);
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{FixtureDef, NewFixtures, Show};

    use super::what_moves;
    use crate::testing::beam;

    fn moves(old: &FixtureDef, new: &FixtureDef) -> Option<String> {
        let mut show = Show::default();
        let new_ones = NewFixtures {
            def: old.clone().into(),
            mode: "All".into(),
            name: "Beam".into(),
            universe: 0,
            address: 0,
            amount: 1,
            gap: 0,
        };
        let (_, commands) = new_ones.commands(&show, None);
        show.apply(&commands).unwrap();
        what_moves(&show, old, new).map(|it| it.to_string())
    }

    #[test]
    fn a_show_is_warned_of_what_its_scenes_would_set() {
        let old = beam("Beam", false);
        assert_eq!(moves(&old, &old), None);
        let longer = moves(&old, &beam("Beam", true)).unwrap();
        assert!(
            longer.starts_with("Mode All now has 3 channels instead of 2. In mode All, Zoom moves")
        );
        let mut replaced = old.clone();
        replaced.channels[1].name = "Gobo".into();
        let renamed = "In mode All, channel 2 is Gobo instead of Zoom.";
        assert_eq!(moves(&old, &replaced).as_deref(), Some(renamed));
        let mut described = old.clone();
        described.physical.watts = 50;
        assert_eq!(moves(&old, &described), None);
    }
}
