//! The texts that the user sees, in the language that the user has chosen.
//!
//! The code has every text in English, inside [`tr!`]. The files in `texts/` have it in the other languages, with the
//! words of QLC+ where it has the same text. A text that a file does not have stays English.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::OnceLock;

pub use said::SAID;

mod said;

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

pub type Texts = BTreeMap<String, String>;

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

    /// Its file, which is read once and only if it is needed. English has none.
    pub fn texts(self) -> Option<&'static Texts> {
        static READ: [OnceLock<Texts>; OTHERS.len()] = [const { OnceLock::new() }; OTHERS.len()];
        let at = OTHERS.iter().position(|language| *language == self)?;
        // A test reads all of them.
        Some(READ[at].get_or_init(|| toml::from_str(self.file).unwrap_or_default()))
    }
}

#[cfg(not(any(test, feature = "test-support")))]
static SPOKEN: std::sync::RwLock<Language> = std::sync::RwLock::new(ENGLISH);

// Tests beside each other must not change each other's language.
#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SPOKEN: std::cell::Cell<Language> = const { std::cell::Cell::new(ENGLISH) };
}

/// From now on, all texts are in this language. Those that are on the screen change when they are drawn again.
pub fn speak(language: Language) {
    #[cfg(not(any(test, feature = "test-support")))]
    {
        *SPOKEN.write().unwrap_or_else(|error| error.into_inner()) = language;
    }
    #[cfg(any(test, feature = "test-support"))]
    SPOKEN.set(language);
}

pub fn spoken() -> Language {
    #[cfg(not(any(test, feature = "test-support")))]
    return *SPOKEN.read().unwrap_or_else(|error| error.into_inner());
    #[cfg(any(test, feature = "test-support"))]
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

/// Translates what the engine or an adapter says, if it is in [`SAID`]. Any other text stays as it is, such as an error
/// of the system.
pub fn heard(text: &str) -> String {
    heard_as(text, SAID, DEEPEST)
}

/// The name of a device. One of its own stays as it is, also if it looks like a message.
pub fn device_name(name: &str) -> String {
    heard_as(name, &["Default device", "Device {number}"], 0)
}

/// What stands for these names is a message or a phrase itself. Anything else can be a name that the user gave.
const PHRASES: [&str; 6] = ["error", "expected", "folder", "part", "right", "what"];
/// A name can be long and look like messages inside each other without an end.
const DEEPEST: usize = 4;

fn heard_as(text: &str, templates: &[&'static str], deepest: usize) -> String {
    if spoken() == ENGLISH {
        return text.into();
    }
    let fitting = templates.iter().filter_map(|template| Some((*template, parts(text, template)?)));
    // The one that explains most of the text.
    let best =
        fitting.min_by_key(|(_, parts)| parts.iter().map(|(_, part)| part.len()).sum::<usize>());
    let Some((template, parts)) = best else { return text.into() };
    let inside = |name, part: &str| match deepest > 0 && PHRASES.contains(&name) {
        true => heard_as(part, templates, deepest - 1),
        false => part.into(),
    };
    let parts: Vec<_> = parts.into_iter().map(|(name, part)| (name, inside(name, part))).collect();
    let values: Vec<_> = parts.iter().map(|(name, part)| (*name, part as &dyn Display)).collect();
    fill(template, &values)
}

/// What stands for each name of the template, if the text was made from it.
fn parts<'a>(text: &'a str, template: &'static str) -> Option<Vec<(&'static str, &'a str)>> {
    let (start, mut names) = template.split_once('{').unwrap_or((template, ""));
    let mut rest = text.strip_prefix(start)?;
    let mut parts = vec![];
    while let Some((name, after)) = names.split_once('}') {
        let (between, more) = after.split_once('{').unwrap_or((after, ""));
        // The last one reaches to the end.
        let (part, behind) = match more.is_empty() {
            true => (rest.strip_suffix(between)?, ""),
            false => rest.split_once(between)?,
        };
        if part.is_empty() {
            return None;
        }
        parts.push((name, part));
        (rest, names) = (behind, more);
    }
    rest.is_empty().then_some(parts)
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

    #[test]
    fn a_text_of_somebody_else_is_taken_apart() {
        let all = &["Delete", "Delete {name}?", "{name}: {error}"];
        assert_eq!(heard_as("Delete x?", all, 1), "Delete x?");
        assert_eq!(parts("a: b: c", all[2]), Some(vec![("name", "a"), ("error", "b: c")]));
        assert_eq!(parts("Delete", all[0]), Some(vec![]));
        assert_eq!(parts("Delete it", all[0]), None);
        assert_eq!(parts("Delete ?", all[1]), None);
        speak(Language::of_locale("de").unwrap());
        assert_eq!(heard_as("Delete: Delete", all, 1), format!("Delete: {}", tr!("Delete")));
        assert_eq!(heard_as("nothing of it", all, 1), "nothing of it");
        let said = "Somebody else has changed function 7 in the meantime.";
        assert_eq!(heard(said), "Jemand anders hat inzwischen Funktion 7 geändert.");
        assert_eq!(device_name("Device 3"), "Gerät 3");
        assert_eq!(device_name("Line 1: Front"), "Line 1: Front");
        // It ends, and soon.
        let long = "a: ".repeat(100_000);
        assert_eq!(heard(&long), long);
    }
}
