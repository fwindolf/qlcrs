//! What agents have changed, what they want to change and what they may do. An agent is a client that works with the
//! show like a user.

mod band;
mod changes;
mod compare;
mod item;
mod ledger;
mod locks;
mod rows;
mod settings;
#[cfg(test)]
mod tests;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::*;
use qlcrs_api::{AgentMode, AgentState};
use qlcrs_core::Part;
use qlcrs_language::{count, tr};

pub use self::band::Band;
pub use self::changes::{Opens, bindings, open};
pub use self::ledger::{Does, Ledger, Mark, waiting_count};
pub use self::locks::{folder_scope, lock_item, lock_sign, locks_moved, switch_lock};
pub use self::rows::names_of_parts;
pub use self::settings::{AgentForm, ask_about_agents, name_of_mode};
use crate::session::Session;
use crate::shared::parts::number;
use crate::theme::colours;

/// Whether there is an agent, or something that an agent left or may not do. Without, the window says nothing about
/// agents, so that nobody who works without one has to learn about them.
pub fn are_known(session: &Session) -> bool {
    let now = session.now();
    let AgentState { mode, released, tasks, waiting } = &now.agents;
    session.mirror.clients.values().any(|client| client.is_agent)
        || *mode != AgentMode::default()
        || !(released.is_empty() && tasks.is_empty() && waiting.is_empty())
        || !now.show.locks.is_empty()
}

fn words_of(mark: Mark) -> &'static str {
    match (mark.waits, mark.does) {
        (true, Does::Add) => tr!("An agent wants to add this"),
        (true, Does::Change) => tr!("An agent wants to change this"),
        (true, Does::Remove) => tr!("An agent wants to delete this"),
        (false, Does::Add) => tr!("New, by an agent"),
        (false, Does::Change) => tr!("Changed by an agent"),
        (false, Does::Remove) => tr!("Deleted by an agent"),
    }
}

/// Filled while it waits for the user.
fn mark_sign(mark: Mark, cx: &App) -> Div {
    let (colours, theme) = (colours(cx), cx.theme());
    let icon = Icon::new(match mark.does {
        Does::Add => IconName::Plus,
        Does::Change => IconName::Pencil,
        Does::Remove => IconName::Minus,
    });
    let sign = h_flex().size_4().flex_shrink_0().justify_center().rounded_full().border_1();
    match mark.waits {
        true => sign
            .border_color(theme.primary)
            .bg(theme.primary)
            .child(icon.size_2p5().text_color(theme.primary_foreground)),
        false => {
            sign.border_color(colours.edge).child(icon.size_2p5().text_color(colours.ink_muted))
        }
    }
}

/// Beside the name of something in a list.
pub fn sign_of(session: &Session, part: &Part, cx: &App) -> Option<AnyElement> {
    let mark = session.agents.mark(part)?;
    Some(with_words(mark_sign(mark, cx), words_of(mark).into()))
}

/// Beside a closed folder: how much in it waits, or otherwise is made.
pub fn sign_of_all(
    session: &Session,
    parts: impl Iterator<Item = Part>,
    cx: &App,
) -> Option<AnyElement> {
    let (count, mark) = session.agents.sum(parts)?;
    let words = match (mark.waits, mark.does) {
        (true, _) => count!(count, "{count} change waits for you", "{count} changes wait for you"),
        (false, Does::Add) => tr!("{count} new, by agents", count),
        (false, _) => tr!("{count} changed by agents", count),
    };
    let colour = if mark.waits { colours(cx).edit_ink } else { colours(cx).ink_muted };
    let count = number(count.to_string()).text_xs().text_color(colour);
    let sign = h_flex().flex_shrink_0().gap_1().child(mark_sign(mark, cx)).child(count);
    Some(with_words(sign, words.into()))
}

fn with_words(sign: Div, words: SharedString) -> AnyElement {
    let about = words.clone();
    sign.id(words.clone())
        .test_support()
        .role(Role::Image)
        .aria_label(words)
        .tooltip(move |window, cx| Tooltip::new(about.clone()).build(window, cx))
        .into_any_element()
}
