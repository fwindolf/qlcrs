use std::fmt::{self, Write};

use std::collections::HashMap;

use qlcrs_core::{
    ChannelsGroupId, CueStackId, FixtureId, FunctionId, GroupId, PaletteId, WidgetId,
};
use roxmltree::{Node, NodeId};

/// What an element of the original file is in the show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Universe(u16),
    Fixture(FixtureId),
    Group(GroupId),
    ChannelsGroup(ChannelsGroupId),
    CueStack(CueStackId),
    Palette(PaletteId),
    Function(FunctionId),
    Widget(WidgetId),
    /// With the head and the copy.
    Place(FixtureId, u16, u16),
}

pub(crate) type Parts = HashMap<NodeId, Part>;

use crate::xml::elements;

/// A part of an XML file that can be changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<Element>,
    pub part: Option<Part>,
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// Copies everything but comments and the spaces between elements.
    pub fn read(node: Node, parts: &Parts) -> Self {
        let mut element = Self::new(node.tag_name().name());
        element.part = parts.get(&node.id()).copied();
        let attributes = node.attributes();
        element.attributes =
            attributes.map(|a| (a.name().to_owned(), a.value().to_owned())).collect();
        element.children = elements(node).map(|child| Self::read(child, parts)).collect();
        let text: String =
            node.children().filter_map(|n| n.text().filter(|_| n.is_text())).collect();
        if element.children.is_empty() || !text.trim().is_empty() {
            element.text = text;
        }
        element
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, name: &str, value: impl ToString) {
        let value = value.to_string();
        match self.attributes.iter_mut().find(|(known, _)| known == name) {
            Some((_, old)) => *old = value,
            None => self.attributes.push((name.into(), value)),
        }
    }

    pub fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.set(name, value);
        self
    }

    pub fn containing(mut self, text: impl ToString) -> Self {
        self.text = text.to_string();
        self
    }

    /// Adds an element that holds only a text.
    pub fn field(&mut self, name: &str, text: impl ToString) {
        self.children.push(Self::new(name).containing(text));
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The first child of that name. If there is none, adds one where `order` says.
    pub fn child_or_new(&mut self, name: &str, order: &[&str]) -> &mut Element {
        let at = self.children.iter().position(|child| child.name == name).unwrap_or_else(|| {
            let at = self.place_for(name, order);
            self.children.insert(at, Self::new(name));
            at
        });
        &mut self.children[at]
    }

    /// Where to put a new child so that it comes after its like, and after what `order` has first.
    pub fn place_for(&self, name: &str, order: &[&str]) -> usize {
        let rank = |name: &str| order.iter().position(|known| *known == name);
        let before = |child: &Element| {
            child.name == name || rank(&child.name).is_some_and(|other| Some(other) < rank(name))
        };
        self.children.iter().rposition(before).map_or(0, |at| at + 1)
    }

    /// The whole file, formatted like QLC+ does it.
    pub fn to_file(&self) -> String {
        let mut file =
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE {}>\n", self.name);
        self.write(&mut file, 0).expect("a String takes everything");
        file
    }

    fn write(&self, file: &mut String, depth: usize) -> fmt::Result {
        write!(file, "{:depth$}<{}", "", self.name)?;
        for (name, value) in &self.attributes {
            write!(file, " {name}=\"")?;
            escape(file, value, true);
            file.push('"');
        }
        if self.children.is_empty() && self.text.is_empty() {
            return writeln!(file, "/>");
        }
        file.push('>');
        escape(file, &self.text, false);
        if !self.children.is_empty() {
            file.push('\n');
            for child in &self.children {
                child.write(file, depth + 1)?;
            }
            write!(file, "{:depth$}", "")?;
        }
        writeln!(file, "</{}>", self.name)
    }
}

fn escape(file: &mut String, text: &str, in_attribute: bool) {
    for letter in text.chars() {
        match letter {
            '&' => file.push_str("&amp;"),
            '<' => file.push_str("&lt;"),
            '>' => file.push_str("&gt;"),
            '"' => file.push_str("&quot;"),
            '\r' => file.push_str("&#13;"),
            // Readers turn these into spaces in attributes.
            '\n' if in_attribute => file.push_str("&#10;"),
            '\t' if in_attribute => file.push_str("&#9;"),
            '\n' | '\t' => file.push(letter),
            // XML has no way to write these.
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            _ => file.push(letter),
        }
    }
}
