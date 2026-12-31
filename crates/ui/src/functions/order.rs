//! Moves the marked entries of a list, such as the members of a collection or the steps of a
//! chaser.

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Towards {
    Start,
    End,
}

/// Moves all marked entries by one place, and returns where they are then. `None` if there are
/// none, or if one of them is at the end already: they only move together.
pub fn shift<T>(
    entries: &mut [T],
    marked: &BTreeSet<usize>,
    towards: Towards,
) -> Option<BTreeSet<usize>> {
    let (first, last) = (*marked.first()?, *marked.last()?);
    match towards {
        Towards::Start => {
            first.checked_sub(1)?;
            entries.get(last)?;
            marked.iter().for_each(|&index| entries.swap(index, index - 1));
            Some(marked.iter().map(|index| index - 1).collect())
        }
        Towards::End => {
            entries.get(last + 1)?;
            marked.iter().rev().for_each(|&index| entries.swap(index, index + 1));
            Some(marked.iter().map(|index| index + 1).collect())
        }
    }
}

/// Takes the marked entries out.
pub fn take<T>(entries: &mut Vec<T>, marked: &BTreeSet<usize>) -> Vec<T> {
    let mut index = 0..;
    entries.extract_if(.., |_| index.next().is_some_and(|index| marked.contains(&index))).collect()
}

/// Puts new entries after the last marked one, or at the end, and returns where they are.
pub fn insert<T>(entries: &mut Vec<T>, marked: &BTreeSet<usize>, new: Vec<T>) -> BTreeSet<usize> {
    let end = entries.len();
    let at = marked.last().map_or(end, |last| (last + 1).min(end));
    let places = (at..at + new.len()).collect();
    entries.splice(at..at, new);
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    type Places = &'static [usize];

    fn marked(places: &[usize]) -> BTreeSet<usize> {
        places.iter().copied().collect()
    }

    #[test]
    fn marked_entries_move_together() {
        let cases: [(Places, _, &str, Option<Places>); 7] = [
            (&[1], Towards::Start, "bacd", Some(&[0])),
            (&[1, 2], Towards::Start, "bcad", Some(&[0, 1])),
            (&[1, 2], Towards::End, "adbc", Some(&[2, 3])),
            (&[0, 2], Towards::End, "badc", Some(&[1, 3])),
            (&[0, 2], Towards::Start, "abcd", None),
            (&[1, 3], Towards::End, "abcd", None),
            (&[], Towards::End, "abcd", None),
        ];
        for (places, towards, expected, then) in cases {
            let mut entries: Vec<_> = "abcd".chars().collect();
            let places = marked(places);
            assert_eq!(shift(&mut entries, &places, towards), then.map(marked), "{places:?}");
            assert_eq!(entries.iter().collect::<String>(), expected, "{places:?} {towards:?}");
        }
    }

    #[test]
    fn new_entries_come_after_the_marked_ones() {
        let cases: [(Places, &str, Places); 3] =
            [(&[], "abcXY", &[3, 4]), (&[0], "aXYbc", &[1, 2]), (&[0, 2], "abcXY", &[3, 4])];
        for (places, expected, then) in cases {
            let mut entries: Vec<_> = "abc".chars().collect();
            let new = insert(&mut entries, &marked(places), vec!['X', 'Y']);
            assert_eq!(entries.iter().collect::<String>(), expected);
            assert_eq!(new, marked(then));
        }
    }

    #[test]
    fn only_marked_entries_are_taken() {
        let mut entries: Vec<_> = "abcd".chars().collect();
        assert_eq!(take(&mut entries, &marked(&[0, 2])), ['a', 'c']);
        assert_eq!(entries, ['b', 'd']);
    }
}
