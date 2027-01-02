//! Which language the window speaks. QLC+ 4 takes that of the computer or of the command line, and QLC+ 5 has a list
//! in its settings.

use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{Root, set_locale};
use gpui_kit::*;
use qlcrs_language::{ENGLISH, Language, OTHERS, speak, spoken, tr};

use super::App;
use crate::settings::{change, settings};
use crate::shared::dialog::ask;

/// Speaks what the command line asks for, or what the user has chosen before, or what the computer speaks.
pub fn start_speaking(asked: Option<Language>, cx: &gpui_kit::App) {
    let chosen = settings(cx).language.as_deref().and_then(Language::of_locale);
    set(asked.or(chosen).unwrap_or_else(Language::of_system));
}

fn set(language: Language) {
    speak(language);
    // Menus of text fields, for example. It has not all of the languages.
    set_locale(if language.code == "pt" { "pt-BR" } else { language.code });
}

pub(super) struct LanguageForm {
    /// Nothing is the language of the computer.
    chosen: Option<Language>,
}

fn all() -> impl Iterator<Item = Option<Language>> {
    [None, Some(ENGLISH)].into_iter().chain(OTHERS.map(Some))
}

impl LanguageForm {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self { chosen: settings(cx).language.as_deref().and_then(Language::of_locale) }
    }
}

impl Render for LanguageForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = |language: Option<Language>| match language {
            Some(language) if language.is_complete() => language.name.into(),
            Some(language) => tr!("{language} (partly)", language = language.name),
            None => tr!("Like the computer ({language})", language = Language::of_system().name),
        };
        let lines = all().map(|language| {
            let code = language.map_or("system", |language| language.code);
            Radio::new(SharedString::from(format!("language-{code}"))).label(name(language))
        });
        RadioGroup::vertical("languages")
            .children(lines)
            .selected_index(all().position(|language| language == self.chosen))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.chosen = all().nth(*index).flatten();
                cx.notify();
            }))
    }
}

/// Whoever ended up in a language that they cannot read still finds it.
pub(super) fn menu_name() -> String {
    let name = tr!("Language…");
    match name == "Language…" {
        true => name.into(),
        false => format!("{name} (Language)"),
    }
}

impl App {
    pub(super) fn ask_for_language(&self, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(LanguageForm::new);
        let (asked, app) = (form.clone(), cx.entity());
        ask(tr!("Language"), form, tr!("OK"), px(360.0), window, cx, move |window, cx| {
            app.update(cx, |app, cx| app.take_language(&asked, window, cx));
            true
        });
    }

    pub(super) fn take_language(
        &mut self,
        form: &Entity<LanguageForm>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = form.read(cx).chosen;
        change(cx, |settings| {
            settings.language = chosen.map(|language| language.code.into());
        });
        let language = chosen.unwrap_or_else(Language::of_system);
        if language != spoken() {
            set(language);
            self.draw_anew(window, cx);
        }
    }

    /// Lists and fields keep the texts that they were made with, so all of them are made again.
    fn draw_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.let_go(cx);
        let places = self.places(cx);
        let had_monitor = self.monitor.is_some_and(|it| it.update(cx, |_, _, _| ()).is_ok());
        let had_changes = self.changes.is_some_and(|it| it.update(cx, |_, _, _| ()).is_ok());
        self.close_monitor(cx);
        self.close_changes(cx);
        self.close_detached(cx);
        let (session, page, selected) = (self.session.clone(), self.page, self.selected(cx));
        let chapter = self.settings.as_ref().map(|settings| settings.read(cx).chapter());
        let (is_new, known_silent) = (self.is_new, self.known_silent.clone());
        window.defer(cx, move |window, cx| {
            window.replace_root(cx, |window, cx| {
                let app = cx.new(|cx| {
                    let mut app = Self::new(session, window, cx);
                    (app.is_new, app.known_silent) = (is_new, known_silent);
                    app.show_page(page, window, cx);
                    app.bring(selected, window, cx);
                    if let Some(chapter) = chapter {
                        app.show_settings(chapter, window, cx);
                    }
                    for (page, bounds) in places {
                        app.detach(page, bounds, window, cx);
                    }
                    if had_monitor {
                        app.open_monitor(cx);
                    }
                    if had_changes {
                        app.open_changes(cx);
                    }
                    app
                });
                Root::new(app, window, cx)
            });
        });
    }
}
