use std::fmt;

use roxmltree::{Document, Node, ParsingOptions};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Xml(String),
    /// The file is valid XML of some other kind.
    WrongRoot {
        expected: &'static str,
        found: String,
    },
    Missing(&'static str),
    /// Elements in elements in elements, more than any program writes.
    TooDeep,
    /// What is wrong in the layout of a controller.
    Layout(String),
    /// What is wrong in the look of a fixture.
    Look(String),
    /// The file could not be opened.
    File(String),
}

/// Everything that reads or writes a file goes into elements by recursion, which needs stack.
const MAX_DEPTH: usize = 200;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xml(message) => write!(f, "not a readable XML file: {message}"),
            Self::WrongRoot { expected, found } => {
                let kind = |root: &str| match root {
                    "Workspace" => Some("a project"),
                    "FixtureList" => Some("a list of fixtures"),
                    "FixtureDefinition" => Some("the definition of a fixture"),
                    "InputProfile" => Some("an input profile"),
                    _ => None,
                };
                let expected = kind(expected).unwrap_or(expected);
                match kind(found) {
                    Some(found) => write!(f, "it is {found}, not {expected}"),
                    None => write!(f, "it is not {expected}"),
                }
            }
            Self::Missing(what) => write!(f, "{what} is missing"),
            Self::Look(problem) => write!(f, "{problem}"),
            Self::Layout(problems) => write!(f, "{problems}"),
            Self::File(error) => write!(f, "{error}"),
            Self::TooDeep => write!(f, "more than {MAX_DEPTH} elements are inside each other"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn parse<'a>(text: &'a str, root: &'static str) -> Result<Document<'a>, Error> {
    // QLC+ files start with a <!DOCTYPE> line.
    let options = ParsingOptions { allow_dtd: true, ..ParsingOptions::default() };
    let text = text.trim_start_matches('\u{feff}');
    let document = Document::parse_with_options(text, options)
        .map_err(|error| Error::Xml(error.to_string()))?;
    let found = document.root_element().tag_name().name();
    if found != root {
        return Err(Error::WrongRoot { expected: root, found: found.to_owned() });
    }
    let mut level: Vec<_> = vec![document.root_element()];
    for _ in 0..MAX_DEPTH {
        level = level.into_iter().flat_map(elements).collect();
    }
    if level.is_empty() { Ok(document) } else { Err(Error::TooDeep) }
}

pub(crate) fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

pub(crate) fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    elements(node).find(|child| child.tag_name().name() == name)
}

pub(crate) fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or("").trim()
}

pub(crate) fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name).map(text)
}

/// The name of a manufacturer, model or mode. It is not trimmed, because some end with a space and QLC+ only finds
/// a definition or a profile if the project has exactly the same name.
pub(crate) fn child_name<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name).map(|node| node.text().unwrap_or(""))
}

/// A number, or 0 when there is none. QLC+ reads its files the same way.
pub(crate) fn number(text: &str) -> u32 {
    text.trim().parse().unwrap_or(0)
}

/// Like [`number`], with decimals.
pub(crate) fn decimal(text: &str) -> f64 {
    text.trim().parse().ok().filter(|value: &f64| value.is_finite()).unwrap_or(0.0)
}

/// "1,2,3"
pub(crate) fn numbers(text: &str) -> Vec<u32> {
    if text.is_empty() { Vec::new() } else { text.split(',').map(number).collect() }
}
