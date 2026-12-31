//! The patterns that come with QLC+. A matrix can only use one once its script is in the show.

use std::sync::Arc;

use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, Request};

use crate::session::Session;

/// The names of all patterns, sorted. `None` if the engine is gone.
pub fn names<V: 'static>(
    session: &Entity<Session>,
    cx: &mut Context<V>,
) -> impl Future<Output = Option<Vec<String>>> + use<V> {
    let answer = session.update(cx, |session, cx| session.question(Request::Library, cx));
    async move {
        match answer.await {
            Ok(Answer::Library(library)) => Some(library.scripts.clone()),
            _ => None,
        }
    }
}

/// The script of a pattern. `None` if there is none, which the user was told.
pub fn script<C: AppContext>(
    session: &Entity<Session>,
    name: &str,
    cx: &mut C,
) -> impl Future<Output = Option<Arc<str>>> + use<C> {
    let request = Request::LibraryItem(LibraryKey::Script(name.to_owned()));
    let answer = session.update(cx, |session, cx| session.question(request, cx));
    async move {
        match answer.await {
            Ok(Answer::LibraryItem(LibraryItem::Script(script))) => Some(script),
            _ => None,
        }
    }
}
