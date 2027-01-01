//! What the user should know, along the bottom edge of the window on every page.

use std::collections::BTreeSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::Snapshot;
use qlcrs_core::{FunctionId, LiveAction};
use qlcrs_language::{count, heard, tr};

use super::App;
use crate::session::{ListLosses, Losses, Status};
use crate::theme::colours;

/// So many parts are told without opening a list.
const FEW: usize = 3;

/// A notice whose list can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Listed {
    Losses,
    Forgotten,
    Fixtures,
    Silent,
}

/// Something that does not play or hear as it should, and why. Without a function it is the audio
/// input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Silent {
    function: Option<FunctionId>,
    problem: String,
}

pub(super) fn silent(now: &Snapshot) -> Vec<Silent> {
    let devices = &now.devices;
    let programs =
        devices.script_problems.iter().flat_map(|(id, all)| all.values().map(move |it| (id, it)));
    let functions = devices.sound_problems.iter().chain(&devices.matrix_problems);
    let functions = functions.chain(&devices.script_mistakes).chain(programs);
    let functions = functions.map(|(id, problem)| (Some(*id), problem));
    let input = devices.input_problem.iter().map(|problem| (None, problem));
    let all = functions.chain(input);
    all.map(|(function, problem)| Silent { function, problem: problem.clone() }).collect()
}

fn described(Silent { function, problem }: &Silent, now: &Snapshot) -> String {
    let name = match function {
        Some(id) => now.show.functions.get(id).map_or("", |function| &function.name),
        None => tr!("Audio input"),
    };
    format!("{name}: {}", heard(problem))
}

/// For several problems at once.
fn summary(silent: &[Silent]) -> String {
    let functions: BTreeSet<_> = silent.iter().filter_map(|it| it.function).collect();
    let input = silent.iter().any(|it| it.function.is_none());
    match (functions.len(), input) {
        (1, true) => tr!("A function and the audio input do not work as they should.").into(),
        (1, false) => tr!("A function does not play as it should.").into(),
        (count, true) => {
            tr!("{count} functions and the audio input do not work as they should.", count)
        }
        (count, false) => tr!("{count} functions do not play as they should.", count),
    }
}

fn line(is_failure: bool, text: impl IntoElement, cx: &gpui_kit::App) -> Div {
    let colours = colours(cx);
    let (back, sign) = match is_failure {
        true => (colours.danger_soft, colours.danger_ink),
        false => (colours.raised, colours.ink),
    };
    h_flex()
        .border_t_1()
        .border_color(colours.line)
        .px_4()
        .py_2()
        .gap_3()
        .text_sm()
        .bg(back)
        .child(Icon::new(IconName::TriangleAlert).small().text_color(sign))
        .child(div().flex_1().min_w_0().child(text))
}

fn close(id: &'static str) -> Button {
    Button::new(id).small().ghost().icon(IconName::X).tooltip(tr!("Close"))
}

impl App {
    /// Forgets that the user closed the notice about a problem that is solved, so that it is told
    /// when it is there again.
    pub(super) fn follow_silent(&mut self, cx: &mut Context<Self>) {
        let now = silent(self.session.read(cx).now());
        self.known_silent.retain(|known| now.contains(known));
        if now.len() < 2 && self.open_list == Some(Listed::Silent) {
            self.open_list = None;
        }
    }

    pub(super) fn notices(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The page stays usable beside an open list.
        let highest = window.viewport_size().height / 5.0;
        let session = self.session.read(cx);
        let lost = match &session.status {
            Status::Lost(reason) => Some(line(true, reason.clone(), cx)),
            _ => None,
        };
        let (notice, is_not_saved) = (session.notice.clone(), session.tells_not_saved());
        // Who uses a kiosk can do nothing about it.
        let losses = session.losses.clone().filter(|_| !session.is_kiosk());
        let forgotten = if session.is_kiosk() { Vec::new() } else { session.forgotten.clone() };
        let silent = silent(session.now());
        // Without an engine nothing plays at all, which is said already.
        // The main window says it for all.
        let is_told_here = lost.is_none() && self.main.is_none();
        let is_news = is_told_here && silent.iter().any(|it| !self.known_silent.contains(it));
        let parts: Vec<_> = silent.iter().map(|it| described(it, session.now())).collect();
        let silent = is_news.then(|| {
            let close = close("dismiss-silent").on_click(cx.listener(|this, _, _, cx| {
                this.known_silent = self::silent(this.session.read(cx).now());
                this.close_list(Listed::Silent, cx);
            }));
            match parts.as_slice() {
                [only] => line(true, only.clone(), cx).child(close).into_any_element(),
                _ => {
                    let text = (true, summary(&silent));
                    let list = (Listed::Silent, parts.as_slice(), highest);
                    self.with_list(list, text, close, cx).into_any_element()
                }
            }
        });
        let save_as = is_not_saved.then(|| {
            let button = Button::new("save-elsewhere").small().label(tr!("Save as…"));
            button.on_click(cx.listener(|this, _, _, cx| this.save(true, cx)))
        });
        let notice = notice.map(|notice| {
            line(false, notice, cx).children(save_as).child(close("dismiss-notice").on_click(
                cx.listener(|this, _, _, cx| {
                    this.session.update(cx, |session, cx| session.dismiss_notice(cx));
                }),
            ))
        });
        let losses = losses.map(|losses| {
            let parts = count!(losses.parts().len(), "{count} part", "{count} parts");
            let text = match losses {
                // Not supported yet, wrong in the file, or only replaced.
                Losses::Opened(_) => tr!("Missing or different in this project: {parts}.", parts),
                Losses::Saved(_) => {
                    tr!("QLC+ will read {parts} of the saved project differently.", parts)
                }
            };
            let close = close("dismiss-losses").on_click(cx.listener(|this, _, _, cx| {
                this.session.update(cx, |session, cx| session.dismiss_losses(cx));
                this.close_list(Listed::Losses, cx);
            }));
            let list = (Listed::Losses, losses.parts(), highest);
            self.with_list(list, (false, text), close, cx).into_any_element()
        });
        let forgotten = (!forgotten.is_empty()).then(|| {
            let parts = count!(forgotten.len(), "{count} part", "{count} parts");
            let project = self.session.read(cx).now().project.as_deref();
            let file = project.and_then(|path| path.file_name()).unwrap_or_default();
            // What the engine writes beside each project.
            let file = format!("{}.qlcrs", file.to_string_lossy());
            let text = tr!(
                "When QLC+ saves this project, it loses {parts}. {file} keeps them, as long as it stays beside the project.",
                parts,
                file
            );
            let close = close("dismiss-forgotten").on_click(cx.listener(|this, _, _, cx| {
                this.session.update(cx, |session, cx| session.dismiss_forgotten(cx));
                this.close_list(Listed::Forgotten, cx);
            }));
            let list = (Listed::Forgotten, forgotten.as_slice(), highest);
            self.with_list(list, (false, text), close, cx).into_any_element()
        });
        let list = self.session.read(cx).list_losses.clone().map(|losses| {
            let close = close("dismiss-list").on_click(cx.listener(|this, _, _, cx| {
                this.session.update(cx, |session, cx| session.tell_list_losses(None, cx));
                this.close_list(Listed::Fixtures, cx);
            }));
            let (ListLosses::Imported(parts) | ListLosses::Exported(parts)) = &losses;
            if parts.len() <= FEW {
                let sentences = v_flex().children(parts.clone());
                return line(false, sentences, cx).child(close).into_any_element();
            }
            let count = parts.len();
            let text = match losses {
                ListLosses::Imported(_) => {
                    tr!("Left out or different after the import: {count} parts.", count)
                }
                ListLosses::Exported(_) => {
                    tr!("QLC+ will read {count} parts of the exported list differently.", count)
                }
            };
            let list = (Listed::Fixtures, parts.as_slice(), highest);
            self.with_list(list, (false, text), close, cx).into_any_element()
        });
        let is_dark = self.session.read(cx).now().live.blackout;
        let blackout = is_dark.then(|| {
            let end = Button::new("end-blackout")
                .small()
                .label(tr!("Turn off"))
                .on_click(cx.listener(|this, _, _, cx| this.act(LiveAction::Blackout(false), cx)));
            line(false, tr!("Blackout is on."), cx).child(end)
        });
        let all = v_flex().flex_shrink_0().children(blackout).children(lost).children(silent);
        all.children(notice).children(losses).children(forgotten).children(list)
    }

    fn close_list(&mut self, list: Listed, cx: &mut Context<Self>) {
        if self.open_list == Some(list) {
            self.open_list = None;
        }
        cx.notify();
    }

    fn with_list(
        &self,
        (list, parts, highest): (Listed, &[String], Pixels),
        (is_failure, text): (bool, String),
        close: Button,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (button, details) = match list {
            Listed::Losses => ("details", "notice-details"),
            Listed::Forgotten => ("forgotten-details", "forgotten-list"),
            Listed::Fixtures => ("list-details", "fixture-list-details"),
            Listed::Silent => ("silent-details", "silent-list"),
        };
        // A few parts are told at once, but not several problems.
        let is_short = parts.len() <= FEW && matches!(list, Listed::Losses | Listed::Forgotten);
        let is_open = is_short || self.open_list == Some(list);
        let show = Button::new(button)
            .small()
            .ghost()
            .label(if is_open { tr!("Hide") } else { tr!("a button" => "Show") })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_list = if is_open { None } else { Some(list) };
                cx.notify();
            }));
        let parts = is_open.then(|| {
            v_flex()
                .id(details)
                .test_support()
                .max_h(highest)
                .overflow_y_scroll()
                .px_4()
                .py_2()
                .gap_1()
                .text_xs()
                .text_color(colours(cx).ink_muted)
                .children(parts.to_vec())
        });
        let show = (!is_short).then_some(show);
        v_flex().child(line(is_failure, text, cx).children(show).child(close)).children(parts)
    }
}
