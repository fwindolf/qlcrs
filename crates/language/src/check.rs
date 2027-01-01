//! Finds texts in the code that nobody can translate, and those without a translation.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::{fs, io};

use crate::{Language, OTHERS, SAID};

/// What is wrong with the texts in these folders and in their translations. Empty if nothing is.
pub fn problems(folders: &[&Path]) -> io::Result<String> {
    let mut texts = BTreeMap::new();
    let mut problems = String::new();
    for text in SAID {
        texts.insert((*text).to_owned(), "crates/language/src/said.rs".to_owned());
    }
    for folder in folders {
        read(folder, &mut texts, &mut problems)?;
    }
    for language in OTHERS {
        let file = format!("crates/language/texts/{}.toml", language.code);
        let found = match toml::from_str::<BTreeMap<String, String>>(language.file) {
            Ok(found) => found,
            Err(error) => {
                _ = writeln!(problems, "{file}: {error}");
                continue;
            }
        };
        if language.is_complete() {
            let missing = texts.iter().filter(|(text, _)| !found.contains_key(*text));
            for (text, place) in missing {
                _ = writeln!(problems, "{file} lacks {text:?} = \"\" ({place})");
            }
        }
        for (text, translation) in &found {
            if !texts.contains_key(text) {
                _ = writeln!(problems, "{file} has {text:?}, which is no text any more");
            }
            if names(text) != names(translation) {
                _ = writeln!(problems, "{file}: {text:?} has other names in braces");
            }
            if text.lines().count() != translation.lines().count() {
                _ = writeln!(problems, "{file}: {text:?} has other lines in its translation");
            }
            if shortcut(text).is_none() && shortcut(translation).is_some() {
                _ = writeln!(problems, "{file}: {text:?} has a shortcut in its translation");
            }
        }
        if !is_sorted(language) {
            _ = writeln!(problems, "{file} is not in the order of the English texts");
        }
    }
    Ok(problems)
}

/// Two that add a text at the end of a file would always be in each other's way.
fn is_sorted(language: Language) -> bool {
    language.file.lines().is_sorted()
}

/// The names in braces.
fn names(text: &str) -> BTreeSet<&str> {
    let parts = text.split('{').skip(1).filter_map(|part| part.split_once('}'));
    parts.map(|(name, _)| name).collect()
}

/// The key in brackets that some translators of QLC+ wrote behind a name, such as `(D)` or `(Ctrl+D)`.
fn shortcut(text: &str) -> Option<&str> {
    let (_, inside) = text.rsplit_once('(')?;
    let (key, _) = inside.split_once(')')?;
    let is_letter = key.len() == 1 && key.starts_with(|it: char| it.is_ascii_alphabetic());
    (is_letter || key.contains('+')).then_some(key)
}

/// Adds the texts in a folder, each with the place of one of them, and what is not marked as one.
fn read(
    folder: &Path,
    texts: &mut BTreeMap<String, String>,
    problems: &mut String,
) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let is = |kind| path.extension().is_some_and(|it| it == kind);
        if path.is_dir() {
            read(&path, texts, problems)?;
        } else if is("js") || is("html") {
            let code = fs::read_to_string(&path)?;
            for text in if is("js") { said_by_script(&code) } else { written(&code) } {
                texts.entry(text).or_insert_with(|| path.display().to_string());
            }
        } else if is("rs") {
            // Git gives Windows other ends of lines.
            let code = fs::read_to_string(&path)?.replace("\r\n", "\n");
            if !path.ends_with("tests.rs") {
                for text in unmarked(&code) {
                    _ = writeln!(problems, "{}: {text:?} is not inside tr!", path.display());
                }
            }
            for text in marked(&code) {
                texts.entry(text).or_insert_with(|| path.display().to_string());
            }
        }
    }
    Ok(())
}

/// The keys of all [`tr!`](crate::tr), [`text!`](crate::text) and [`count!`](crate::count) in a file.
fn marked(code: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (name, texts) in [("tr!(", 1), ("text!(", 1), ("count!(", 2)] {
        for (at, _) in code.match_indices(name) {
            // Such as `print_text!`.
            if code[..at].ends_with(|before: char| before.is_alphanumeric() || before == '_') {
                continue;
            }
            let mut rest = &code[at + name.len()..];
            for _ in 0..texts {
                // In front of the texts is only the number, which has no quotes.
                let Some((text, after)) = rest.find('"').and_then(|at| literal(&rest[at..])) else {
                    continue;
                };
                rest = after;
                let meaning = rest.trim_start().strip_prefix("=>").map(str::trim_start);
                match meaning.and_then(literal) {
                    Some((other, after)) => {
                        rest = after;
                        found.push(format!("{text} => {other}"));
                    }
                    None => found.push(text),
                }
            }
        }
    }
    found
}

/// The texts of the web page that its script translates.
fn said_by_script(code: &str) -> Vec<String> {
    let all = code.match_indices("say(").filter_map(|(at, name)| literal(&code[at + name.len()..]));
    all.map(|(text, _)| text).collect()
}

/// The texts that stand in the web page itself. The script translates all of them.
fn written(page: &str) -> Vec<String> {
    let page = page.split_once("<body>").map_or(page, |(_, body)| body);
    let between =
        page.split('>').filter_map(|part| part.split_once('<')).map(|(text, _)| text.trim());
    let names = ["title=\"", "aria-label=\"", "placeholder=\""];
    let names = names.iter().flat_map(|name| page.split(name).skip(1));
    let all = between.chain(names.filter_map(|rest| rest.split('"').next()));
    all.filter(|text| !text.starts_with('&') && has_words(text)).map(str::to_owned).collect()
}

/// What takes a text for the user. Others do too, but these show nearly all.
const SHOW: [&str; 12] = [
    ".label(",
    ".tooltip(",
    ".aria_label(",
    ".accessibility_label(",
    ".child(",
    ".placeholder(",
    ".title(",
    ".menu(",
    ".menu_with_disabled(",
    ".submenu(",
    ".tell(",
    ".edit(",
];

/// The texts that are shown without a translation, outside the tests of a file.
fn unmarked(code: &str) -> Vec<String> {
    let code = code.split_once("#[cfg(test)]\nmod ").map_or(code, |(code, _)| code);
    let shown = SHOW.iter().flat_map(|name| code.match_indices(name));
    let shown = shown.filter_map(|(at, name)| {
        let inside = code[at + name.len()..].trim_start();
        let text = inside.strip_prefix("format!(").map_or(inside, str::trim_start);
        literal(text).map(|(text, _)| text)
    });
    shown.filter(|text| has_words(text)).collect()
}

/// Whether anything is left to translate without the names in braces.
fn has_words(text: &str) -> bool {
    let outside = text.split('{').map(|part| part.split_once('}').map_or(part, |(_, after)| after));
    let mut parts = outside.flat_map(|part| part.split(|it: char| !it.is_alphabetic()));
    parts.any(|word| word.chars().count() > 1)
}

/// Reads the string that the code begins with. Gives what follows, too.
fn literal(code: &str) -> Option<(String, &str)> {
    let mut rest = code.strip_prefix('"')?;
    let mut text = String::new();
    loop {
        let at = rest.find(['"', '\\'])?;
        text += &rest[..at];
        let is_end = rest[at..].starts_with('"');
        rest = &rest[at + 1..];
        if is_end {
            return Some((text, rest));
        }
        match rest.chars().next()? {
            // Git gives Windows both.
            '\n' | '\r' => rest = rest.trim_start(),
            'n' => {
                text.push('\n');
                rest = &rest[1..];
            }
            'u' => {
                let (code, after) = rest.strip_prefix("u{")?.split_once('}')?;
                text.extend(u32::from_str_radix(code, 16).ok().and_then(char::from_u32));
                rest = after;
            }
            other => {
                text.push(other);
                rest = &rest[other.len_utf8()..];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_found_as_the_compiler_reads_them() {
        let code = r#"
            tr!("One \
                 line"), text!("Two"), tr!("a fader" => "Level"), other_tr!("No"),
            count!(all.len(), "{count} \"head\"", "{count} heads"), tr!(
                "Delete {name}?", name = "Three"
            )
        "#;
        let expected = [
            "One line",
            "a fader => Level",
            "Delete {name}?",
            "Two",
            "{count} \"head\"",
            "{count} heads",
        ];
        assert_eq!(marked(code), expected);
    }

    #[test]
    fn texts_of_the_web_page_are_found() {
        let page = r#"<title>QLCrs</title><body><button title="Go on">Go</button> <b>&lsaquo;</b>"#;
        assert_eq!(written(page), ["Go", "Go on"]);
        assert_eq!(
            said_by_script(r#"tell(say("{name} is gone.", { name }), say(name));"#),
            ["{name} is gone."]
        );
    }

    #[test]
    fn a_unit_is_no_shortcut_that_was_added() {
        assert_eq!(shortcut("Supprimer (D)"), Some("D"));
        assert_eq!(shortcut("Smazat (CTRL+D)…"), Some("CTRL+D"));
        assert_eq!(shortcut("Fein (LSB)"), None);
        // Both the text and its translation have it.
        assert_eq!(shortcut("Leistung (W)"), shortcut("Power (W)"));
    }

    #[test]
    fn shown_texts_without_a_translation_are_found() {
        let code = r#"
            one.label("Delete").child(
                format!("{count} heads")).child(tr!("Fine")).child("x").child(format!("{name}: {now}"))
            #[cfg(test)]
mod tests { two.label("Only a test"); }
        "#;
        assert_eq!(unmarked(code), ["Delete", "{count} heads"]);
    }

    #[test]
    fn somebody_says_every_text_that_is_heard() {
        let mut said = BTreeSet::new();
        for folder in fs::read_dir("..").unwrap() {
            let folder = folder.unwrap().path().join("src");
            // The window marks its own texts.
            if folder.is_dir() && !folder.starts_with("../ui") && !folder.starts_with("../language")
            {
                said_in(&folder, &mut said).unwrap();
            }
        }
        let gone: Vec<_> =
            SAID.iter().filter(|text| !said.contains(&without_names(text))).collect();
        assert!(gone.is_empty(), "Nobody says {gone:#?}");
    }

    fn said_in(folder: &Path, said: &mut BTreeSet<String>) -> io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                said_in(&path, said)?;
            } else if path.extension().is_some_and(|it| it == "rs") {
                let code = fs::read_to_string(&path)?;
                let texts = code.match_indices('"').filter_map(|(at, _)| literal(&code[at..]));
                said.extend(texts.map(|(text, _)| without_names(&text)));
            }
        }
        Ok(())
    }

    /// The code names its parts as it likes, or not at all.
    fn without_names(text: &str) -> String {
        let mut parts = text.split('{');
        let start = parts.next().unwrap_or_default().to_owned();
        parts.fold(start, |all, part| {
            all + "{}" + part.split_once('}').map_or(part, |(_, after)| after)
        })
    }
}
