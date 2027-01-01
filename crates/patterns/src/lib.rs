//! Draws the patterns of RGB matrices: scripts, texts and pictures.

mod later;
mod picture;
mod text;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::PathBuf;

use image::ImageError;
use qlcrs_core::{MatrixPicture, MatrixText, Pattern, PatternSource, RunningScript};
use qlcrs_script::{Description, JavaScript, Patience, Running};

pub use qlcrs_script::check as check_script;

use crate::later::{Later, Loader};
use crate::picture::Pictures;
use crate::text::{Fonts, Text};

/// Copies share everything. [`Self::default`] waits until a text or
/// picture is loaded, which can take long.
#[derive(Clone, Debug, Default)]
pub struct Patterns {
    scripts: JavaScript,
    fonts: Fonts,
    pictures: Pictures,
    patience: Patience,
    background: Option<Background>,
    /// Where the project is, which is where its pictures are.
    folder: Option<PathBuf>,
}

/// A file that does not come, such as one in a lost network, only holds up other pictures.
#[derive(Clone, Debug)]
struct Background {
    texts: Loader,
    pictures: Loader,
}

impl Patterns {
    /// Loads texts and pictures on other threads, so that nobody waits for them.
    pub fn in_background() -> Self {
        let background = Background { texts: Loader::new(), pictures: Loader::new() };
        Self { background: Some(background), ..Self::default() }
    }

    pub fn in_folder(&self, folder: Option<PathBuf>) -> Self {
        Self { folder, ..self.clone() }
    }

    /// See [`JavaScript::describe`].
    pub fn describe(&self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        self.scripts.describe(source, set)
    }
}

impl PatternSource for Patterns {
    fn script(&mut self, source: &str) -> Option<Box<dyn Pattern>> {
        self.scripts.load(source)
    }

    fn text(&mut self, text: &MatrixText) -> Box<dyn Pattern> {
        let (text, fonts) = (text.clone(), self.fonts.clone());
        match &self.background {
            // The first one also looks for all fonts of the system.
            Some(background) => {
                Box::new(background.texts.load(move || Ok(Box::new(Text::new(&text, &fonts)) as _)))
            }
            None => Box::new(Text::new(&text, &fonts)),
        }
    }

    fn picture(&mut self, picture: &MatrixPicture) -> Box<dyn Pattern> {
        let file = match &self.folder {
            Some(folder) => folder.join(&picture.file),
            None => PathBuf::from(&picture.file),
        };
        if let Some(known) = self.pictures.known(&file, picture) {
            return Box::new(known);
        }
        let (pictures, picture) = (self.pictures.clone(), picture.clone());
        let load = move || {
            let read = pictures.read(&file, &picture);
            match read {
                Ok(picture) => Ok(Box::new(picture) as _),
                Err(ImageError::IoError(error)) if error.kind() == ErrorKind::NotFound => {
                    Err(format!("There is no picture {}.", file.display()))
                }
                Err(error) => {
                    Err(format!("The picture {} cannot be shown: {error}.", file.display()))
                }
            }
        };
        Box::new(match &self.background {
            Some(background) => background.pictures.load(load),
            None => Later::now(load()),
        })
    }

    fn run(&mut self, source: &str) -> Option<Box<dyn RunningScript>> {
        Some(Box::new(Running::start(source, self.patience.clone())))
    }

    fn begin_tick(&mut self) {
        self.patience.renew();
    }
}
