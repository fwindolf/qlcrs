//! Saving the project, and the questions before something would be lost.

use std::path::Path;

use gpui_kit::*;
use qlcrs_api::Request;
use qlcrs_language::{text, tr};

use crate::session::{Session, Status};
use crate::shared::dialog::choose;

/// Saves into the file of the project, or asks for a new one. Gives whether it was saved.
pub fn save(session: &Entity<Session>, as_new: bool, cx: &App) -> Task<bool> {
    let session = session.clone();
    cx.spawn(async move |cx| {
        let project = session.read_with(cx, |session, _| session.now().project.clone());
        let (path, is_new) = match project {
            Some(project) if !as_new => (project, false),
            project => {
                let folder = project.as_deref().and_then(Path::parent).unwrap_or(Path::new(""));
                let name = project.as_deref().and_then(Path::file_stem);
                let name = name.map_or(tr!("Show").into(), |name| name.to_string_lossy());
                let name = format!("{name}.qxw");
                let chosen = cx.update(|cx| cx.prompt_for_new_path(folder, Some(&name))).await;
                let Ok(Ok(Some(path))) = chosen else { return false };
                (path, true)
            }
        };
        let saved = session.update(cx, |session, cx| session.save(path, is_new, cx));
        saved.await.is_ok()
    })
}

/// Before the show is replaced or ends. Gives whether to go on.
pub fn ask_to_save(session: &Entity<Session>, window: &Window, cx: &App) -> Task<bool> {
    let (session, window) = (session.clone(), window.window_handle());
    cx.spawn(async move |cx| {
        let connected = session.read_with(cx, |session, _| {
            session.status == Status::Connected && session.has_unsaved()
        });
        if !connected {
            return true;
        }
        const ANSWERS: &[&str] = &[text!("Save"), text!("Don't save"), text!("Cancel")];
        match ask(window, tr!("The project has unsaved changes"), None, ANSWERS, cx).await {
            Some(0) => cx.update(|cx| save(&session, false, cx)).await,
            Some(1) => true,
            _ => false,
        }
    })
}

/// Closing the window ends the engine too, but never a running show or unsaved changes without a
/// question.
pub fn may_close(session: &Entity<Session>, window: &mut Window, cx: &mut App) -> bool {
    let now = session.read(cx);
    if now.status != Status::Connected {
        return true;
    }
    let is_kiosk = now.is_kiosk();
    // A kiosk takes the show with it, because nobody could operate it any more.
    // In operate mode, faders can light the stage without any function.
    let live = &now.now().live;
    let runs = (live.operating || !live.active.is_empty()) && !is_kiosk;
    if !runs && !now.has_unsaved() && !is_kiosk {
        session.update(cx, |session, cx| session.ask(Request::Shutdown, cx));
        return true;
    }
    let handle = window.window_handle();
    let session = session.clone();
    cx.spawn(async move |cx| {
        if runs {
            const ANSWERS: &[&str] =
                &[text!("Keep playing"), text!("End the show"), text!("Cancel")];
            let text = Some(tr!("It can go on without this window."));
            match ask(handle, tr!("The show is still running"), text, ANSWERS, cx).await {
                Some(0) => return cx.update(|cx| cx.quit()),
                Some(1) => {}
                _ => return,
            }
        }
        if is_kiosk {
            // Somebody in the audience may have found the button.
            const ANSWERS: (&[&str], usize) = (&[text!("Close"), text!("Cancel")], 1);
            let question = tr!("Close the program?");
            let text = Some(tr!("The show ends, too."));
            let answer = handle.update(cx, |_, window, cx| {
                choose(question, text.map(Into::into), ANSWERS, window, cx)
            });
            let Ok(answer) = answer else { return };
            if answer.await != Ok(0) {
                return;
            }
        }
        let asked = handle.update(cx, |_, window, cx| ask_to_save(&session, window, cx));
        let Ok(asked) = asked else { return };
        if asked.await {
            session.update(cx, |session, cx| session.ask(Request::Shutdown, cx));
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
    false
}

/// The first answer is the safe one. Gives the number of the answer, or `None` if the question or the window was closed.
async fn ask(
    window: AnyWindowHandle,
    question: &'static str,
    text: Option<&'static str>,
    answers: &'static [&'static str],
    cx: &mut AsyncApp,
) -> Option<usize> {
    let answer = window.update(cx, |_, window, cx| {
        choose(question, text.map(Into::into), (answers, 0), window, cx)
    });
    answer.ok()?.await.ok()
}
