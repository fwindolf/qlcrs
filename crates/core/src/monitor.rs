use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::FunctionId;

/// How the values of the channels and the plan of the stage are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    /// The plan of the stage instead of the values.
    pub shows_stage: bool,
    /// The names of the fixtures on the plan.
    pub shows_names: bool,
    /// The first channel of each fixture is 1. Otherwise channels have their DMX address.
    pub counts_in_fixture: bool,
    pub is_in_percent: bool,
    /// Of the values, in the notation of Qt, such as `Arial,12,-1,5,50,0,0,0,0,0`.
    pub font: Option<String>,
    pub backdrop: Backdrop,
}

/// The picture behind the plan of the stage.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backdrop {
    #[default]
    None,
    /// The path of the picture.
    Picture(String),
    /// Nothing until the first of these functions starts, and then the picture of the one that
    /// started last. It stays when the function ends. Only QLC+ 4 shows them.
    OfFunctions(BTreeMap<FunctionId, String>),
}

impl Monitor {
    /// Without what a file has no place for.
    pub(crate) fn tidy(mut self) -> Self {
        self.font = self.font.filter(|font| !font.is_empty());
        if let Backdrop::OfFunctions(pictures) = &mut self.backdrop {
            pictures.retain(|_, picture| !picture.is_empty());
        }
        let is_empty = match &self.backdrop {
            Backdrop::None => true,
            Backdrop::Picture(picture) => picture.is_empty(),
            Backdrop::OfFunctions(pictures) => pictures.is_empty(),
        };
        if is_empty {
            self.backdrop = Backdrop::None;
        }
        self
    }

    /// The functions that have a picture.
    pub(crate) fn functions(&self) -> impl Iterator<Item = FunctionId> {
        let pictures = match &self.backdrop {
            Backdrop::OfFunctions(pictures) => Some(pictures),
            _ => None,
        };
        pictures.into_iter().flat_map(|pictures| pictures.keys().copied())
    }

    pub(crate) fn remove_function(&mut self, id: FunctionId) {
        if let Backdrop::OfFunctions(pictures) = &mut self.backdrop {
            pictures.remove(&id);
        }
        *self = std::mem::take(self).tidy();
    }
}
