//! The window. In the classic look it is arranged as QLC+ 4: what affects the whole show on top, the areas as tabs
//! at the bottom. See [`modern`] for the other one.

mod agents;
mod detached;
mod finder;
mod help;
pub mod languages;
mod modern;
mod notices;
mod preferences;
mod saving;
#[cfg(test)]
mod tests;
mod tour;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TOP_PRIORITY;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{FunctionKind, LiveAction, Part};
use qlcrs_language::{means, text, tr, translate};

use self::agents::AgentBar;
use self::detached::Place;
use self::help::show_about;
use self::languages::menu_name;
use self::notices::{Listed, Silent};
use self::preferences::{Chapter, Preferences};
pub use self::saving::may_close;
use self::saving::{ask_to_save, save};
use self::tour::{TOUR, Tour};
use crate::agents::{are_known, ask_about_agents};
use crate::arguments::Options;
use crate::console::{self, Consoles};
use crate::desk::Desk;
use crate::devices::{Devices, problems};
use crate::dump::ask_about_dump;
use crate::fixtures::Fixtures;
use crate::fixtures::address_tool::show_address_tool;
use crate::functions::scene::{NextTab, PreviousTab};
use crate::functions::{Functions, NewFolder, NewFunction, OpenWizard};
use crate::icons::QlcIcon;
use crate::session::{OpenWidget, Session, Status};
use crate::settings::{Skin, remember, settings};
use crate::shared::dialog::choose;
use crate::shared::fader::percent;
use crate::shared::function_picker::{Pick, pick_functions};
use crate::shared::parts::{divider, empty, focus_ring, number, play_sign, switch, tool};
use crate::shows::Shows;
use crate::theme::{colours, sizes};
use crate::{main_key, monitor, theme};

actions!(
    qlcrs,
    [
        NewProject,
        OpenProject,
        OpenMonitor,
        DumpValues,
        SaveProject,
        SaveProjectAs,
        Undo,
        Redo,
        SwitchMode,
        StopAll,
        Find,
        SwitchFullScreen,
        OpenManual,
        Quit
    ]
);

/// Where most shortcuts work: on every page, but not in dialogs.
pub const CONTEXT: &str = "QLCrs";

/// A tool whose tooltip names the shortcut, too, unless the page uses that key for something else.
fn command(
    id: &'static str,
    icon: QlcIcon,
    name: &'static str,
    (action, context): (&dyn Action, &str),
    enabled: bool,
) -> Button {
    tool(id, icon, name, enabled).tooltip_with_action(name, action, Some(context))
}

/// The shortcuts that work on every page.
pub fn bindings() -> Vec<KeyBinding> {
    let everywhere = Some(CONTEXT);
    let mut all = vec![
        KeyBinding::new(main_key!("n"), NewProject, None),
        KeyBinding::new(main_key!("o"), OpenProject, None),
        KeyBinding::new(main_key!("s"), SaveProject, everywhere),
        KeyBinding::new(main_key!("shift-s"), SaveProjectAs, everywhere),
        KeyBinding::new(main_key!("z"), Undo, everywhere),
        KeyBinding::new(main_key!("shift-z"), Redo, everywhere),
        KeyBinding::new(main_key!("d"), DumpValues, everywhere),
        KeyBinding::new(main_key!("k"), Find, everywhere),
        KeyBinding::new(main_key!("f12"), SwitchMode, everywhere),
        KeyBinding::new(main_key!("f11"), SwitchFullScreen, everywhere),
        KeyBinding::new("shift-f1", OpenManual, everywhere),
        // Also while a dialog has the focus.
        KeyBinding::new(main_key!("shift-escape"), StopAll, None),
        KeyBinding::new(main_key!("q"), Quit, None),
    ];
    all.extend(finder::bindings());
    // There, it minimises the window.
    if !cfg!(target_os = "macos") {
        all.push(KeyBinding::new("ctrl-m", OpenMonitor, everywhere));
    }
    all
}

/// Below this width, the bar below has no room for more words than the names of the pages.
const ROOMY: Pixels = px(1040.0);
/// The name of a page with up to so many characters is never cut.
const SHORT: usize = 9;
/// What is in the bar or, in a small window, in its menu.
const SAVE_AS: &str = text!("Save as…");
const MONITOR: &str = text!("Monitor");
const ADDRESS_TOOL: &str = text!("Address tool");
const DUMP: &str = text!("Dump DMX values to a function");
const FULL_SCREEN: &str = text!("Full screen");
const LIVE_EDIT: &str = text!("Live edit a function");
const LIVE_EDIT_CONSOLE: &str = text!("Edit the virtual console during the show");

/// In milliseconds, as QLC+ offers them.
const FADES: [(u32, &str); 4] = [
    (1000, text!("Fade 1 second and stop")),
    (5000, text!("Fade 5 seconds and stop")),
    (10_000, text!("Fade 10 seconds and stop")),
    (30_000, text!("Fade 30 seconds and stop")),
];

/// The areas in the order of QLC+.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Fixtures,
    Functions,
    Shows,
    Console,
    Desk,
    Devices,
}

impl Page {
    const ALL: [Self; 6] =
        [Self::Fixtures, Self::Functions, Self::Shows, Self::Console, Self::Desk, Self::Devices];

    fn look(self) -> (&'static str, QlcIcon) {
        match self {
            Self::Fixtures => (text!("Fixtures"), QlcIcon::Fixture),
            Self::Functions => (text!("Functions"), QlcIcon::Function),
            Self::Shows => (text!("Shows"), QlcIcon::Show),
            Self::Console => (text!("Virtual Console"), QlcIcon::Console),
            Self::Desk => (text!("Simple Desk"), QlcIcon::Desk),
            Self::Devices => (text!("Inputs/Outputs"), QlcIcon::InputOutput),
        }
    }
}

pub fn main_window(options: &Options, cx: &gpui_kit::App) -> WindowOptions {
    let usual = WindowBounds::centered(None, size(px(1280.0), px(820.0)), cx);
    WindowOptions {
        window_bounds: Some(match options.is_full_screen {
            true => WindowBounds::Fullscreen(usual.get_bounds()),
            false => usual,
        }),
        window_min_size: Some(size(px(860.0), px(520.0))),
        titlebar: Some(TitlebarOptions { title: Some("QLCrs".into()), ..Default::default() }),
        ..Default::default()
    }
}

pub struct App {
    session: Entity<Session>,
    page: Page,
    fixtures: Entity<Fixtures>,
    functions: Entity<Functions>,
    shows: Entity<Shows>,
    console: Entity<Consoles>,
    desk: Entity<Desk>,
    devices: Entity<Devices>,
    /// The one that was opened last. The user may have closed it.
    monitor: Option<AnyWindowHandle>,
    opens_monitor: bool,
    /// The window with the changes of agents, as the monitor.
    changes: Option<AnyWindowHandle>,
    opens_changes: bool,
    /// In place of the page, in the modern look.
    settings: Option<Entity<Preferences>>,
    /// The room for the areas in the bar of the modern look, as it was drawn last.
    areas_width: Option<Pixels>,
    agent_bar: AgentBar,
    /// The areas in a window of their own, which is missing while it opens.
    detached: Vec<(Page, Option<Place>)>,
    /// The main window, if this is such a window.
    main: Option<Place>,
    own: Place,
    /// The notice whose list is open.
    open_list: Option<Listed>,
    /// The menu of the project, which only the modern look has.
    is_menu_open: bool,
    /// Of the modern look.
    tour: Option<Tour>,
    tour_focus: FocusHandle,
    /// What does not play although it should, and whose notice the user has closed.
    known_silent: Vec<Silent>,
    /// The user has started a new project, and works on it although it is empty.
    is_new: bool,
    focus: FocusHandle,
    /// What had the focus before a dialog took it.
    left: Option<WeakFocusHandle>,
}

impl App {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, session, cx| {
            if let Some(project) = session.read(cx).now().project.clone() {
                remember(&project, cx);
            }
        })
        .detach();
        let app = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let session = app.update(cx, |this, cx| {
                this.finish_typing(cx);
                this.session.clone()
            });
            let closes = session.is_ok_and(|session| may_close(&session, window, cx));
            if closes {
                // Alone, it would keep the program running.
                _ = app.update(cx, |this, cx| {
                    this.close_monitor(cx);
                    this.close_changes(cx);
                    this.close_detached(cx);
                });
            }
            closes
        });
        // Dialogs are beside the page, so its shortcuts don't reach from there.
        let app = cx.weak_entity();
        gpui_kit::App::on_action(cx, move |_: &StopAll, cx| {
            // The window may be closed by now.
            _ = app.update(cx, |this, cx| this.act(LiveAction::StopAll { fade_out: 0 }, cx));
        });
        let first = if session.read(cx).is_kiosk() { Page::Console } else { Page::Functions };
        Self::build(session, first, window, cx)
    }

    fn build(
        session: Entity<Session>,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |this, _, cx| {
            this.follow_silent(cx);
            this.follow_agents(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&session, |this, _, &OpenWidget(id), cx| {
            // The main window knows where the console is.
            match this.main.clone() {
                Some(main) => main.then(cx, move |app, _, cx| app.show_part(Part::Widget(id), cx)),
                None => this.show_part(Part::Widget(id), cx),
            }
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Without a focus no shortcut works. After a dialog, it goes back to where it was.
        cx.on_focus_out(&focus, window, |this, left, _, _| this.left = Some(left.blurred)).detach();
        cx.on_focus_lost(window, |this, window, cx| {
            if window.has_active_dialog(cx) {
                // One that is still open takes it, or its keys would go to the page behind.
                return;
            }
            let before = this.left.take().and_then(|left| left.upgrade());
            let before = before.filter(|before| this.focus.contains(before, window));
            match before {
                Some(before) => before.focus(window, cx),
                // It was in a menu, which is gone.
                None => this.focus_page(window, cx),
            }
        })
        .detach();
        let mut app = Self {
            page,
            fixtures: cx.new(|cx| Fixtures::new(session.clone(), window, cx)),
            functions: cx.new(|cx| Functions::new(session.clone(), window, cx)),
            shows: cx.new(|cx| Shows::new(session.clone(), window, cx)),
            console: cx.new(|cx| Consoles::new(session.clone(), window, cx)),
            desk: cx.new(|cx| Desk::new(session.clone(), window, cx)),
            devices: cx.new(|cx| Devices::new(session.clone(), window, cx)),
            session,
            monitor: None,
            is_new: false,
            opens_monitor: false,
            changes: None,
            opens_changes: false,
            settings: None,
            areas_width: None,
            agent_bar: AgentBar::default(),
            detached: Vec::new(),
            main: None,
            own: Place { window: window.window_handle(), app: cx.weak_entity() },
            open_list: None,
            is_menu_open: false,
            tour: None,
            tour_focus: cx.focus_handle(),
            known_silent: Vec::new(),
            focus,
            left: None,
        };
        app.follow_agents(cx);
        app
    }

    /// Shows the functions of all types, which are closed at first.
    #[cfg(any(test, feature = "test-support"))]
    pub fn open_types(&self, cx: &mut Context<Self>) {
        self.functions.update(cx, |functions, cx| functions.open_types(cx));
    }

    /// Where the console of a kiosk has a button to close the program.
    pub fn place_close_button(&self, place: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        self.console.update(cx, |console, cx| console.place_close_button(place, cx));
    }

    #[cfg(test)]
    pub fn page(&self) -> Page {
        self.page
    }

    /// Takes what is typed into a field right now, before something depends on it.
    fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.functions.update(cx, |functions, cx| functions.finish_typing(cx));
        self.fixtures.update(cx, |fixtures, cx| fixtures.finish_typing(cx));
        self.shows.update(cx, |shows, cx| shows.finish_typing(cx));
        self.desk.update(cx, |desk, cx| desk.finish_typing(cx));
        self.devices.update(cx, |devices, cx| devices.finish_typing(cx));
        self.console.update(cx, |console, cx| console.finish_typing(cx));
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.finish_typing(cx));
        }
    }

    /// Undo and redo, after what is still on its way, because that is the last edit.
    fn go_back(&mut self, request: Request, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let undone = self.session.read(cx).now().history.undo.as_deref();
        if matches!(request, Request::Undo)
            && undone.is_some_and(|it| means(it, crate::fixtures::IMPORT))
        {
            // What it could not bring is not missing any more.
            self.session.update(cx, |session, cx| session.tell_list_losses(None, cx));
        }
        if !self.console.update(cx, |console, cx| console.asks_to_go_back(&request, cx)) {
            self.ask(request, cx);
        }
    }

    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.close_settings(cx);
        self.close_topics(cx);
        if self.show_detached(page, cx) {
            return;
        }
        self.page = page;
        self.functions.update(cx, |functions, cx| {
            functions.show_on_stage(page == Page::Functions, cx);
        });
        self.shows.update(cx, |shows, cx| shows.show_on_stage(page == Page::Shows, window, cx));
        if page != Page::Console {
            self.console.update(cx, |console, cx| console.let_go(cx));
        }
        self.console.update(cx, |console, cx| console.show_on_screen(page == Page::Console, cx));
        if page != Page::Desk {
            self.desk.update(cx, |desk, cx| desk.let_go(cx));
        }
        self.focus_page(window, cx);
        self.devices.update(cx, |devices, cx| devices.open(page == Page::Devices, cx));
        let shows_light = matches!(page, Page::Fixtures | Page::Desk);
        self.session.update(cx, |session, cx| session.watch(shows_light, cx));
        cx.notify();
    }

    fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.page {
            Page::Functions => {
                self.functions.update(cx, |functions, cx| functions.focus(window, cx));
            }
            Page::Fixtures => self.fixtures.update(cx, |fixtures, cx| fixtures.focus(window, cx)),
            Page::Shows => self.shows.update(cx, |shows, cx| shows.focus(window, cx)),
            Page::Desk => self.desk.update(cx, |desk, cx| desk.focus(window, cx)),
            Page::Devices => self.devices.update(cx, |devices, cx| devices.focus(window, cx)),
            _ => self.focus.focus(window, cx),
        }
    }

    /// There is only one, which comes to the front.
    fn open_monitor(&mut self, cx: &mut Context<Self>) {
        let is_there = self.monitor.is_some_and(|window| {
            window.update(cx, |_, window, _| window.activate_window()).is_ok()
        });
        if is_there || self.opens_monitor {
            return;
        }
        self.opens_monitor = true;
        let app = cx.weak_entity();
        let go_back = Rc::new(move |request, cx: &mut gpui_kit::App| {
            _ = app.update(cx, |this, cx| this.go_back(request, cx));
        });
        let opening = monitor::open(self.session.clone(), go_back, cx);
        cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let window = opened.as_ref().ok().copied();
            let kept = this.update(cx, |this, cx| {
                this.opens_monitor = false;
                match opened {
                    Ok(window) => this.monitor = Some(window),
                    Err(error) => this.session.update(cx, |session, cx| {
                        session.tell(tr!("The monitor could not be opened: {error}", error), cx);
                    }),
                }
            });
            // The main window was closed in between.
            if let (Err(_), Some(window)) = (kept, window) {
                _ = window.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
    }

    fn close_monitor(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.monitor.take() {
            // The user may have closed it.
            _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }

    fn turn_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        let has_turned = match self.page {
            Page::Functions => self.functions.update(cx, |page, cx| page.turn_tab(forward, cx)),
            Page::Shows => self.shows.update(cx, |page, cx| page.turn_tab(forward, cx)),
            _ => false,
        };
        if !has_turned {
            cx.propagate();
        }
    }

    fn act(&mut self, action: LiveAction, cx: &mut Context<Self>) {
        let operating = self.session.read(cx).now().live.operating;
        if operating && matches!(action, LiveAction::StopAll { .. }) {
            // In a show, all means all, whichever window it comes from.
            self.in_main(cx, |main, _, cx| main.go_blind(cx));
        }
        self.session.update(cx, |session, cx| session.act(action, cx));
    }

    fn ask(&mut self, request: Request, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.ask(request, cx));
    }

    /// Not while the show is operated, as in QLC+.
    fn replace_show(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.session.read(cx).now().live.operating {
            return;
        }
        self.finish_typing(cx);
        let asked = ask_to_save(&self.session, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if asked.await {
                // The window may be closed by now.
                _ = this.update_in(cx, then);
            }
        })
        .detach();
    }

    fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.open(path, cx));
    }

    fn choose_project(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.replace_show(window, cx, |this, window, cx| {
            let given_up = this.session.read(cx).version();
            let prompt = tr!("Open a QLC+ project");
            this.choose(false, prompt, window, cx, move |this, path, window, cx| {
                let session = this.session.read(cx);
                if session.now().live.operating {
                    let text = tr!("The project was not opened, because the show is running now.");
                    this.session.update(cx, |session, cx| session.tell(text, cx));
                } else if session.version() == given_up {
                    this.open(path, cx);
                } else {
                    // The show went on while the user looked for the file.
                    this.replace_show(window, cx, |this, _, cx| this.open(path, cx));
                }
            });
        });
    }

    fn open_recent(&mut self, path: PathBuf, window: &Window, cx: &mut Context<Self>) {
        // A drive of the network that is gone answers late.
        let found = cx.background_spawn({
            let path = path.clone();
            async move { path.exists() }
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            // The window may be closed by now.
            _ = this.update_in(cx, |this, window, cx| match found {
                // The show may have changed until here, so nothing is asked before.
                true => this.replace_show(window, cx, |this, _, cx| this.open(path, cx)),
                false => {
                    let text = tr!("{file} was moved or deleted.", file = path.display());
                    this.session.update(cx, |session, cx| session.tell(text, cx));
                }
            });
        })
        .detach();
    }

    fn new_project(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.replace_show(window, cx, |this, _, cx| {
            this.is_new = true;
            this.session.update(cx, |session, cx| session.start_new(cx));
            cx.notify();
        });
    }

    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        if may_close(&self.session, window, cx) {
            cx.quit();
        }
    }

    fn save(&mut self, as_new: bool, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        save(&self.session, as_new, cx).detach();
    }

    /// Ending to operate stops the show, so it is never done by a slip.
    fn switch_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let live = &self.session.read(cx).now().live;
        if !live.operating || live.active.is_empty() {
            let operating = live.operating;
            return self.act(LiveAction::Operate(!operating), cx);
        }
        let answer = choose(
            tr!("Functions are still running"),
            Some(tr!("Design mode stops them.").into()),
            (&[text!("Stop and design"), text!("Cancel")], 1),
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                // The window may be closed by now.
                _ = this.update(cx, |this, cx| this.act(LiveAction::Operate(false), cx));
            }
        })
        .detach();
    }

    fn choose_resources(&mut self, window: &Window, cx: &mut Context<Self>) {
        let prompt = tr!("Choose the folder of QLC+");
        self.choose(true, prompt, window, cx, |this, path, _, cx| {
            this.session.update(cx, |session, cx| session.use_resources(path, cx));
        });
    }

    fn choose(
        &mut self,
        directories: bool,
        prompt: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let options = PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(prompt.into()),
        };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await
                && let Some(path) = paths.into_iter().next()
            {
                // The window may be closed by now.
                _ = this.update_in(cx, |this, window, cx| then(this, path, window, cx));
            }
        })
        .detach();
    }

    /// Where the keys that are pressed now belong to.
    fn context(&self, cx: &gpui_kit::App) -> String {
        match self.console.read(cx).is_designing(cx) && self.page == Page::Console {
            true => format!("{CONTEXT} {}", console::CONTEXT),
            false => CONTEXT.into(),
        }
    }

    /// With its name, or only with its icon where there is no room, but the page that is open keeps its name.
    fn tab(&self, page: Page, roomy: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let colours = colours(cx);
        let live = self.session.read(cx).now();
        let waiting = problems(live);
        let held = live.simple_desk.values.len();
        let is_classic = theme::skin(cx) == Skin::Classic;
        let plays = live.simple_desk.playbacks.values().any(|it| it.cue.is_some());
        let on = self.page == page && self.settings.is_none() && !self.shows_topics(cx);
        let (name, icon) = page.look();
        let label = translate(name);
        let (has_icon, has_name) = (is_classic || !(roomy || on), is_classic || roomy || on);
        h_flex()
            .id(name)
            .map(|tab| match is_classic && label.chars().count() > SHORT {
                true => tab.min_w_0(),
                false => tab.flex_shrink_0(),
            })
            .role(Role::Tab)
            .aria_label(match page {
                Page::Devices if waiting > 0 => {
                    tr!("{label}, needs attention: {waiting}", label, waiting)
                }
                Page::Desk if held > 0 => tr!("{label}, channels held: {held}", label, held),
                _ => label.into(),
            })
            .aria_selected(on)
            .test_support()
            .map(|tab| if roomy { tab.px_3() } else { tab.px_2() })
            .gap_2()
            .text_sm()
            .h_full()
            .map(|tab| match is_classic {
                // Attached to the page above, as in QLC+.
                true => tab
                    .border_r_1()
                    .border_color(colours.line)
                    .when(on, |tab| tab.bg(colours.raised)),
                false => tab
                    .rounded(sizes(cx).radius_sm)
                    .when(on, |tab| tab.font_medium().bg(colours.edit_soft)),
            })
            .text_color(match on {
                true if is_classic => colours.ink,
                true => colours.edit_ink,
                false => colours.ink_muted,
            })
            .when(has_icon, |tab| tab.child(div().flex_shrink_0().child(icon.image())))
            .when(has_name, |tab| tab.child(div().truncate().child(label)))
            .when(on, |tab| tab.flex_shrink_0())
            .when(!roomy, |tab| {
                tab.tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
            })
            .when(page == Page::Devices && waiting > 0, |tab| {
                let sign = Icon::new(IconName::TriangleAlert).xsmall().flex_shrink_0();
                tab.child(sign.text_color(colours.danger_ink))
            })
            // It wins over what plays, on every other page too.
            .when(page == Page::Desk && plays, |tab| tab.child(play_sign(colours)))
            .when(page == Page::Desk && held > 0, |tab| {
                let text = if roomy { tr!("{held} held", held) } else { held.to_string() };
                let sign = div()
                    .id("held")
                    .flex_shrink_0()
                    .text_color(colours.edit_ink)
                    .child(number(text));
                tab.child(sign.tooltip(move |window, cx| {
                    Tooltip::new(tr!("{held} held", held)).build(window, cx)
                }))
            })
            .tab_index(0)
            .when(!on, |tab| tab.hover(|style| style.bg(theme.muted)))
            .focus_visible(|style| style.shadow(focus_ring(cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                match event.click_count() {
                    2 => this.detach(page, None, window, cx),
                    _ => this.show_page(page, window, cx),
                }
            }))
    }

    /// The pages in this window.
    fn tabs(&self, roomy: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pages = Page::ALL.into_iter().filter(|page| !self.is_detached(*page));
        pages.map(|page| self.tab(page, roomy, cx).into_any_element()).collect()
    }

    /// Below the page in the classic look, as in QLC+.
    fn tab_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let roomy = window.viewport_size().width >= ROOMY;
        let tabs = self.tabs(roomy, cx);
        let theme = cx.theme();
        // Long names give way, never what stands behind them.
        h_flex()
            .h(sizes(cx).tab_bar)
            .flex_shrink_0()
            .pr_2()
            .gap_1()
            .border_t_1()
            .border_color(theme.sidebar_border)
            .bg(theme.sidebar)
            .child(h_flex().flex_1().min_w_0().h_full().children(tabs))
            .child(theme_switch(cx))
            .child(look_menu(cx))
    }

    /// What a small window has in a menu. See [`Self::folded`].
    fn tools(&self, cx: &mut Context<Self>) -> [Button; 3] {
        let context = &self.context(cx);
        let monitor =
            command("monitor", QlcIcon::Monitor, translate(MONITOR), (&OpenMonitor, context), true)
                .on_click(Self::pressed(|this, _, cx| this.open_monitor(cx), cx));
        let address = tool("address-tool", QlcIcon::DipSwitches, translate(ADDRESS_TOOL), true)
            .on_click(Self::pressed(|_, window, cx| show_address_tool(window, cx), cx));
        let whole = (&SwitchFullScreen as &dyn Action, context.as_str());
        let whole =
            command("full-screen", QlcIcon::FullScreen, translate(FULL_SCREEN), whole, true)
                .on_click(Self::pressed(|_, window, _| window.toggle_fullscreen(), cx));
        [monitor, address, whole]
    }

    fn dump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.read(cx).status == Status::Connected {
            self.finish_typing(cx);
            ask_about_dump(self.session.clone(), window, cx);
        }
    }

    fn can_edit_live(&self, cx: &gpui_kit::App) -> bool {
        let session = self.session.read(cx);
        let connected = session.status == Status::Connected;
        connected && session.now().live.operating && !session.is_kiosk()
    }

    fn switch_live_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.console.update(cx, |console, cx| console.switch_live_edit(window, cx));
    }

    /// Beside the console, which goes on in this window.
    fn live_edit_function(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = Pick {
            session: self.session.clone(),
            title: translate(LIVE_EDIT).into(),
            several: false,
            fits: |kind| {
                matches!(
                    kind,
                    FunctionKind::Scene(_)
                        | FunctionKind::Chaser(_)
                        | FunctionKind::Sequence(_)
                        | FunctionKind::Efx(_)
                        | FunctionKind::Matrix(_)
                )
            },
            without: BTreeSet::new(),
            extra: None,
        };
        let this = cx.weak_entity();
        pick_functions(pick, window, cx, move |chosen, window, cx| {
            _ = this.update(cx, |this, cx| {
                this.edit_beside(chosen.into_iter().collect(), window, cx);
            });
        });
    }

    fn live_edit(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let is_in_use = !self.console.read(cx).shows_spare();
        let (can, edits) = (self.can_edit_live(cx), self.console.read(cx).edits_live(cx));
        let console = match is_in_use {
            true => translate(LIVE_EDIT_CONSOLE),
            false => tr!("Only for the console in use. This one can always be edited."),
        };
        [
            tool("live-edit-function", QlcIcon::LiveEdit, translate(LIVE_EDIT), can)
                .on_click(Self::pressed(Self::live_edit_function, cx)),
            switch("live-edit", QlcIcon::LiveEditConsole, console, can && is_in_use, edits, cx)
                .on_click(Self::pressed(Self::switch_live_edit, cx)),
        ]
    }

    /// The tools that have no room in a small window, where blackout must never move.
    fn folded(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let connected = self.session.read(cx).status == Status::Connected;
        let (can, edits) = (self.can_edit_live(cx), self.console.read(cx).edits_live(cx));
        let can_edit_console = can && !self.console.read(cx).shows_spare();
        let app = cx.entity();
        Button::new("more").ghost().icon(IconName::Ellipsis).tooltip(tr!("More")).dropdown_menu(
            move |menu, _, _| {
                let item = |name, act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                    let app = app.clone();
                    PopupMenuItem::new(name).on_click(move |_, window, cx| {
                        app.update(cx, |app, cx| act(app, window, cx));
                    })
                };
                menu.item(
                    item(translate(SAVE_AS), |this, _, cx| this.save(true, cx))
                        .disabled(!connected),
                )
                .separator()
                .item(item(translate(MONITOR), |this, _, cx| this.open_monitor(cx)))
                .item(item(translate(ADDRESS_TOOL), |_, window, cx| show_address_tool(window, cx)))
                .item(item(translate(FULL_SCREEN), |_, window, _| window.toggle_fullscreen()))
                .separator()
                .item(item(translate(DUMP), Self::dump).disabled(!connected))
                .item(item(translate(LIVE_EDIT), Self::live_edit_function).disabled(!can))
                .item(
                    item(translate(LIVE_EDIT_CONSOLE), Self::switch_live_edit)
                        .checked(edits)
                        .disabled(!can_edit_console),
                )
            },
        )
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let roomy = window.viewport_size().width >= ROOMY;
        let tools = roomy.then(|| self.tools(cx)).map(|[monitor, address, screen]| {
            h_flex().gap_1().children([monitor, address]).child(divider(cx)).child(screen)
        });
        let live_edit = roomy.then(|| self.live_edit(cx));
        let dump = roomy.then(|| self.dump_tool(cx));
        let more = (!roomy).then(|| self.folded(cx));
        let save_as = roomy.then(|| self.save_as_tool(cx));
        let help = help_menu(cx);
        let recent = self.recent(cx);
        let [new, open] = self.open_tools(cx);
        let save = self.save_tool(cx);
        let [undo, redo] = self.history_tools(cx);
        let theme = cx.theme();
        h_flex()
            .h(sizes(cx).bar)
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(theme.title_bar_border)
            .bg(theme.title_bar)
            .children([new, open])
            .child(recent)
            .child(save)
            .children(save_as)
            .child(divider(cx))
            .children([undo, redo])
            .child(divider(cx))
            .children(tools)
            .children(more)
            .child(help)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .px_2()
                    .gap_2()
                    .justify_center()
                    .child(div().min_w_0().truncate().font_semibold().child(self.name(cx)))
                    .children(self.unsaved(cx)),
            )
            .children(dump)
            .children(live_edit.into_iter().flatten())
            .children(self.master(window, cx))
            .children(self.emergency(window, cx))
            .child(divider(cx))
            .child(self.mode_switch(cx))
    }

    /// Of the show that is open.
    fn name(&self, cx: &gpui_kit::App) -> String {
        let project = self.session.read(cx).now().project.as_deref();
        let nameless = if self.is_new { tr!("New project") } else { "QLCrs" };
        let project = project.and_then(|path| path.file_stem());
        project.map_or(nameless.into(), |name| name.to_string_lossy().into_owned())
    }

    fn unsaved(&self, cx: &gpui_kit::App) -> Option<impl IntoElement + use<>> {
        let text = div().id("unsaved").test_support().flex_shrink_0().text_sm();
        let text = text.text_color(cx.theme().muted_foreground).child(tr!("Not saved"));
        self.session.read(cx).has_unsaved().then_some(text)
    }

    /// A click on a tool, which the modern look also has in the menu of the project.
    fn pressed(
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
        cx.listener(move |this, _, window, cx| {
            this.close_menu(cx);
            act(this, window, cx);
        })
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.is_menu_open = false;
        cx.notify();
    }

    fn is_connected(&self, cx: &gpui_kit::App) -> bool {
        self.session.read(cx).status == Status::Connected
    }

    /// New and open.
    fn open_tools(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let session = self.session.read(cx);
        let operating = session.now().live.operating;
        let can = session.status == Status::Connected && !operating;
        let is_opening = session.is_opening();
        let context = &self.context(cx);
        [
            command("new", QlcIcon::New, tr!("New"), (&NewProject, context), can)
                .when(operating, |new| new.tooltip(tr!("New, in design mode only")))
                .on_click(Self::pressed(|this, window, cx| this.new_project(window, cx), cx)),
            command("open", QlcIcon::Open, tr!("Open"), (&OpenProject, context), can)
                .when(operating, |open| open.tooltip(tr!("Open, in design mode only")))
                .loading(is_opening)
                .on_click(Self::pressed(|this, window, cx| this.choose_project(window, cx), cx)),
        ]
    }

    fn save_tool(&self, cx: &mut Context<Self>) -> Button {
        let action = (&SaveProject as &dyn Action, self.context(cx));
        let action = (action.0, action.1.as_str());
        command("save", QlcIcon::Save, tr!("Save"), action, self.is_connected(cx))
            .loading(self.session.read(cx).is_saving())
            .on_click(cx.listener(|this, _, _, cx| this.save(false, cx)))
    }

    fn save_as_tool(&self, cx: &mut Context<Self>) -> Button {
        let context = &self.context(cx);
        let name = translate(SAVE_AS);
        let action = (&SaveProjectAs as &dyn Action, context.as_str());
        command("save-as", QlcIcon::SaveAs, name, action, self.is_connected(cx))
            .on_click(Self::pressed(|this, _, cx| this.save(true, cx), cx))
    }

    fn dump_tool(&self, cx: &mut Context<Self>) -> Button {
        let context = &self.context(cx);
        let action = (&DumpValues as &dyn Action, context.as_str());
        command("dump", QlcIcon::Dump, translate(DUMP), action, self.is_connected(cx))
            .on_click(Self::pressed(Self::dump, cx))
    }

    /// Undo and redo.
    fn history_tools(&self, cx: &mut Context<Self>) -> [Button; 2] {
        let connected = self.is_connected(cx);
        let history = &self.session.read(cx).now().history;
        let context = &self.context(cx);
        let undo = (history.undo.as_ref())
            .map_or(tr!("Nothing to undo").into(), |what| tr!("Undo: {what}", what));
        let redo = (history.redo.as_ref())
            .map_or(tr!("Nothing to redo").into(), |what| tr!("Redo: {what}", what));
        [
            Button::new("undo")
                .ghost()
                .icon(IconName::Undo2)
                .tooltip_with_action(undo, &Undo, Some(context))
                .disabled(!connected || history.undo.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.go_back(Request::Undo, cx))),
            Button::new("redo")
                .ghost()
                .icon(IconName::Redo2)
                .tooltip_with_action(redo, &Redo, Some(context))
                .disabled(!connected || history.redo.is_none())
                .on_click(cx.listener(|this, _, _, cx| this.go_back(Request::Redo, cx))),
        ]
    }

    fn mode_switch(&self, cx: &mut Context<Self>) -> Button {
        let connected = self.is_connected(cx);
        let operating = self.session.read(cx).now().live.operating;
        let is_modern = theme::skin(cx) == Skin::Modern;
        let mode = match operating {
            true => tr!("Switch to design mode"),
            false => tr!("Switch to operate mode"),
        };
        Button::new("mode")
            .ghost()
            .h(sizes(cx).bar_tool)
            // As wide as the longer word.
            .w(rems(if is_modern { 6.5 } else { 7.5 }))
            .tooltip_with_action(mode, &SwitchMode, Some(&self.context(cx)))
            .accessibility_label(mode)
            .child(match (operating, is_modern) {
                (true, _) => QlcIcon::Design.of_tool(connected, cx).into_any_element(),
                (false, false) => QlcIcon::Operate.of_tool(connected, cx).into_any_element(),
                // On the colour of the main button.
                (false, true) => Icon::new(IconName::Play).into_any_element(),
            })
            .child(if operating { tr!("Design") } else { tr!("Operate") })
            .disabled(!connected)
            .on_click(cx.listener(|this, _, window, cx| this.switch_mode(window, cx)))
    }

    /// The projects that were open last.
    fn recent(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = settings(cx).recent.clone();
        let app = cx.entity();
        let operating = self.session.read(cx).now().live.operating;
        let enabled = self.is_connected(cx) && !operating;
        Button::new("open-recent")
            .ghost()
            .compact()
            .w(sizes(cx).control_sm)
            .icon(IconName::ChevronDown)
            .tooltip(match operating {
                true => tr!("Recent projects, in design mode only"),
                false => tr!("Recent projects"),
            })
            .disabled(!enabled || all.is_empty())
            .dropdown_menu(move |menu, _, _| {
                all.iter().fold(menu, |menu, path| {
                    let (app, path) = (app.clone(), path.clone());
                    let shown = path.clone();
                    let item = PopupMenuItem::element(move |_, cx| recent_project(&shown, cx));
                    menu.item(item.on_click(move |_, window, cx| {
                        app.update(cx, |app, cx| {
                            app.close_menu(cx);
                            app.open_recent(path.clone(), window, cx);
                        });
                    }))
                })
            })
    }

    /// Only while it dims, because that is easily forgotten on the other pages.
    fn master(&self, window: &Window, cx: &mut Context<Self>) -> Option<Button> {
        let master = self.session.read(cx).now().live.grand_master;
        let roomy = window.viewport_size().width >= ROOMY;
        let name = if roomy { tr!("Grand master") } else { tr!("Master") };
        (master < u8::MAX).then(|| {
            Button::new("dimmed")
                .ghost()
                .h(sizes(cx).bar_tool)
                .label(format!("{name} {}", percent(master)))
                .tooltip(tr!("Grand master, in the virtual console"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_page(Page::Console, window, cx);
                }))
        })
    }

    /// What stops the light. An open dialog covers only the menu, which would open behind it.
    fn emergency(&self, window: &mut Window, cx: &mut Context<Self>) -> [AnyElement; 3] {
        let is_behind = window.has_active_dialog(cx);
        let is_modern = theme::skin(cx) == Skin::Modern;
        let colours = colours(cx);
        let session = self.session.read(cx);
        let connected = session.status == Status::Connected;
        let context = &self.context(cx);
        let live = &session.now().live;
        let preview = live.operating && session.is_previewing();
        let running = live.active.len() + usize::from(preview);
        let blackout = session.now().live.blackout;
        let idle = !connected || running == 0;
        let app = cx.entity();
        let stop = command(
            "stop-all",
            QlcIcon::StopAll,
            tr!("Stop all functions"),
            (&StopAll, context),
            !idle,
        )
        // Windows keeps this key for its Task Manager.
        .when(cfg!(windows), |stop| stop.tooltip(tr!("Stop all functions")))
        .h(sizes(cx).bar_tool)
        // Nothing beside it moves when the number comes: in Classic there is room for two digits.
        .map(|stop| match (is_modern, idle) {
            (false, _) => {
                stop.child(number(if idle { String::new() } else { running.to_string() }).w_6())
            }
            (true, true) => stop.compact().w(sizes(cx).bar_tool),
            // On its corner, where it needs no room.
            (true, false) => stop.compact().w(sizes(cx).bar_tool).child(
                number(running.to_string())
                    .absolute()
                    .top(rems(-0.2))
                    .right(rems(-0.2))
                    .px(rems(0.2))
                    .rounded_full()
                    .text_xs()
                    .line_height(rems(0.9))
                    .bg(colours.live)
                    .text_color(crate::theme::readable_on(colours.live)),
            ),
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.act(LiveAction::StopAll { fade_out: 0 }, cx);
        }));
        let fade = Button::new("stop-fading")
            .ghost()
            .compact()
            .h(sizes(cx).bar_tool)
            .when(is_modern, |fade| fade.w(sizes(cx).control_sm))
            .icon(IconName::ChevronDown)
            .tooltip(tr!("Fade and stop"))
            .disabled(idle || is_behind)
            .dropdown_menu(move |menu, _, _| {
                FADES.iter().fold(menu, |menu, &(fade_out, name)| {
                    let app = app.clone();
                    menu.item(PopupMenuItem::new(translate(name)).on_click(move |_, _, cx| {
                        app.update(cx, |app, cx| app.act(LiveAction::StopAll { fade_out }, cx));
                    }))
                })
            });
        let blackout_button = Button::new("blackout")
            .h(sizes(cx).bar_tool)
            // A notice says in words that it is on.
            .w(sizes(cx).bar_tool)
            .compact()
            .when(!blackout, |button| button.ghost())
            .tooltip(if blackout { tr!("Blackout is on") } else { tr!("Blackout") })
            .accessibility_label(tr!("Blackout"))
            .child(match blackout && connected {
                true => QlcIcon::Blackout.image_in(colours.on_danger).size(sizes(cx).sign),
                false => QlcIcon::Blackout.of_tool(connected, cx),
            })
            .when(blackout, |button| {
                // The kit's own danger look is a pale tint, too weak for this.
                let look = ButtonCustomVariant::new(cx)
                    .color(colours.danger.into())
                    .foreground(colours.on_danger.into())
                    .hover(colours.danger_ink.into())
                    .active(colours.danger_ink.into());
                button.custom(look).bg(colours.danger)
            })
            .toggled(blackout)
            .disabled(!connected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.act(LiveAction::Blackout(!blackout), cx);
            }));
        [
            within_reach(stop, is_behind && !idle, cx),
            fade.into_any_element(),
            within_reach(blackout_button, is_behind, cx),
        ]
    }

    /// Nothing is open yet, so there are no pages.
    fn is_waiting_for_show(&self, cx: &gpui_kit::App) -> bool {
        let session = self.session.read(cx);
        let now = session.now();
        !session.is_kiosk()
            && !self.is_new
            && self.main.is_none()
            && now.project.is_none()
            && now.show.functions.is_empty()
            && now.show.fixtures.is_empty()
    }

    fn content(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = self.session.read(cx);
        let opening = session.is_opening();
        let button = |id: &'static str, label: &'static str| Button::new(id).label(label).primary();
        match &session.status {
            Status::NoResources => {
                let text = tr!("QLCrs uses the fixtures and effects that come with QLC+. \
                            Choose the folder where QLC+ is installed.");
                empty(tr!("Where is QLC+?"), Some(text), cx)
                    .child(button("choose-resources", tr!("Choose folder")).mt_2().on_click(
                        cx.listener(|this, _, window, cx| {
                            this.choose_resources(window, cx);
                        }),
                    ))
                    .into_any_element()
            }
            Status::Connecting => empty(tr!("Starting"), None, cx).into_any_element(),
            _ if self.is_waiting_for_show(cx) => empty(
                tr!("Open a show"),
                Some(tr!("QLCrs opens .qxw projects of QLC+ 4 and 5.")),
                cx,
            )
            .child(button("open-first", tr!("Open project")).mt_2().loading(opening).on_click(
                cx.listener(|this, _, window, cx| {
                    this.choose_project(window, cx);
                }),
            ))
            .child(
                Button::new("new-first")
                    .label(tr!("New project"))
                    .disabled(opening)
                    .on_click(cx.listener(|this, _, window, cx| this.new_project(window, cx))),
            )
            .into_any_element(),
            _ => match self.page {
                Page::Fixtures => self.fixtures.clone().into_any_element(),
                Page::Functions => self.functions.clone().into_any_element(),
                Page::Devices => self.devices.clone().into_any_element(),
                Page::Console => self.console.clone().into_any_element(),
                Page::Desk => self.desk.clone().into_any_element(),
                Page::Shows => self.shows.clone().into_any_element(),
            },
        }
    }
}

impl Render for App {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_kiosk = self.session.read(cx).is_kiosk();
        let is_whole = !is_kiosk && self.main.is_none();
        let is_modern = theme::skin(cx) == Skin::Modern;
        // The arrows would move widgets while an open menu or the card of the tour has the keyboard.
        let is_covered = self.is_menu_open || self.tour_focus.contains_focused(window, cx);
        let context = match is_covered {
            true => CONTEXT.into(),
            false => self.context(cx),
        };
        let context = KeyContext::parse(&context).unwrap_or_default();
        v_flex()
            .track_focus(&self.focus)
            .key_context(context)
            // After all shortcuts, but before a control that has the focus takes Enter or Space.
            .capture_key_down(cx.listener(|this, event, window, cx| {
                if this.page == Page::Console && !window.has_focused_input(cx) {
                    this.console.update(cx, |console, cx| console.key_down(event, window, cx));
                }
            }))
            .capture_key_up(cx.listener(|this, event, _, cx| {
                this.console.update(cx, |console, cx| console.key_up(event, cx));
            }))
            .on_modifiers_changed(cx.listener(|this, event, _, cx| {
                this.console.update(cx, |console, cx| console.modifiers_changed(event, cx));
            }))
            .on_action(cx.listener(|this, _: &StopAll, _, cx| {
                this.act(LiveAction::StopAll { fade_out: 0 }, cx);
            }))
            // Also right after a click outside the page, as in QLC+.
            .on_action(cx.listener(|this, &NewFunction(new): &NewFunction, window, cx| {
                if this.page == Page::Functions {
                    this.functions
                        .update(cx, |functions, cx| functions.new_function(new, window, cx));
                } else {
                    // The console may use the same key.
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.turn_tab(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| this.turn_tab(false, cx)))
            .on_action(cx.listener(|this, _: &OpenWizard, window, cx| {
                if this.page == Page::Functions {
                    this.functions
                        .update(cx, |functions, cx| functions.open_wizard(false, window, cx));
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &console::AskSettings, window, cx| {
                match this.main.is_none() {
                    true => this.show_settings(Chapter::Console, window, cx),
                    false => {
                        let console = this.console.read(cx).shown().clone();
                        console.update(cx, |console, cx| console.ask_for_settings(window, cx));
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &console::AskWizard, window, cx| {
                let in_spare = this.console.read(cx).shows_spare();
                this.functions
                    .update(cx, |functions, cx| functions.open_wizard(in_spare, window, cx));
            }))
            .on_action(cx.listener(|this, _: &NewFolder, window, cx| {
                if this.page == Page::Functions {
                    this.functions.update(cx, |functions, cx| functions.new_folder(window, cx));
                } else {
                    cx.propagate();
                }
            }))
            // Wherever the focus is, as in QLC+.
            .on_action(cx.listener(|this, edit: &console::Edit, window, cx| {
                if !this.console.update(cx, |console, cx| console.act(edit.0, window, cx)) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                if this.main.is_some() {
                    return this.after_edits(cx, |main, window, cx| {
                        window.activate_window();
                        main.quit(window, cx);
                    });
                }
                this.quit(window, cx);
            }))
            .when(is_whole, |view| {
                view.on_action(cx.listener(|this, _: &NewProject, window, cx| {
                    this.new_project(window, cx);
                }))
                .on_action(cx.listener(|this, _: &OpenProject, window, cx| {
                    this.choose_project(window, cx);
                }))
                .on_action(cx.listener(|this, _: &OpenMonitor, _, cx| this.open_monitor(cx)))
                .on_action(cx.listener(|this, _: &Find, window, cx| match this.finds_by_key(cx) {
                    true => this.find(window, cx),
                    false => cx.propagate(),
                }))
                .on_action(cx.listener(|this, _: &DumpValues, window, cx| this.dump(window, cx)))
                .on_action(
                    cx.listener(|this, _: &SwitchMode, window, cx| this.switch_mode(window, cx)),
                )
            })
            // What a window with only one area has, too.
            .when(!is_kiosk, |view| {
                view.on_action(cx.listener(|this, _: &SaveProject, _, cx| {
                    this.after_edits(cx, |main, _, cx| main.save(false, cx));
                }))
                .on_action(cx.listener(|this, _: &SaveProjectAs, _, cx| {
                    this.after_edits(cx, |main, _, cx| main.save(true, cx));
                }))
                .on_action(|_: &SwitchFullScreen, window, _| window.toggle_fullscreen())
                .on_action(cx.listener(|this, _: &OpenManual, _, cx| {
                    this.close_menu(cx);
                    this.open_manual(cx);
                }))
                .on_action(cx.listener(|this, _: &Undo, _, cx| this.go_back(Request::Undo, cx)))
                .on_action(cx.listener(|this, _: &Redo, _, cx| this.go_back(Request::Redo, cx)))
            })
            .size_full()
            .bg(if is_whole { colours(cx).ground } else { colours(cx).page })
            .text_color(theme.foreground)
            .when(is_whole, |view| match is_modern {
                true => view.child(self.modern_bar(window, cx)),
                false => view.child(self.bar(window, cx)),
            })
            .when(is_whole && self.agent_bar == AgentBar::Top, |view| view.child(self.agents(cx)))
            .child(match is_whole {
                true => framed(
                    match self.settings.as_ref().filter(|_| is_modern) {
                        Some(settings) => settings.clone().into_any_element(),
                        None if self.shows_topics(cx) => self.topics(cx).into_any_element(),
                        None => self.content(cx),
                    },
                    cx,
                ),
                false => v_flex().flex_1().min_h_0().child(self.content(cx)),
            })
            .child(self.notices(window, cx))
            .when(is_whole && self.agent_bar == AgentBar::Bottom, |view| {
                view.child(self.agents(cx))
            })
            .when(is_whole && !is_modern, |view| view.child(self.tab_bar(window, cx)))
            .when(is_whole, |view| view.children(self.tour_card(cx)))
    }
}

fn help_menu(cx: &mut Context<App>) -> impl IntoElement + use<> {
    let app = cx.entity();
    tool("help", QlcIcon::Help, tr!("Help"), true).flex_shrink_0().dropdown_menu(
        move |menu, _, cx| {
            let session = app.read(cx).session.clone();
            let (app, other, third) = (app.clone(), app.clone(), app.clone());
            let language = PopupMenuItem::new(menu_name()).on_click(move |_, window, cx| {
                app.update(cx, |app, cx| {
                    app.close_menu(cx);
                    app.ask_for_language(window, cx);
                });
            });
            let about = PopupMenuItem::new(tr!("About QLCrs")).on_click(move |_, window, cx| {
                other.update(cx, |app, cx| app.close_menu(cx));
                show_about(window, cx);
            });
            let agents = are_known(session.read(cx)).then(|| {
                PopupMenuItem::new(tr!("Agents…")).on_click(move |_, window, cx| {
                    third.update(cx, |app, cx| app.close_menu(cx));
                    ask_about_agents(&session, window, cx);
                })
            });
            let menu =
                menu.menu(tr!("Manual of QLC+"), Box::new(OpenManual)).item(about).item(language);
            agents.into_iter().fold(menu, |menu, item| menu.item(item))
        },
    )
}

fn theme_switch(cx: &gpui_kit::App) -> Button {
    let is_dark = cx.theme().is_dark();
    Button::new("theme")
        .ghost()
        .icon(if is_dark { IconName::Sun } else { IconName::Moon })
        .tooltip(if is_dark { tr!("Light colors") } else { tr!("Dark colors") })
        .on_click(|_, _, cx| theme::toggle(cx))
}

/// The looks of the window.
fn look_menu(cx: &mut Context<App>) -> impl IntoElement + use<> {
    let app = cx.entity();
    let now = theme::skin(cx);
    Button::new("look").ghost().icon(IconName::Palette).tooltip(tr!("Look")).dropdown_menu(
        move |menu, _, _| {
            [(tr!("Classic"), Skin::Classic), (tr!("Modern"), Skin::Modern)].into_iter().fold(
                menu,
                |menu, (name, skin)| {
                    let app = app.clone();
                    let item = PopupMenuItem::new(name).checked(now == skin);
                    menu.item(item.on_click(move |_, _, cx| {
                        theme::change_skin(skin, cx);
                        app.update(cx, |app, cx| {
                            app.close_menu(cx);
                            app.offer_tour(cx);
                        });
                    }))
                },
            )
        },
    )
}

/// The page between the bars of the window.
fn framed(content: AnyElement, cx: &gpui_kit::App) -> Div {
    let (sizes, colours) = (sizes(cx), colours(cx));
    let page = v_flex().size_full().p(sizes.page_pad).rounded(sizes.radius_page).bg(colours.page);
    v_flex().flex_1().min_h_0().px(sizes.page_gap).pb(sizes.page_gap).child(page.child(content))
}

/// The versions of a show often differ only in the end of their names, so these are whole.
fn recent_project(path: &Path, cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let part = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    v_flex().max_w(rems(30.0)).child(part(path.file_name())).child(
        div()
            .truncate()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(part(path.parent().map(Path::as_os_str))),
    )
}

/// Draws a control of the bar in front of an open dialog.
fn within_reach(control: impl IntoElement, is_behind: bool, cx: &gpui_kit::App) -> AnyElement {
    if !is_behind {
        return control.into_any_element();
    }
    let back = div().rounded(cx.theme().radius).bg(cx.theme().title_bar).occlude();
    deferred(back.child(control)).with_priority(TOP_PRIORITY).into_any_element()
}
