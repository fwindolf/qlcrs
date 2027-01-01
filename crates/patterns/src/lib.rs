//! Draws the patterns of RGB matrices: scripts, texts and pictures.

mod later;
mod picture;
mod text;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::PathBuf;

use image::ImageError;
use qlcrs_core::{FixtureId, MatrixPicture, MatrixText, Pattern, PatternSource, RunningScript};
use qlcrs_script::{Description, JavaScript, Scripts};

pub use qlcrs_script::{check as check_script, check_in_program as check_script_in_program};

use crate::later::{Later, Loader};
use crate::picture::Pictures;
use crate::text::{Fonts, Text};

/// Copies share everything. [`Self::default`] waits until a text or
/// picture is loaded, which can take long.
#[derive(Clone, Debug, Default)]
pub struct Patterns {
    patterns: JavaScript,
    scripts: Scripts,
    fonts: Fonts,
    pictures: Pictures,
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
    /// For a playback that cannot wait: loads texts and pictures on other threads, and shows pictures of scripts
    /// later if they take too long.
    pub fn in_background() -> Self {
        let background = Background { texts: Loader::new(), pictures: Loader::new() };
        let patterns = JavaScript::new().for_playback();
        Self { background: Some(background), patterns, ..Self::default() }
    }

    /// Runs scripts in this program, `qlcrs-script`, so that none can end the one that plays the show.
    pub fn with_script_program(self, program: PathBuf) -> Self {
        let patterns = JavaScript::in_program(program.clone());
        let patterns = if self.background.is_some() { patterns.for_playback() } else { patterns };
        Self { patterns, scripts: Scripts::in_program(program), ..self }
    }

    /// Starts the script programs for patterns now, so that no show has to wait for them.
    pub fn start_early(&self) {
        self.patterns.start_early();
    }

    pub fn in_folder(&self, folder: Option<PathBuf>) -> Self {
        Self { folder, ..self.clone() }
    }

    /// See [`JavaScript::describe`].
    pub fn describe(&self, source: &str, set: &BTreeMap<String, String>) -> Option<Description> {
        self.patterns.describe(source, set)
    }
}

impl PatternSource for Patterns {
    fn script(&mut self, source: &str) -> Option<Box<dyn Pattern>> {
        self.patterns.load(source)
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

    fn run(
        &mut self,
        source: &str,
        channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        Some(Box::new(self.scripts.start(source, channels)))
    }

    fn begin_tick(&mut self) {
        self.scripts.begin_tick();
        self.patterns.begin_tick();
    }

    fn end_tick(&mut self) {
        self.patterns.end_tick();
    }
}
