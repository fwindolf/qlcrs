//! The console in use and the one that is not, which can be rebuilt meanwhile.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_core::{Command, Part, SpareConsole};
use qlcrs_language::{means, text, tr, translate};

use super::Console;
use super::tools::Do;
use crate::icons::QlcIcon;
use crate::launch::Launch;
use crate::session::{Session, Status};
use crate::shared::dialog::choose;
use crate::shared::parts::{divider, tool, toolbar};
use crate::shared::spot::{Spot, Spotted as _};

const ADD: &str = text!("Add a second console");
/// For undo.
const CHANGE_OVER: &str = text!("Use the other console");

/// Without a second console it is nothing but the one of QLC+.
pub struct Consoles {
    session: Entity<Session>,
    in_use: Entity<Console>,
    spare: Option<Spare>,
    shows_spare: bool,
    is_on_screen: bool,
    /// A new one is shown as soon as it is there.
    awaits_spare: bool,
    window: AnyWindowHandle,
    _keys: Subscription,
}

/// The console that is not in use, with its own connection to the engine.
struct Spare {
    session: Entity<Session>,
    console: Entity<Console>,
}

/// As the user knows it, whichever of the two is in use.
fn name(is_first: bool) -> &'static str {
    if is_first { tr!("Console 1") } else { tr!("Console 2") }
}

impl Consoles {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let is_on_screen = session.read(cx).is_kiosk();
        let in_use = cx.new(|cx| Console::new(session.clone(), window, cx));
        cx.subscribe_in(&in_use, window, |this, _, _: &AddSpare, window, cx| {
            this.ask_for_spare(window, cx);
        })
        .detach();
        let (this, window) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, pressed_in, cx| {
            if pressed_in.window_handle() == window {
                _ = this.update(cx, |this, cx| this.press(&event.keystroke, pressed_in, cx));
            }
        });
        Self {
            session,
            in_use,
            spare: None,
            shows_spare: false,
            is_on_screen,
            awaits_spare: false,
            window,
            _keys: keys,
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        // A kiosk only operates.
        let has_spare = session.now().show.spare.is_some() && !session.is_kiosk();
        if has_spare && self.spare.is_none() {
            // Two engines could start at once after one has ended.
            let launch = Launch { only_joins: true, ..session.launch.clone() };
            let session = cx.new(|cx| Session::for_spare(launch, cx));
            cx.observe(&session, |this, spare, cx| {
                // Only the other one has a place for it.
                if let Some(notice) = spare.update(cx, |spare, _| spare.notice.take()) {
                    this.session.update(cx, |session, cx| session.tell(notice, cx));
                }
                cx.notify();
            })
            .detach();
            let console = cx.new(|cx| Console::new(session.clone(), window, cx));
            self.spare = Some(Spare { session, console });
            if std::mem::take(&mut self.awaits_spare) {
                self.show(true, window, cx);
            }
        } else if !has_spare && self.spare.is_some() {
            self.show(false, window, cx);
            self.spare = None;
        }
        cx.notify();
    }

    pub fn shown(&self) -> &Entity<Console> {
        let spare = self.spare.as_ref().filter(|_| self.shows_spare);
        spare.map_or(&self.in_use, |spare| &spare.console)
    }

    pub fn shows_spare(&self) -> bool {
        self.shows_spare && self.spare.is_some()
    }

    fn show(&mut self, spare: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_spare != spare {
            let copied = self.shown().clone().update(cx, |console, cx| {
                console.let_go(cx);
                console.show_on_screen(false, cx);
                console.editing.copied.clone()
            });
            self.shows_spare = spare;
            if spare && self.edits_live(cx) {
                // Nobody would see why the keys of the show do nothing.
                self.switch_live_edit(window, cx);
            }
            self.shown().clone().update(cx, |console, _| {
                // What was cut there stays there.
                (console.editing.copied, console.editing.is_cut) = (copied, false);
            });
            self.show_on_screen(self.is_on_screen, cx);
        }
        cx.notify();
    }

    /// Selects a widget in the console that has it.
    pub fn bring_to_sight(&mut self, part: &Part, window: &mut Window, cx: &mut Context<Self>) {
        let (is_in_spare, part) = match part {
            Part::InSpare(part) => (true, &**part),
            part => (false, part),
        };
        let &Part::Widget(id) = part else { return };
        if !is_in_spare || self.spare.is_some() {
            self.show(is_in_spare, window, cx);
            self.shown().clone().update(cx, |console, cx| console.bring_to_sight(id, cx));
        }
    }

    pub fn show_on_screen(&mut self, is_on_screen: bool, cx: &mut Context<Self>) {
        self.is_on_screen = is_on_screen;
        self.shown().clone().update(cx, |console, cx| console.show_on_screen(is_on_screen, cx));
    }

    pub fn place_close_button(&mut self, place: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        self.in_use.update(cx, |console, _| console.close_button = place);
    }

    pub fn is_designing(&self, cx: &App) -> bool {
        self.shown().read(cx).is_designing()
    }

    pub fn edits_live(&self, cx: &App) -> bool {
        self.in_use.read(cx).edits_live()
    }

    pub fn switch_live_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_use.update(cx, |console, cx| console.switch_live_edit(window, cx));
    }

    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.in_use.update(cx, |console, cx| console.let_go(cx));
        if let Some(spare) = &self.spare {
            spare.console.update(cx, |console, cx| console.let_go(cx));
        }
    }

    /// While the other one is edited, the keys of the show come before those of the tools.
    fn press(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let is_free = !window.has_focused_input(cx) && !window.has_active_dialog(cx);
        if self.shows_spare() && self.is_on_screen && is_free {
            self.in_use.update(cx, |console, cx| {
                let is_held = console.keys.contains_key(&key.key);
                let keystroke = key.clone();
                let event = KeyDownEvent { keystroke, is_held, prefer_character_input: false };
                console.key_down(&event, window, cx);
            });
        }
    }

    /// Keys operate the console in use, whichever one is shown.
    pub fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows_spare() {
            // See [`Self::press`]. It still comes here.
            return;
        }
        self.in_use.update(cx, |console, cx| console.key_down(event, window, cx));
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.shown().clone().update(cx, |console, cx| console.keep_typed(cx));
    }

    pub fn key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        self.in_use.update(cx, |console, cx| console.key_up(event, cx));
    }

    pub fn modifiers_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        self.in_use.update(cx, |console, cx| console.modifiers_changed(event, cx));
    }

    /// Gives whether it was for the console.
    pub fn act(&mut self, what: Do, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.shown().clone().update(cx, |console, cx| console.act(what, window, cx))
    }

    /// In a show it changes the light, so a slip must not do it. The answer never comes if it is no.
    fn ask_to_change_over(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(is_first) = self.spare_is_first(cx) else { return };
        if !self.session.read(cx).operates() {
            return then(self, cx);
        }
        let text = tr!(
            "Faders that are only in {console} let go of their channels.",
            console = name(!is_first)
        );
        let question = tr!("Use {console} now?", console = name(is_first));
        let answers = (&[text!("Use this console"), text!("Cancel")][..], 1);
        let answer = choose(question, Some(text.into()), answers, window, cx);
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                // The window may be closed by now, and somebody else may have changed over.
                _ = this.update(cx, |this, cx| {
                    if this.spare_is_first(cx) == Some(is_first) {
                        then(this, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Undo and redo ask, too, where they change over during the show. Gives whether they do.
    pub fn asks_to_go_back(&mut self, request: &Request, cx: &mut Context<Self>) -> bool {
        let changes_over = |this: &Self, request: &Request, cx: &App| {
            let session = this.session.read(cx);
            let history = &session.now().history;
            let edit = match request {
                Request::Undo => &history.undo,
                Request::Redo => &history.redo,
                _ => return false,
            };
            session.operates() && edit.as_deref().is_some_and(|edit| means(edit, CHANGE_OVER))
        };
        if !changes_over(self, request, cx) {
            return false;
        }
        let (request, window) = (request.clone(), self.window);
        cx.spawn(async move |this, cx| {
            // Without the window, nobody can answer.
            _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.ask_to_change_over(window, cx, move |this, cx| {
                        if changes_over(this, &request, cx) {
                            this.session.update(cx, |session, cx| session.ask(request, cx));
                        }
                    });
                })
            });
        })
        .detach();
        true
    }

    fn change_over(&mut self, cx: &mut Context<Self>) {
        let Some(spare) = &self.spare else { return };
        let window = self.window;
        // After the edits of the same session.
        let done = spare.session.update(cx, |session, cx| {
            session.edit_and_wait(translate(CHANGE_OVER).into(), vec![Command::SwapConsoles], cx)
        });
        cx.spawn(async move |this, cx| {
            if done.await.is_ok() {
                // The user goes on looking at the same one.
                _ = window.update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| this.show(false, window, cx))
                });
            }
        })
        .detach();
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let (Some(spare), Some(is_first)) = (&self.spare, self.spare_is_first(cx)) else { return };
        let label = tr!("Delete {console}", console = name(is_first));
        spare.session.update(cx, |session, cx| {
            session.edit(label, vec![Command::SetSpare(None)], cx);
        });
    }

    /// It begins as a copy, or with nothing in it.
    fn ask_for_spare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const ANSWERS: &[&str] =
            &[text!("Copy of this console"), text!("Empty console"), text!("Cancel")];
        let answer = choose(translate(ADD), None, (ANSWERS, 0), window, cx);
        cx.spawn(async move |this, cx| {
            let Ok(answer @ (0 | 1)) = answer.await else { return };
            // The window may be closed by now.
            _ = this.update(cx, |this, cx| {
                let show = this.session.read(cx).ahead();
                // Somebody else may have added one.
                if show.spare.is_some() {
                    return;
                }
                let mut widgets = show.console.clone();
                widgets.retain(|_, widget| answer == 0 || widget.is_page());
                let spare = SpareConsole { widgets, size: show.console_size, is_first: false };
                let commands = vec![Command::SetSpare(Some(Box::new(spare)))];
                this.awaits_spare = true;
                this.session.update(cx, |session, cx| {
                    session.edit(translate(ADD).into(), commands, cx);
                });
            });
        })
        .detach();
    }

    fn spare_is_first(&self, cx: &App) -> Option<bool> {
        Some(self.session.read(cx).now().show.spare.as_ref()?.is_first)
    }

    fn bar(&self, is_first: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // In this order, whichever of them is in use.
        let tabs = [true, false].map(|first| {
            let name = name(first);
            if first == is_first { name.into() } else { tr!("{console} (in use)", console = name) }
        });
        let shown = if self.shows_spare { is_first } else { !is_first };
        let connected = self.session.read(cx).status == Status::Connected;
        let change = Button::new("use-console")
            .ghost()
            .disabled(!connected)
            .child(QlcIcon::Operate.image())
            .child(tr!("Use this console"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.ask_to_change_over(window, cx, Self::change_over);
            }));
        let delete = tool("delete-console", QlcIcon::Delete, tr!("Delete this console"), connected)
            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
        toolbar(cx)
            .child(
                TabBar::new("consoles")
                    .segmented()
                    .selected_index(usize::from(!shown))
                    .children(tabs.map(|name| Tab::new().label(name)))
                    .on_click(cx.listener(move |this, index: &usize, window, cx| {
                        this.show((*index == 0) == is_first, window, cx);
                    })),
            )
            .when(self.shows_spare, |bar| bar.child(change).child(divider(cx)).child(delete))
    }
}

impl Render for Consoles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_first = self.spare.as_ref().and_then(|_| self.spare_is_first(cx));
        let bar = is_first.map(|is_first| self.bar(is_first, cx));
        v_flex()
            .size_full()
            .children(bar.map(|bar| div().flex_shrink_0().child(bar).spot(Spot::SecondConsole)))
            .child(div().flex_1().min_h_0().child(self.shown().clone()))
    }
}

/// The user wants a second console.
pub struct AddSpare;

impl EventEmitter<AddSpare> for Console {}

impl Console {
    /// Beside the console, because it is needed most during a show.
    pub(super) fn add_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let session = self.session.read(cx);
        let has_one = session.now().show.spare.is_some() || session.is_for_spare();
        (!has_one && !session.is_kiosk()).then(|| {
            let is_connected = session.status == Status::Connected;
            let add = tool("add-console", QlcIcon::Console, translate(ADD), is_connected)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AddSpare)));
            v_flex().child(add).spot(Spot::SecondConsole)
        })
    }
}
