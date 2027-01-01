//! The texts that the user sees, in the language that the user has chosen.
//!
//! The code has every text in English, inside [`tr!`]. The files in `texts/` have it in the other languages, with the
//! words of QLC+ where it has the same text. A text that a file does not have stays English.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::OnceLock;

#[cfg(feature = "test-support")]
pub mod check;

/// A text in the chosen language.
///
/// `tr!("Delete")` is a `&'static str`. `tr!("Delete {name}?", name)` puts a value into the text, and so does
/// `tr!("{count} fixtures", count = fixtures.len())`; these are a `String`. Where one English word has two meanings,
/// `tr!("a fader" => "Level")` tells the translations apart.
#[macro_export]
macro_rules! tr {
    ($text:literal) => {
        $crate::translate($text)
    };
    ($meaning:literal => $text:literal) => {
        $crate::text_with_meaning(concat!($meaning, " => ", $text), $text)
    };
    ($text:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {{
        // The compiler finds a name that is missing here or in the text.
        const _: () = {
            #[allow(dead_code)]
            fn check($($name: &str),+) -> String {
                format!($text)
            }
        };
        $crate::fill($text, &[$((stringify!($name), &$crate::value!($name $(= $value)?))),+])
    }};
}

/// How many of something: `count!(3, "{count} head", "{count} heads")`. More names follow as in [`tr!`].
#[macro_export]
macro_rules! count {
    ($count:expr, $one:literal, $many:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {{
        let count = $count;
        $crate::fill(
            if count == 1 { $one } else { $many },
            &[("count", &count) $(, (stringify!($name), &$crate::value!($name $(= $value)?)))*],
        )
    }};
}

/// Marks an English text that is translated where it is shown, with [`translate`]. A constant needs it.
#[macro_export]
macro_rules! text {
    ($text:literal) => {
        $text
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! value {
    ($name:ident) => {
        $name
    };
    ($name:ident = $value:expr) => {
        $value
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    /// As in the names of the files of QLC+, without the country where there is only one.
    pub code: &'static str,
    /// In the language itself, so that whoever needs it can read it.
    pub name: &'static str,
    file: &'static str,
}

macro_rules! languages {
    ($($code:literal $name:literal),+ $(,)?) => {
        [$(Language { code: $code, name: $name, file: include_str!(concat!("../texts/", $code, ".toml")) }),+]
    };
}

pub const ENGLISH: Language = Language { code: "en", name: "English", file: "" };

/// Those of QLC+ 4.14.3 and 5.4.0, by their names.
pub const OTHERS: [Language; 13] = languages![
    "ca" "Català",
    "cs" "Čeština",
    "de" "Deutsch",
    "es" "Español",
    "fr" "Français",
    "it" "Italiano",
    "nl" "Nederlands",
    "pl" "Polski",
    "pt" "Português",
    "fi" "Suomi",
    "ru" "Русский",
    "uk" "Українська",
    "ja" "日本語",
];

/// These have all texts, and a test keeps them so. The others have what QLC+ has, and English for the rest.
pub const COMPLETE: [&str; 1] = ["de"];

type Texts = BTreeMap<String, String>;

impl Language {
    /// Finds one by the name of a locale, such as `de`, `de_AT` or `pt-BR`.
    pub fn of_locale(locale: &str) -> Option<Self> {
        let code = locale.split(['_', '-', '.', '@']).next()?.to_lowercase();
        // QLC+ calls it after the country.
        let code = if code == "cz" { "cs" } else { code.as_str() };
        // What a system without a language says.
        if matches!(code, "c" | "posix") {
            return Some(ENGLISH);
        }
        [ENGLISH].into_iter().chain(OTHERS).find(|language| language.code == code)
    }

    /// That of the computer, or English.
    pub fn of_system() -> Self {
        sys_locale::get_locale().and_then(|locale| Self::of_locale(&locale)).unwrap_or(ENGLISH)
    }

    /// Whether all texts are there. What is missing is in English.
    pub fn is_complete(self) -> bool {
        self == ENGLISH || COMPLETE.contains(&self.code)
    }

    /// Its file, which is read once and only if it is needed.
    fn texts(self) -> Option<&'static Texts> {
        static READ: [OnceLock<Texts>; OTHERS.len()] = [const { OnceLock::new() }; OTHERS.len()];
        let at = OTHERS.iter().position(|language| *language == self)?;
        // A test reads all of them.
        Some(READ[at].get_or_init(|| toml::from_str(self.file).unwrap_or_default()))
    }
}

#[cfg(not(feature = "test-support"))]
static SPOKEN: std::sync::RwLock<Language> = std::sync::RwLock::new(ENGLISH);

// Tests beside each other must not change each other's language.
#[cfg(feature = "test-support")]
thread_local! {
    static SPOKEN: std::cell::Cell<Language> = const { std::cell::Cell::new(ENGLISH) };
}

/// From now on, all texts are in this language. Those that are on the screen change when they are drawn again.
pub fn speak(language: Language) {
    #[cfg(not(feature = "test-support"))]
    {
        *SPOKEN.write().unwrap_or_else(|error| error.into_inner()) = language;
    }
    #[cfg(feature = "test-support")]
    SPOKEN.set(language);
}

pub fn spoken() -> Language {
    #[cfg(not(feature = "test-support"))]
    return *SPOKEN.read().unwrap_or_else(|error| error.into_inner());
    #[cfg(feature = "test-support")]
    SPOKEN.get()
}

fn find(key: &str) -> Option<&'static str> {
    spoken().texts()?.get(key).map(String::as_str)
}

/// For a text that is marked with [`text!`]. Everything else uses [`tr!`].
pub fn translate(english: &'static str) -> &'static str {
    find(english).unwrap_or(english)
}

/// Whether a text is this one in any language. Another window, or an earlier edit, can have used another one.
pub fn means(text: &str, english: &str) -> bool {
    let all = OTHERS.iter().filter_map(|language| language.texts());
    text == english || all.filter_map(|texts| texts.get(english)).any(|it| it == text)
}

#[doc(hidden)]
pub fn text_with_meaning(key: &str, english: &'static str) -> &'static str {
    find(key).unwrap_or(english)
}

/// Translates a text that [`text!`] marked and puts values in the place of its names.
pub fn fill(english: &'static str, values: &[(&str, &dyn Display)]) -> String {
    let mut rest = translate(english);
    let mut filled = String::with_capacity(rest.len());
    // A value may look like a name itself, so nothing is replaced twice.
    while let Some((before, after)) = rest.split_once('{') {
        filled += before;
        let Some((name, after)) = after.split_once('}') else { break };
        if let Some((_, value)) = values.iter().find(|(other, _)| *other == name) {
            filled += &value.to_string();
        }
        rest = after;
    }
    filled + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_of_every_system_are_found() {
        let found = |locale| Language::of_locale(locale).map(|language| language.code);
        for (locale, code) in [
            ("de_DE", "de"),
            ("de-AT", "de"),
            ("de", "de"),
            ("cz_CZ", "cs"),
            ("cs_CZ.UTF-8", "cs"),
            ("pt-BR", "pt"),
            ("ca_ES@valencia", "ca"),
            ("C.UTF-8", "en"),
            ("en_GB", "en"),
        ] {
            assert_eq!(found(locale), Some(code), "{locale}");
        }
        assert_eq!(found("xx_XX"), None);
        assert_eq!(found(""), None);
    }

    #[test]
    fn values_stand_where_the_language_wants_them() {
        let (name, count) = ("{count}", 2);
        assert_eq!(tr!("{count} of {name}", name, count), "2 of {count}");
        assert_eq!(tr!("{count} fixtures", count = count + 1), "3 fixtures");
        assert_eq!(tr!("a test" => "Level"), "Level");
    }
}
