//! Importing and exporting fixtures as `.qxfl` files, as QLC+ 4 does.

use std::path::{Path, PathBuf};

use gpui_kit::{App, AppContext, Context, Window};
use qlcrs_api::{Answer, Request};
use qlcrs_core::{Command, LeftOut, LeftOutReason, Show, add_rig};
use qlcrs_language::{heard, text, tr, translate};

use super::Fixtures;
use super::details::address_range;
use super::rows::Row;
use crate::session::ListLosses;
use crate::shared::dialog::{choose, tell};
use crate::shared::file::pick_file;
use crate::shared::parts::universe_name;

const EXTENSION: &str = "qxfl";

/// For undo.
pub const IMPORT: &str = text!("Import fixtures");

impl Fixtures {
    pub(super) fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_last(cx);
        pick_file(tr!("Import fixtures"), window, cx, |this, path, window, cx| {
            this.import_from(path, window, cx);
        });
    }

    /// What an earlier list could not bring is no news any more. Other notices stay.
    fn forget_last(&mut self, cx: &mut Context<Self>) {
        let told = self.told_list.take();
        self.session.update(cx, |session, cx| {
            session.tell_list_losses(None, cx);
            if told.is_some() && session.notice == told {
                session.dismiss_notice(cx);
            }
        });
    }

    fn remember_notice(&mut self, cx: &App) {
        self.told_list = self.session.read(cx).notice.clone();
    }

    fn import_from(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.session.read(cx).opened;
        let request = Request::ReadFixtureList(path);
        let answer = self.session.update(cx, |session, cx| session.question(request, cx));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Answer::FixtureList { rig, skipped }) = answer.await else {
                // The session has told why.
                _ = this.update(cx, |this, cx| this.remember_notice(cx));
                return;
            };
            // The window may be closed by now, or another project open.
            _ = this.update_in(cx, |this, window, cx| {
                if this.session.read(cx).opened == opened {
                    this.add_list(&rig, skipped, window, cx);
                }
            });
        })
        .detach();
    }

    fn add_list(
        &mut self,
        rig: &Show,
        skipped: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let problem = match self.can_edit(cx) {
            false => Some(tr!("Nothing was imported, because the show is operated now.")),
            true if rig.fixtures.is_empty() && rig.groups.is_empty() => {
                Some(tr!("There are no fixtures in this list."))
            }
            true => None,
        };
        if let Some(problem) = problem {
            self.session.update(cx, |session, cx| session.tell(problem, cx));
            return self.remember_notice(cx);
        }
        let show = self.session.read(cx).ahead();
        let added = add_rig(&show, rig);
        let mut parts: Vec<_> =
            added.left_out.iter().map(|left_out| sentence(&show, rig, left_out)).collect();
        let smaller = added.smaller_groups.iter();
        parts.extend(smaller.map(|name| tr!("The group {name} has fewer fixtures.", name)));
        let lost = added.lost_groups.iter();
        parts
            .extend(lost.map(|name| tr!("The group {name} was left out with its fixtures.", name)));
        parts.extend(skipped.iter().map(|it| format!("{}.", heard(it))));

        let new = added.commands.iter().filter_map(|command| match command {
            Command::PutFixture(id, _) => Some(Row::Fixture(*id)),
            _ => None,
        });
        self.awaited = new.collect();
        // It could hide what is new.
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.list(cx);
        self.edit(translate(IMPORT).into(), added.commands, cx);
        let losses = (!parts.is_empty()).then_some(ListLosses::Imported(parts));
        self.session.update(cx, |session, cx| session.tell_list_losses(losses, cx));
    }

    pub(super) fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.forget_last(cx);
        let project = self.session.read(cx).now().project.clone();
        let folder = project.as_deref().and_then(Path::parent).unwrap_or(Path::new(""));
        let name = project.as_deref().and_then(Path::file_stem);
        let name = name.map_or(tr!("Fixtures").into(), |name| name.to_string_lossy());
        let chosen = cx.prompt_for_new_path(folder, Some(&format!("{name}.{EXTENSION}")));
        let session = self.session.clone();
        let opened = session.read(cx).opened;
        cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                Ok(Err(error)) => {
                    let text = vec![error.to_string()];
                    _ = cx.update(|window, cx| {
                        tell(tr!("The files cannot be shown"), text, window, cx)
                    });
                    return;
                }
                _ => return,
            };
            // The dialog has asked about a file with the name that it knows, and only about that.
            let whole = with_extension(path.clone());
            let is_taken = whole != path && {
                let whole = whole.clone();
                // A drive in the network can take long.
                cx.background_spawn(async move { whole.exists() }).await
            };
            if is_taken {
                let question = tr!("Replace {file}?", file = whole.display());
                const ANSWERS: &[&str] = &[text!("Replace"), text!("Cancel")];
                let answer =
                    cx.update(|window, cx| choose(question, None, (ANSWERS, 1), window, cx));
                let Ok(answer) = answer else { return };
                if answer.await != Ok(0) {
                    return;
                }
            }
            let request = Request::WriteFixtureList { path: whole, replace: true };
            let answer = session.update(cx, |session, cx| {
                // The file has the name of the project that was open.
                if session.opened != opened {
                    session.tell(
                        tr!("Nothing was exported, because another project is open now."),
                        cx,
                    );
                    return None;
                }
                Some(session.question(request, cx))
            });
            let Some(answer) = answer else { return };
            let Ok(Answer::Saved { changed, .. }) = answer.await else {
                _ = this.update(cx, |this, cx| this.remember_notice(cx));
                return;
            };
            let parts: Vec<_> = changed
                .iter()
                .map(|it| tr!("The list only has the name of the {it}.", it = heard(it)))
                .collect();
            let losses = (!parts.is_empty()).then_some(ListLosses::Exported(parts));
            session.update(cx, |session, cx| session.tell_list_losses(losses, cx));
        })
        .detach();
    }
}

/// The dialog of QLC+ only shows files with this ending.
fn with_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some_and(|it| it.eq_ignore_ascii_case(EXTENSION)) {
        return path;
    }
    let mut path = path.into_os_string();
    path.push(format!(".{EXTENSION}"));
    path.into()
}

pub(super) fn sentence(show: &Show, rig: &Show, LeftOut { fixture, reason }: &LeftOut) -> String {
    let place =
        format!("{}, {}", universe_name(show, fixture.universe), address_range(rig, fixture));
    let reason = match reason {
        LeftOutReason::Taken(by) => match show.fixtures.get(by) {
            Some(by) => tr!("{name} has these addresses", name = by.name),
            None => tr!("these addresses are in use").into(),
        },
        LeftOutReason::End => tr!("the universe ends before its last channel").into(),
        LeftOutReason::NoType => tr!("its type is missing").into(),
        LeftOutReason::Refused(error) => heard(error),
    };
    tr!("{name} ({place}) was left out: {reason}.", name = fixture.name, place, reason)
}

#[cfg(test)]
mod tests {
    use super::with_extension;

    #[test]
    fn a_list_always_has_its_ending() {
        for (chosen, saved) in [
            ("/a/Rig", "/a/Rig.qxfl"),
            ("/a/Rig 1.2", "/a/Rig 1.2.qxfl"),
            ("/a/R.QXFL", "/a/R.QXFL"),
        ] {
            assert_eq!(with_extension(chosen.into()), std::path::PathBuf::from(saved));
        }
    }
}
