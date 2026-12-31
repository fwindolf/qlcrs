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
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Xml(message) => write!(f, "not a readable XML file: {message}"),
            Self::WrongRoot { expected, found } => {
                write!(f, "expected a <{expected}> file, found <{found}>")
            }
            Self::Missing(what) => write!(f, "{what} is missing"),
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
    Ok(document)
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

/// A number, or 0 when there is none. QLC+ reads its files the same way.
pub(crate) fn number(text: &str) -> u32 {
    text.trim().parse().unwrap_or(0)
}

/// "1,2,3"
pub(crate) fn numbers(text: &str) -> Vec<u32> {
    if text.is_empty() { Vec::new() } else { text.split(',').map(number).collect() }
}
