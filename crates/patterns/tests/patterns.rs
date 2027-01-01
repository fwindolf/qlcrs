use std::fs::{self, File};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Frame, Rgba, RgbaImage};
use qlcrs_core::{MatrixPicture, MatrixText, Pattern, PatternSource, PictureMotion, TextMotion};
use qlcrs_patterns::Patterns;

const WHITE: u32 = 0xff_ffff;

/// A folder of its own for each test, which goes away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("qlcrs-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn picture(&self, picture: &MatrixPicture) -> Box<dyn Pattern> {
        Patterns::default().in_folder(Some(self.0.clone())).picture(picture)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // The system cleans up what is left.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rows(pattern: &mut dyn Pattern, [width, height]: [u32; 2], step: i32) -> Vec<Vec<u32>> {
    let rows = pattern.draw(width, height, WHITE, step).unwrap();
    rows.iter().map(|row| row.iter().map(|pixel| pixel & WHITE).collect()).collect()
}

/// QLC+ 4.14.3 draws the same.
#[test]
fn a_picture_moves_with_the_steps() {
    let folder = Folder::new("moves");
    let picture = RgbaImage::from_fn(7, 3, |x, y| Rgba([x as u8 * 16, y as u8 * 16, 1, 255]));
    picture.save(folder.0.join("ramp.png")).unwrap();
    let at = |x: u32, y: u32| ((x % 7) * 16) << 16 | ((y % 3) * 16) << 8 | 1;
    let cases = [
        (PictureMotion::Still, (1, 0), 1, 0, [1, 0]),
        (PictureMotion::Horizontal, (0, 0), 7, 5, [5, 0]),
        (PictureMotion::Vertical, (1, 0), 3, 2, [1, 2]),
        (PictureMotion::Pages, (0, 0), 2, 1, [3, 0]),
    ];
    for (motion, shift, steps, step, [x, y]) in cases {
        let picture = MatrixPicture { file: "ramp.png".into(), motion, shift };
        let mut pattern = folder.picture(&picture);
        assert_eq!(pattern.step_count(3, 2), steps, "{picture:?}");
        let expected = [y, y + 1].map(|y| [x, x + 1, x + 2].map(|x| at(x, y)).to_vec());
        assert_eq!(rows(&mut *pattern, [3, 2], step), expected, "{picture:?}");
    }
}

/// It only repeats on the other sides. A matrix that begins backward gets there.
#[test]
fn it_is_dark_to_the_left_of_a_picture() {
    let folder = Folder::new("left");
    RgbaImage::from_pixel(2, 2, Rgba([255; 4])).save(folder.0.join("white.png")).unwrap();
    let motion = PictureMotion::Horizontal;
    let picture = MatrixPicture { file: "white.png".into(), motion, shift: (0, 0) };
    let mut pattern = folder.picture(&picture);
    assert_eq!(rows(&mut *pattern, [3, 1], -1), [[0, WHITE, WHITE]]);
}

#[test]
fn see_through_pixels_are_dark() {
    let folder = Folder::new("clear");
    let picture = RgbaImage::from_fn(2, 1, |x, _| Rgba([255, 0, 0, x as u8]));
    picture.save(folder.0.join("clear.png")).unwrap();
    let picture = MatrixPicture { file: "clear.png".into(), ..MatrixPicture::default() };
    let mut pattern = folder.picture(&picture);
    assert_eq!(rows(&mut *pattern, [2, 1], 0), [[0, 0xff_0000]]);
}

/// The order is that of QLC+ 4.14.3, which never begins with the first picture.
#[test]
fn an_animation_shows_the_next_picture_in_each_step() {
    const FRAMES: [u32; 3] = [0xff_0000, 0x00_ff00, 0x00_00ff];
    let folder = Folder::new("plays");
    let write = |name: &str, repeat: Option<Repeat>| {
        let mut encoder = GifEncoder::new(File::create(folder.0.join(name)).unwrap());
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).unwrap();
        }
        for colour in FRAMES {
            let [_, red, green, blue] = colour.to_be_bytes();
            let picture = RgbaImage::from_pixel(4, 4, Rgba([red, green, blue, 255]));
            encoder.encode_frame(Frame::new(picture)).unwrap();
        }
    };
    write("ever.gif", Some(Repeat::Infinite));
    write("once.gif", None);
    let cases = [("ever.gif", [1, 2, 0, 1, 2, 0]), ("once.gif", [1, 2, 2, 2, 2, 2])];
    for (file, shown) in cases {
        let picture = MatrixPicture { file: file.into(), ..MatrixPicture::default() };
        let mut pattern = folder.picture(&picture);
        assert_eq!(pattern.step_count(1, 1), 1);
        for start in 0..2 {
            pattern.rewind();
            let drawn = shown.map(|_| rows(&mut *pattern, [1, 1], 0)[0][0]);
            assert_eq!(drawn, shown.map(|frame| FRAMES[frame]), "{file}, start {start}");
        }
    }
}

#[test]
fn a_file_that_is_no_picture_is_an_error() {
    let folder = Folder::new("broken");
    fs::create_dir_all(folder.0.join("folder.png")).unwrap();
    fs::write(folder.0.join("text.png"), "no picture").unwrap();
    fs::write(folder.0.join("text.gif"), "no picture").unwrap();
    for file in ["text.png", "text.gif", "missing.png", "folder.png"] {
        let picture = MatrixPicture { file: file.into(), ..MatrixPicture::default() };
        let error = folder.picture(&picture).problem().unwrap();
        assert!(error.contains(file), "{error}");
    }
}

#[test]
fn nobody_waits_for_what_is_loaded_in_the_background() {
    let folder = Folder::new("background");
    RgbaImage::from_pixel(1, 1, Rgba([255; 4])).save(folder.0.join("white.png")).unwrap();
    let picture = |file: &str| MatrixPicture { file: file.into(), ..MatrixPicture::default() };
    let wait = |pattern: &mut dyn Pattern| {
        let start = Instant::now();
        while !pattern.is_ready() {
            assert!(start.elapsed() < Duration::from_secs(30), "it never comes");
            thread::sleep(Duration::from_millis(1));
        }
    };
    let mut patterns = Patterns::in_background().in_folder(Some(folder.0.clone()));
    let mut white = patterns.picture(&picture("white.png"));
    wait(&mut *white);
    assert_eq!(rows(&mut *white, [1, 1], 0), [[WHITE]]);
    let mut again = patterns.picture(&picture("white.png"));
    assert!(again.is_ready(), "the file is not read twice");
    let mut missing = patterns.picture(&picture("missing.png"));
    wait(&mut *missing);
    assert!(missing.problem().unwrap().contains("missing.png"));
    let mut text = patterns.text(&MatrixText {
        text: "M".into(),
        motion: TextMotion::Letters,
        ..MatrixText::default()
    });
    wait(&mut *text);
    assert!(!is_dark(&rows(&mut *text, [24, 24], 0)));
}

const FONT: &str = "Sans Serif,-1,16,5,50,0,0,0,0,0";

fn text(text: &str, motion: TextMotion, shift: (i32, i32)) -> Box<dyn Pattern> {
    Patterns::default().text(&MatrixText { text: text.into(), font: FONT.into(), motion, shift })
}

fn is_dark(rows: &[Vec<u32>]) -> bool {
    rows.iter().flatten().all(|pixel| *pixel == 0)
}

#[test]
fn letters_come_one_after_the_other() {
    const GRID: [u32; 2] = [24, 24];
    let mut both = text("I M", TextMotion::Letters, (0, 0));
    assert_eq!(both.step_count(24, 24), 3);
    let [first, gap, second] = [0, 1, 2].map(|step| rows(&mut *both, GRID, step));
    assert!(!is_dark(&first) && is_dark(&gap) && !is_dark(&second));
    assert_ne!(first, second);
    let mut alone = text("M", TextMotion::Letters, (0, 0));
    assert_eq!(rows(&mut *alone, GRID, 0), second);
}

#[test]
fn a_text_runs_over_the_grid() {
    let mut across = text("HI", TextMotion::Horizontal, (0, 0));
    let steps = across.step_count(200, 24);
    let start = rows(&mut *across, [200, 24], 0);
    let later = rows(&mut *across, [200, 24], 5);
    assert!(!is_dark(&later));
    for (start, later) in start.iter().zip(&later) {
        assert_eq!(start[5..], later[..195], "it moves to the left");
    }
    assert!(is_dark(&rows(&mut *across, [200, 24], steps + 2)));

    let mut down = text("HI", TextMotion::Vertical, (0, 0));
    let line = down.step_count(24, 100) / 2;
    let start = rows(&mut *down, [24, 100], 0);
    let second = rows(&mut *down, [24, 100], line);
    assert!(!is_dark(&second));
    assert_eq!(start[line as usize..], second[..100 - line as usize], "it moves up");
}

#[test]
fn a_shift_moves_the_text() {
    let mut plain = text("H", TextMotion::Letters, (0, 0));
    let mut moved = text("H", TextMotion::Letters, (3, 2));
    let [plain, moved] = [&mut plain, &mut moved].map(|it| rows(&mut **it, [60, 60], 0));
    for (plain, moved) in plain.iter().zip(&moved[2..]) {
        assert_eq!(plain[..57], moved[3..]);
    }
}

#[test]
fn a_text_has_the_colour_of_the_step() {
    let mut pattern = text("M", TextMotion::Letters, (0, 0));
    let brightest = |pattern: &mut dyn Pattern, colour| {
        let rows = pattern.draw(24, 24, colour, 0).unwrap();
        rows.into_iter().flatten().max().unwrap() & WHITE
    };
    let white = brightest(&mut *pattern, WHITE);
    assert_eq!(brightest(&mut *pattern, 0xff_0000), white & 0xff_0000);
    assert_eq!(pattern.colour_count(), 2);
}

#[test]
fn any_text_and_font_can_be_drawn() {
    let endless = "M".repeat(1_000_000);
    let texts = ["", "\n", "\u{1f600}é", endless.as_str()];
    let fonts = ["", ",", "No Such Font,0,0,,,", "x,1e30,1e30", "Arial,-1,-1,5,-9,7", FONT];
    let motions = [TextMotion::Letters, TextMotion::Horizontal, TextMotion::Vertical];
    let mut patterns = Patterns::default();
    for motion in motions {
        for content in texts {
            for font in fonts {
                let shift = (i32::MIN, i32::MAX);
                let text = MatrixText { text: content.into(), font: font.into(), motion, shift };
                let mut pattern = patterns.text(&text);
                assert!(pattern.step_count(3, 3) >= 0);
                for step in [-1, 0, i32::MAX] {
                    assert_eq!(pattern.draw(3, 3, WHITE, step).unwrap().len(), 3);
                }
            }
        }
    }
}
