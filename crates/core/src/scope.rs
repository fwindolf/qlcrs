use serde::{Deserialize, Serialize};

use crate::{Console, Part, Show, Widget, WidgetId};

/// Some of a show, for what counts for all of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Scope {
    /// The functions in this folder and in those below it, see [`Function::folder`](crate::Function::folder).
    Folder(String),
    /// A frame with everything in it, in both consoles if it was copied. So it stays the same when the
    /// other console comes into use.
    Frame(WidgetId),
    Item(Part),
}

impl Scope {
    /// The smallest folder or frame that the part is in, or the part alone.
    pub fn around(show: &Show, part: &Part) -> Self {
        let place = match part {
            Part::Function(id) => {
                let folder = show.functions.get(id).map(|function| function.folder.clone());
                folder.filter(|folder| !folder.is_empty()).map(Self::Folder)
            }
            Part::Widget(id) => {
                let frame = show.console.get(id).and_then(|widget| widget.parent);
                // A page would be the whole console.
                let is_page = |id: &WidgetId| show.console.get(id).is_some_and(Widget::is_page);
                frame.filter(|id| !is_page(id)).map(Self::Frame)
            }
            // Nothing in there operates the show.
            Part::InSpare(_) => Some(Self::Item(Part::Spare)),
            _ => None,
        };
        place.unwrap_or_else(|| Self::Item(part.clone()))
    }

    /// Whether the part is in there now.
    pub fn contains(&self, show: &Show, part: &Part) -> bool {
        match (self, part) {
            (Self::Folder(path), Part::Function(id)) => {
                show.functions.get(id).is_some_and(|function| {
                    let rest = function.folder.strip_prefix(path.as_str());
                    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
            }
            (Self::Frame(frame), Part::Widget(id)) => is_inside(&show.console, *id, *frame),
            (Self::Frame(frame), Part::InSpare(part)) => match (&**part, &show.spare) {
                (Part::Widget(id), Some(spare)) => is_inside(&spare.widgets, *id, *frame),
                _ => false,
            },
            (Self::Item(Part::Spare), Part::InSpare(_)) => true,
            (Self::Item(Part::Fixture(fixture)), Part::Places(id)) => fixture == id,
            (Self::Item(own), part) => own == part,
            (Self::Folder(_) | Self::Frame(_), _) => false,
        }
    }
}

fn is_inside(console: &Console, id: WidgetId, frame: WidgetId) -> bool {
    std::iter::successors(Some(id), |id| console.get(id)?.parent).any(|id| id == frame)
}
