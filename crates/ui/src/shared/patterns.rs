//! The patterns that come with QLC+. A matrix can only use one once its script is in the show.

use std::collections::BTreeSet;
use std::sync::Arc;

use gpui_kit::*;
use qlcrs_api::{Answer, LibraryItem, LibraryKey, Request};
use qlcrs_core::{MatrixPicture, MatrixText, PatternRef, Show};
use qlcrs_language::tr;
use qlcrs_patterns::Patterns;

use super::choice::Choice;
use crate::launch::script_program;
use crate::session::Session;

/// Draws patterns in this program. Their scripts run in one of their own.
pub fn drawing() -> Patterns {
    match script_program() {
        Some(program) => Patterns::default().with_script_program(program),
        None => Patterns::default(),
    }
}

/// The name that QLC+ has for a pattern. Those of scripts are the same in every language.
pub fn name_of(pattern: &PatternRef) -> &str {
    match pattern {
        PatternRef::Plain => tr!("Plain Color"),
        PatternRef::Text(_) => tr!("Text"),
        PatternRef::Picture(_) => tr!("Image"),
        PatternRef::Sound => tr!("Audio Spectrum"),
        PatternRef::Script(name) => name,
    }
}

/// The entry of [`all`] that a pattern belongs to.
pub fn entry(pattern: &PatternRef) -> PatternRef {
    match pattern {
        PatternRef::Text(_) => PatternRef::Text(MatrixText::default()),
        PatternRef::Picture(_) => PatternRef::Picture(MatrixPicture::default()),
        PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => pattern.clone(),
    }
}

/// All patterns to choose from: those of the program, then the scripts of the show and of the library.
pub fn all(show: &Show, library: Option<&Vec<String>>) -> Vec<Choice<PatternRef>> {
    let own = [
        PatternRef::Plain,
        PatternRef::Text(MatrixText::default()),
        PatternRef::Picture(MatrixPicture::default()),
        PatternRef::Sound,
    ];
    let scripts: BTreeSet<_> = show.scripts.keys().chain(library.into_iter().flatten()).collect();
    let scripts = scripts.into_iter().map(|name| PatternRef::Script(name.clone()));
    let choice = |value| Choice { title: name_of(&value).to_owned().into(), value };
    own.into_iter().chain(scripts).map(choice).collect()
}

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
