//! Windows in front of the page whose input goes to the engine.

use std::rc::Rc;

use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::*;
use qlcrs_core::Command;
use qlcrs_language::tr;

use crate::session::Session;
use crate::shared::dialog::ask_and_keep;
use crate::shared::form::problem;

/// What a window changes: the name of the edit for undo, and its commands.
pub type Change = (String, Vec<Command>);

/// What comes of the input.
pub enum Taken {
    /// Something is missing, so the window stays.
    Missing,
    /// There is nothing to change, so the window closes.
    Nothing,
    /// It cannot be changed now, and why. The window stays.
    Refused(String),
    Change(Change),
}

/// A window to ask with.
pub struct Question {
    pub title: SharedString,
    pub form: AnyView,
    /// The name of the main button.
    pub action: SharedString,
    pub width: Pixels,
    /// The number of the show that the form was filled from, if the form would take back what others changed
    /// since then. The engine refuses that.
    pub since: Option<u64>,
}

/// The form, and why its input was refused.
struct Page {
    form: AnyView,
    since: Option<u64>,
    problem: Option<String>,
    sending: Option<Task<()>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self
            .problem
            .clone()
            .map(|text| div().id("refused").test_support().child(problem(text, cx)));
        // Takes no space, and lets a test wait for the answer.
        let sending = self.sending.as_ref().map(|_| div().id("sending").test_support().absolute());
        v_flex().gap_2().child(self.form.clone()).children(problem).children(sending)
    }
}

/// Shows the form above "Cancel" and a button that waits until it is `ready`. The window closes once the engine
/// has taken the change, and then it is `done`, so nothing that was entered is lost.
///
/// `finish` comes first and ends what is being typed. `take` comes once everybody has heard of that, and is told
/// whether the input was refused before, so that the user knows what it replaces.
pub fn ask_and_send(
    question: Question,
    session: Entity<Session>,
    window: &mut Window,
    cx: &mut App,
    (ready, finish): (impl Fn(&App) -> bool + 'static, impl Fn(&mut App) + 'static),
    take: impl Fn(bool, &mut App) -> Taken + 'static,
    done: impl Fn(&mut Window, &mut App) + 'static,
) {
    let Question { title, form, action, width, since } = question;
    let page = cx.new(|_| Page { form, since, problem: None, sending: None });
    let (take, done) = (Rc::new(take), Rc::new(done));
    let (shown, asked, leaving) = (page.clone(), page.clone(), page.clone());
    let ready = move |cx: &App| asked.read(cx).sending.is_none() && ready(cx);
    let send = move |window: &mut Window, cx: &mut App| {
        if page.read(cx).sending.is_some() {
            return false;
        }
        finish(cx);
        let (page, session) = (page.clone(), session.clone());
        let (take, done) = (take.clone(), done.clone());
        window.defer(cx, move |window, cx| {
            let was_refused = page.read(cx).problem.is_some();
            match take(was_refused, cx) {
                Taken::Missing => {}
                Taken::Nothing => window.close_dialog(cx),
                Taken::Change((_, commands)) if commands.is_empty() => window.close_dialog(cx),
                Taken::Refused(why) => page.update(cx, |page, cx| page.refuse(why, cx)),
                Taken::Change(change) => {
                    page.update(cx, |page, cx| page.send(change, session, done, window, cx));
                }
            }
        });
        false
    };
    // Otherwise the answer would close whatever is open then.
    let leave = move |_: &mut Window, cx: &mut App| leaving.read(cx).sending.is_none();
    ask_and_keep(title, shown, (action, ready), width, window, cx, (send, leave));
}

impl Page {
    fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        self.problem = Some(why);
        cx.notify();
    }

    fn send(
        &mut self,
        change: Change,
        session: Entity<Session>,
        done: Rc<impl Fn(&mut Window, &mut App) + 'static>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let number = self.since.unwrap_or(session.read(cx).now().number);
        let answer = session.update(cx, |session, cx| session.edit_from_window(change, number, cx));
        self.sending = Some(cx.spawn_in(window, async move |page, cx| {
            let answer = answer.await;
            _ = page.update_in(cx, |page, window, cx| {
                page.sending = None;
                match answer {
                    Ok(_) => {
                        window.close_dialog(cx);
                        window.defer(cx, move |window, cx| done(window, cx));
                    }
                    Err(why) => {
                        let again = tr!("Your input is still here. OK tries it again, and replaces what others have changed.");
                        page.since = None;
                        page.refuse(format!("{why} {again}"), cx);
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
