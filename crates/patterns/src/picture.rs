use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageError, ImageReader, Limits, RgbaImage};
use qlcrs_core::{MatrixPicture, Pattern, PictureMotion, Pixels};

/// Far more than a grid of lamps can show.
const MOST_PIXELS: u32 = 8192;
const MOST_BYTES: u64 = 256 * 1024 * 1024;

/// The files that matrices show right now, so that an edit of a matrix does not read its file again.
#[derive(Clone, Debug, Default)]
pub struct Pictures(Arc<Mutex<BTreeMap<PathBuf, Weak<Frames>>>>);

impl Pictures {
    /// `None` if the file has to be read first.
    pub fn known(&self, path: &Path, picture: &MatrixPicture) -> Option<Picture> {
        // Nothing in there is left half done by a panic.
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Some(Picture::new(known.get(path)?.upgrade()?, picture))
    }

    pub fn read(&self, path: &Path, picture: &MatrixPicture) -> Result<Picture, ImageError> {
        // Another matrix may have read it meanwhile.
        if let Some(known) = self.known(path, picture) {
            return Ok(known);
        }
        let frames = Arc::new(Frames::read(path)?);
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|_, frames| frames.strong_count() > 0);
        known.insert(path.into(), Arc::downgrade(&frames));
        Ok(Picture::new(frames, picture))
    }
}

/// What is in a file.
#[derive(Debug)]
struct Frames {
    /// At least one, and none is empty.
    pictures: Vec<RgbaImage>,
    /// An animation stops at its last picture.
    plays_once: bool,
}

#[derive(Debug)]
pub struct Picture {
    frames: Arc<Frames>,
    /// How many pictures of the animation were shown since it started.
    shown: usize,
    motion: PictureMotion,
    shift: (i32, i32),
}

impl Frames {
    fn read(path: &Path) -> Result<Self, ImageError> {
        // Reading a device or a pipe might never end.
        if !fs::metadata(path)?.is_file() {
            return Err(io::Error::other("it is not a file").into());
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(MOST_PIXELS);
        limits.max_image_height = Some(MOST_PIXELS);
        limits.max_alloc = Some(MOST_BYTES);

        let (mut pictures, mut plays_once) = (Vec::new(), false);
        let mut file = BufReader::new(File::open(path)?);
        // Like QLC+, which goes by the name.
        if path.extension().is_some_and(|extension| extension == "gif") {
            // The other decoder does not tell once from for ever.
            let header = gif::DecodeOptions::new().read_info(&mut file);
            plays_once = header.is_ok_and(|header| header.repeat() == gif::Repeat::Finite(0));
            file.rewind()?;
            let mut decoder = GifDecoder::new(&mut file)?;
            image::ImageDecoder::set_limits(&mut decoder, limits.clone())?;
            let mut left = MOST_BYTES;
            for frame in decoder.into_frames() {
                let frame = frame?.into_buffer();
                left = left.saturating_sub(frame.as_raw().len() as u64);
                if left == 0 {
                    let limit = image::error::LimitErrorKind::InsufficientMemory;
                    return Err(ImageError::Limits(image::error::LimitError::from_kind(limit)));
                }
                pictures.push(frame);
            }
            file.rewind()?;
        }
        if pictures.len() < 2 {
            let mut reader = ImageReader::new(file).with_guessed_format()?;
            reader.limits(limits);
            pictures = vec![reader.decode()?.into_rgba8()];
        }
        Ok(Self { pictures, plays_once })
    }
}

impl Picture {
    fn new(frames: Arc<Frames>, picture: &MatrixPicture) -> Self {
        let MatrixPicture { motion, shift, .. } = *picture;
        Self { frames, shown: 0, motion, shift }
    }

    fn is_animated(&self) -> bool {
        self.frames.pictures.len() > 1
    }

    /// QLC+ starts with the second picture of an animation.
    fn next_frame(&mut self) -> &RgbaImage {
        let count = self.frames.pictures.len();
        let last = if self.frames.plays_once { count - 1 } else { usize::MAX };
        self.shown = self.shown.wrapping_add(1).min(last);
        &self.frames.pictures[self.shown % count]
    }
}

impl Pattern for Picture {
    fn colour_count(&mut self) -> usize {
        0
    }

    fn set_colours(&mut self, _colours: &[u32]) {}

    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }

    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }

    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }

    fn step_count(&mut self, width: u32, _height: u32) -> i32 {
        let picture = &self.frames.pictures[0];
        let steps = match self.motion {
            PictureMotion::Still => 1,
            // QLC+ counts the steps before it has the first picture of an animation.
            PictureMotion::Horizontal | PictureMotion::Vertical if self.is_animated() => 0,
            PictureMotion::Pages if self.is_animated() => 1,
            PictureMotion::Horizontal => picture.width(),
            PictureMotion::Vertical => picture.height(),
            PictureMotion::Pages => (picture.width() / width.max(1)).max(1),
        };
        steps as i32
    }

    fn draw(&mut self, width: u32, height: u32, _colour: u32, step: i32) -> Option<Pixels> {
        let (mut right, mut down) = (i64::from(self.shift.0), i64::from(self.shift.1));
        let is_animated = self.is_animated();
        match self.motion {
            PictureMotion::Still => {}
            PictureMotion::Horizontal => right += i64::from(step),
            PictureMotion::Vertical => down += i64::from(step),
            PictureMotion::Pages => right += i64::from(step) * i64::from(width),
        }
        let picture = if is_animated { self.next_frame() } else { &self.frames.pictures[0] };
        // Animations are as large as the grid, others keep their size and repeat.
        let place = |at: u32, shift: i64, grid: u32, size: u32| {
            let at = i64::from(at) + shift;
            // It repeats to the right and down. On the other sides, QLC+ leaves it dark.
            if is_animated {
                let at = u64::try_from(at % i64::from(grid)).ok()?;
                Some((((2 * at + 1) * u64::from(size) - 1) / (2 * u64::from(grid))) as u32)
            } else {
                u32::try_from(at % i64::from(size)).ok()
            }
        };
        let pixel = |x, y| {
            let x = place(x, right, width, picture.width());
            let y = place(y, down, height, picture.height());
            let (Some(x), Some(y)) = (x, y) else { return 0 };
            let [red, green, blue, opacity] = picture.get_pixel(x, y).0;
            if opacity == 0 { 0 } else { u32::from_be_bytes([0xff, red, green, blue]) }
        };
        Some((0..height).map(|y| (0..width).map(|x| pixel(x, y)).collect()).collect())
    }

    fn rewind(&mut self) {
        self.shown = 0;
    }
}
