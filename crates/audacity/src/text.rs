//! Lines with start, end and text, with tabs between them.

use crate::Label;

/// `None` if it is something else.
pub fn read(content: &str) -> Option<Vec<Label>> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let lines = content.lines().filter(|line| {
        // A label with frequencies has them in a second line.
        !line.trim().is_empty() && !line.starts_with('\\')
    });
    let labels: Vec<_> = lines.map(label).collect::<Option<_>>()?;
    (!labels.is_empty()).then_some(labels)
}

fn label(line: &str) -> Option<Label> {
    let (start, rest) = line.split_once('\t').unwrap_or((line, ""));
    let start = seconds(start)?;
    // Old files only have the start.
    let (end, text) = rest.split_once('\t').unwrap_or((rest, ""));
    match seconds(end) {
        Some(end) => Label::new(start, end, text.into()),
        None => Label::new(start, start, rest.into()),
    }
}

/// Some versions write the comma of the language.
fn seconds(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(start: u32, length: u32, text: &str) -> Label {
        Label { start, length, text: text.into() }
    }

    #[test]
    fn a_line_is_a_moment_or_a_range() {
        let file = "\u{feff}1.500000\t1.500000\tVerse\r\n2,25\t4,5\tStrings\tstart\n\\\t100.0\t200.0\n\n7.0\tOld\n";
        let expected =
            [label(1500, 0, "Verse"), label(2250, 2250, "Strings\tstart"), label(7000, 0, "Old")];
        assert_eq!(read(file).unwrap(), expected);
    }

    #[test]
    fn other_texts_are_no_labels() {
        for file in ["", "\n", "Dear Sir or Madam", "1.0\t2.0\tVerse\nand more", "NaN\t1.0\tx"] {
            assert_eq!(read(file), None, "{file:?}");
        }
    }
}
