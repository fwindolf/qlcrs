use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::beat::BeatClock;
use crate::playback::pixel_parts;
use crate::{
    CentralColourId, FixtureId, Function, FunctionKind, GroupId, Levels, Listener, MOST_BANDS,
    RunOrder, RunningScript, Show, Tempo, Values,
};

/// Draws a pattern on a fixture group. A step lasts as long as the duration of the function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Matrix {
    pub group: Option<GroupId>,
    pub pattern: PatternRef,
    /// Settings of the script.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
    /// As 0xRRGGBB. The first two are the start and the end of a colour fade over all steps.
    /// Empty means red for simple scripts, and the script's own colours for the others.
    pub colours: Vec<Option<u32>>,
    /// Which of them follow a central colour, by their place. Their values are always those of that colour.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub followed: BTreeMap<u8, CentralColourId>,
    pub drives: MatrixDrives,
    /// `Random` is the same as `Loop`.
    pub order: RunOrder,
    pub backward: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatternRef {
    /// All pixels have the first colour.
    Plain,
    /// The name of a script in the show.
    Script(String),
    Text(MatrixText),
    Picture(MatrixPicture),
    /// A bar for each band of the sound input, from the first colour at the top to the second one.
    Sound,
}

impl PatternRef {
    /// How many colours it uses. `None` for scripts, which say it themselves.
    pub fn colour_count(&self) -> Option<usize> {
        match self {
            Self::Script(_) => None,
            Self::Plain => Some(1),
            Self::Text(_) | Self::Sound => Some(2),
            Self::Picture(_) => Some(0),
        }
    }

    /// All that are no scripts, in the order of QLC+ and as they are when somebody chooses them.
    pub fn built_in() -> [Self; 4] {
        [
            Self::Plain,
            Self::Text(MatrixText::default()),
            Self::Picture(MatrixPicture::default()),
            Self::Sound,
        ]
    }

    /// What QLC+ calls it.
    pub fn name(&self) -> &str {
        match self {
            Self::Plain => "Plain Color",
            Self::Script(name) => name,
            Self::Text(_) => "Text",
            Self::Picture(_) => "Image",
            Self::Sound => "Audio Spectrum",
        }
    }

    /// Every other name is that of a script, which may not exist.
    pub fn named(name: &str) -> Self {
        let mut known = Self::built_in().into_iter();
        known.find(|pattern| pattern.name() == name).unwrap_or_else(|| Self::Script(name.into()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatrixText {
    pub text: String,
    /// As Qt writes it, such as `Arial,12,-1,5,50,0,0,0,0,0`. Empty for the font of the system.
    pub font: String,
    pub motion: TextMotion,
    /// Moves the text to the right and down, in pixels.
    pub shift: (i32, i32),
}

/// What QLC+ begins with when somebody chooses a text.
impl Default for MatrixText {
    fn default() -> Self {
        Self {
            text: " Q LIGHT CONTROLLER + ".into(),
            font: String::new(),
            motion: TextMotion::Horizontal,
            shift: (0, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextMotion {
    /// One letter after the other.
    Letters,
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatrixPicture {
    /// Relative to the folder of the project, or with the whole path.
    pub file: String,
    pub motion: PictureMotion,
    /// Moves the part that is seen to the right and down, in pixels.
    pub shift: (i32, i32),
}

/// What a step does. Animated files show their next picture in each step, whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureMotion {
    #[default]
    Still,
    Horizontal,
    Vertical,
    /// The pictures of the steps are next to each other in the file.
    Pages,
}

/// Which channels a pixel controls. All but `Colour` get its brightness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatrixDrives {
    /// Red, green and blue, or else cyan, magenta and yellow.
    #[default]
    Colour,
    Dimmer,
    White,
    Amber,
    Uv,
    Shutter,
}

/// Rows of pixels as 0xRRGGBB. Higher bits have no meaning.
pub type Pixels = Vec<Vec<u32>>;

/// Something that draws pixels, such as a loaded script or a picture. It may remember earlier steps.
pub trait Pattern: fmt::Debug + Send {
    /// How many colours it uses.
    fn colour_count(&mut self) -> usize;
    /// As 0xFFRRGGBB, or 0 for colours that are not set.
    fn set_colours(&mut self, colours: &[u32]);
    /// Returns whether it has such a setting.
    fn set_property(&mut self, name: &str, value: &str) -> bool;
    /// The value of a setting, or `None` if it does not have it.
    fn property(&mut self, name: &str) -> Option<String>;
    /// The colours that it uses right now, as 0xRRGGBB. Empty if it cannot tell.
    fn colours(&mut self) -> Vec<u32>;
    fn step_count(&mut self, width: u32, height: u32) -> i32;
    /// `None` if it failed, or if it takes too long to wait for it, see [`Self::late`].
    fn draw(&mut self, width: u32, height: u32, colour: u32, step: i32) -> Option<Pixels>;
    /// Begins with the picture that [`Self::draw`] is asked for later in the same tick. Scripts can take long, and
    /// many matrices often go on together.
    fn begin(&mut self, _width: u32, _height: u32, _colour: u32, _step: i32) {}
    /// A picture that [`Self::draw`] did not wait for. Asked in every tick.
    fn late(&mut self) -> Option<Pixels> {
        None
    }
    /// The matrix starts.
    fn rewind(&mut self) {}
    /// How loud the sound input is. Only [`PatternRef::Sound`] is told.
    fn hear(&mut self, _levels: &Levels) {}
    /// False while it is still being loaded. Until then, its other answers mean nothing.
    fn is_ready(&mut self) -> bool {
        true
    }
    /// Why it cannot draw, for the user.
    fn problem(&self) -> Option<String> {
        None
    }
}

/// Loads the patterns that need more than this crate has: a script engine, fonts and files. What takes long is
/// loaded later, see [`Pattern::is_ready`]. It also runs scripts in JavaScript.
pub trait PatternSource: fmt::Debug + Send {
    /// `None` if the source is not a valid script.
    fn script(&mut self, source: &str) -> Option<Box<dyn Pattern>>;
    fn text(&mut self, text: &MatrixText) -> Box<dyn Pattern>;
    fn picture(&mut self, picture: &MatrixPicture) -> Box<dyn Pattern>;
    /// Starts a script in JavaScript. `None` if there is nothing that could run it.
    fn run(
        &mut self,
        source: &str,
        channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>>;
    /// A tick begins, in which these scripts may take a little time.
    fn begin_tick(&mut self);
    /// What is asked until the next tick may take longer.
    fn end_tick(&mut self) {}
}

/// Leaves the matrices dark that need more than this crate has.
#[derive(Debug)]
pub(crate) struct NoPatterns;

impl PatternSource for NoPatterns {
    fn script(&mut self, _source: &str) -> Option<Box<dyn Pattern>> {
        None
    }
    fn text(&mut self, _text: &MatrixText) -> Box<dyn Pattern> {
        Box::new(Dark)
    }
    fn picture(&mut self, _picture: &MatrixPicture) -> Box<dyn Pattern> {
        Box::new(Dark)
    }
    fn run(
        &mut self,
        _source: &str,
        _channels: BTreeMap<FixtureId, u32>,
    ) -> Option<Box<dyn RunningScript>> {
        None
    }
    fn begin_tick(&mut self) {}
}

#[derive(Debug)]
struct Dark;

impl Pattern for Dark {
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
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        1
    }
    fn draw(&mut self, _width: u32, _height: u32, _colour: u32, _step: i32) -> Option<Pixels> {
        None
    }
}

#[derive(Debug)]
struct Plain;

impl Pattern for Plain {
    fn colour_count(&mut self) -> usize {
        1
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
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        1
    }
    fn draw(&mut self, width: u32, height: u32, colour: u32, _step: i32) -> Option<Pixels> {
        Some(vec![vec![colour; width as usize]; height as usize])
    }
}

/// The bars of the sound input.
#[derive(Debug)]
struct Bars {
    colours: [u32; 2],
    levels: Levels,
}

impl Default for Bars {
    fn default() -> Self {
        Self { colours: [0xffff_0000, 0], levels: Levels::default() }
    }
}

impl Bars {
    /// The colour of a row, from the top.
    fn colour(&self, row: u32, height: u32) -> u32 {
        let [start, end] = self.colours;
        if end == 0 || height < 2 {
            return start;
        }
        // QLC+ rounds the difference between two rows, not each row.
        [16, 8, 0].into_iter().fold(0xff, |colour, shift| {
            let [start, end] = [start, end].map(|colour| (colour >> shift & 0xff) as i32);
            let value = start + (end - start) / (height - 1) as i32 * row as i32;
            colour << 8 | value as u32
        })
    }
}

impl Pattern for Bars {
    fn colour_count(&mut self) -> usize {
        2
    }
    fn set_colours(&mut self, colours: &[u32]) {
        self.colours = std::array::from_fn(|index| colours.get(index).copied().unwrap_or(0));
    }
    fn set_property(&mut self, _name: &str, _value: &str) -> bool {
        false
    }
    fn property(&mut self, _name: &str) -> Option<String> {
        None
    }
    fn colours(&mut self) -> Vec<u32> {
        Vec::new()
    }
    fn step_count(&mut self, _width: u32, _height: u32) -> i32 {
        1
    }
    fn draw(&mut self, width: u32, height: u32, _colour: u32, _step: i32) -> Option<Pixels> {
        let Levels { volume, bands } = &self.levels;
        // The loudest band is as high as the volume, in whole pixels, and the others in relation to it.
        let highest = u32::from(*volume) * height / 255;
        let bar = |x: u32| {
            let band = x as usize * bands.len() / width as usize;
            let band = bands.get(band).copied().unwrap_or(0);
            (highest * u32::from(band)).checked_div((*volume).into()).unwrap_or(0)
        };
        let bars: Vec<u32> = (0..width).map(|x| bar(x).min(height)).collect();
        let row = |y| {
            let colour = self.colour(y, height);
            bars.iter().map(|bar| if y >= height - bar { colour } else { 0 }).collect()
        };
        Some((0..height).map(row).collect())
    }
    fn rewind(&mut self) {
        self.levels = Levels::default();
    }
    fn hear(&mut self, levels: &Levels) {
        self.levels.clone_from(levels);
    }
}

/// What a matrix needs from the show, besides itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Canvas {
    pub width: u32,
    pub height: u32,
    pub script: Option<Arc<str>>,
}

impl Canvas {
    /// `None` without a fixture group, or if that is too large.
    pub fn of(show: &Show, matrix: &Matrix) -> Option<Self> {
        let group = show.groups.get(&matrix.group?).filter(|group| !group.is_too_large())?;
        let script = match &matrix.pattern {
            PatternRef::Plain
            | PatternRef::Text(_)
            | PatternRef::Picture(_)
            | PatternRef::Sound => None,
            PatternRef::Script(name) => show.scripts.get(name).cloned(),
        };
        Some(Self { width: group.width, height: group.height, script })
    }

    /// What the matrix needs to know about the sound input while it runs.
    pub fn listener(&self, matrix: &Matrix) -> Option<Listener> {
        let bands = self.width.min(MOST_BANDS.into()) as u8;
        (matrix.pattern == PatternRef::Sound && bands > 0)
            .then_some(Listener { bands, ..Listener::WHOLE })
    }
}

/// A matrix with its pattern, ready to run. It lives until the matrix is edited.
#[derive(Debug)]
pub(crate) struct LoadedMatrix {
    canvas: Canvas,
    pattern: Option<Box<dyn Pattern>>,
    /// Until then, the matrix leaves what is on stage and does not go on.
    is_ready: bool,
    steps: i32,
    fades_colour: bool,
    /// Kept for steps in which the script fails.
    pixels: Pixels,
    /// The colour and the step that it draws now.
    drawing: Option<(u32, i32)>,
    has_told_problem: bool,
}

impl LoadedMatrix {
    pub fn new(matrix: &Matrix, canvas: Canvas, source: &mut dyn PatternSource) -> Self {
        let pattern = load(&matrix.pattern, &canvas, source);
        Self::with(matrix, canvas, pattern)
    }

    /// Gives the matrix another pattern, whose colours it takes over. Settings that the pattern does not
    /// have are dropped. Returns `None` if the pattern cannot be loaded.
    pub fn switch(
        matrix: &mut Matrix,
        canvas: Canvas,
        source: &mut dyn PatternSource,
    ) -> Option<Self> {
        let mut pattern = load(&matrix.pattern, &canvas, source)?;
        // Like in QLC+, other patterns leave the settings for the script after them.
        if matches!(matrix.pattern, PatternRef::Script(_)) {
            matrix.properties.retain(|name, value| pattern.set_property(name, value));
        }
        for (index, colour) in pattern.colours().into_iter().enumerate() {
            set_colour(&mut matrix.colours, index, Some(colour));
        }
        Some(Self::with(matrix, canvas, Some(pattern)))
    }

    fn with(matrix: &Matrix, canvas: Canvas, pattern: Option<Box<dyn Pattern>>) -> Self {
        let mut loaded = Self {
            canvas,
            pattern,
            is_ready: false,
            steps: 0,
            fades_colour: false,
            pixels: Pixels::new(),
            drawing: None,
            has_told_problem: false,
        };
        loaded.get_ready(matrix);
        loaded
    }

    /// Returns whether the pattern is ready now.
    pub fn get_ready(&mut self, matrix: &Matrix) -> bool {
        let Some(pattern) = &mut self.pattern else {
            self.is_ready = true;
            return true;
        };
        self.is_ready = pattern.is_ready();
        if self.is_ready {
            self.fades_colour = pattern.colour_count() > 1;
            send_colours(matrix, pattern.as_mut());
            for (name, value) in &matrix.properties {
                pattern.set_property(name, value);
            }
            self.steps = pattern.step_count(self.canvas.width, self.canvas.height);
        }
        self.is_ready
    }

    pub fn is_ready(&self) -> bool {
        self.is_ready
    }

    /// Whether it has steps to go through, or will have.
    pub fn is_playable(&self) -> bool {
        self.pattern.is_some()
    }

    pub fn steps(&self) -> u32 {
        self.steps.max(0) as u32
    }

    /// Takes the colours of the matrix over, without starting the pattern again.
    pub fn recolour(&mut self, matrix: &Matrix) {
        if let Some(pattern) = &mut self.pattern {
            send_colours(matrix, pattern.as_mut());
        }
    }

    pub fn property(&mut self, name: &str) -> Option<String> {
        self.pattern.as_mut()?.property(name)
    }

    /// The colours of the pattern itself.
    pub fn own_colours(&mut self) -> Vec<u32> {
        self.pattern.as_mut().map(|pattern| pattern.colours()).unwrap_or_default()
    }

    pub fn canvas(&self) -> &Canvas {
        &self.canvas
    }

    pub fn problem(&self) -> Option<String> {
        self.pattern.as_ref().filter(|_| self.is_ready)?.problem()
    }

    fn begin(&mut self, colour: u32, step: i32) {
        if let Some(pattern) = &mut self.pattern {
            pattern.begin(self.canvas.width, self.canvas.height, colour, step);
            self.drawing = Some((colour, step));
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
    }

    /// What was begun. The pixels stay as they were if the script fails.
    pub fn finish(&mut self) -> &Pixels {
        let Canvas { width, height, .. } = self.canvas;
        if let (Some((colour, step)), Some(pattern)) = (self.drawing.take(), &mut self.pattern)
            && let Some(new) = pattern.draw(width, height, colour, step)
        {
            self.pixels = new;
        }
        &self.pixels
    }

    /// Returns whether there is something to show: a picture that took longer, or why it does not come.
    fn take_late(&mut self) -> bool {
        let Some(pattern) = &mut self.pattern else { return false };
        if let Some(new) = pattern.late() {
            self.pixels = new;
            return true;
        }
        !self.has_told_problem && self.problem().is_some()
    }

    /// Returns true once when there is a problem.
    pub fn has_new_problem(&mut self) -> bool {
        let is_new = !self.has_told_problem && self.problem().is_some();
        self.has_told_problem |= is_new;
        is_new
    }

    pub fn hear(&mut self, levels: &Levels) {
        if let Some(pattern) = &mut self.pattern {
            pattern.hear(levels);
        }
    }

    pub fn start(&mut self, matrix: &Matrix, start_ms: u32) -> MatrixRun {
        if let Some(pattern) = &mut self.pattern {
            for (name, value) in &matrix.properties {
                pattern.set_property(name, value);
            }
            pattern.rewind();
        }
        // The first picture can take longer, and the last one of the run before would flash until then.
        self.pixels.clear();
        let (start, end) = colours(matrix);
        let (step, colour) =
            if matrix.backward { (self.steps - 1, end.unwrap_or(start)) } else { (0, start) };
        MatrixRun {
            step,
            steps: self.steps,
            colour,
            backward: matrix.backward,
            elapsed_ms: start_ms,
            step_ms: 0,
            beats: 0,
            repaint: true,
            age_ms: None,
            round: 0,
        }
    }
}

fn load(
    pattern: &PatternRef,
    canvas: &Canvas,
    source: &mut dyn PatternSource,
) -> Option<Box<dyn Pattern>> {
    match pattern {
        PatternRef::Plain => Some(Box::new(Plain)),
        PatternRef::Script(_) => source.script(canvas.script.as_ref()?),
        PatternRef::Text(text) => Some(source.text(text)),
        // QLC+ has no picture at first, and stays dark.
        PatternRef::Picture(picture) if picture.file.is_empty() => None,
        PatternRef::Picture(picture) => Some(source.picture(picture)),
        PatternRef::Sound => Some(Box::new(Bars::default())),
    }
}

/// A script can ask for any number. Those of QLC+ use up to 5.
const MOST_COLOURS: usize = 256;

fn send_colours(matrix: &Matrix, pattern: &mut dyn Pattern) {
    if matrix.colours.is_empty() {
        return;
    }
    let colour = |index| matrix.colours.get(index).copied().flatten();
    let count = pattern.colour_count().min(MOST_COLOURS);
    let colours = (0..count).map(|index| colour(index).map_or(0, |rgb| 0xff00_0000 | rgb));
    pattern.set_colours(&colours.collect::<Vec<_>>());
}

/// Sets one colour of a matrix.
pub(crate) fn set_colour(colours: &mut Vec<Option<u32>>, index: usize, colour: Option<u32>) {
    if colours.len() <= index {
        colours.resize(index + 1, None);
    }
    colours[index] = colour;
}

type Rgb = [i32; 3];

fn colours(matrix: &Matrix) -> (Rgb, Option<Rgb>) {
    let colour = |index| {
        let rgb: u32 = matrix.colours.get(index).copied().flatten()?;
        Some([16, 8, 0].map(|shift| (rgb >> shift & 0xff) as i32))
    };
    let start = if matrix.colours.is_empty() { [255, 0, 0] } else { colour(0).unwrap_or_default() };
    (start, colour(1))
}

/// Plays a matrix without the stage, for whoever edits it.
#[derive(Debug)]
pub struct MatrixPreview {
    function: Function,
    loaded: LoadedMatrix,
    run: MatrixRun,
    clock: BeatClock,
    is_over: bool,
}

impl MatrixPreview {
    /// `None` if the function is no matrix, has no fixture group or one that is too large.
    pub fn new(show: &Show, function: &Function, source: &mut dyn PatternSource) -> Option<Self> {
        let FunctionKind::Matrix(matrix) = &function.kind else { return None };
        let canvas = Canvas::of(show, matrix)?;
        let mut loaded = LoadedMatrix::new(matrix, canvas, source);
        let run = loaded.start(matrix, 0);
        let mut clock = BeatClock::default();
        clock.set(show.beats);
        Some(Self { function: function.clone(), loaded, run, clock, is_over: false })
    }

    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// In how many bands it needs to hear the sound input. 0 if it does not show the sound.
    pub fn bands(show: &Show, matrix: &Matrix) -> u8 {
        let listener = Canvas::of(show, matrix).and_then(|canvas| canvas.listener(matrix));
        listener.map_or(0, |listener| listener.bands)
    }

    pub fn hear(&mut self, levels: &Levels) {
        self.loaded.hear(levels);
    }

    /// Returns the pixels when they change. The last ones stay when it is over.
    pub fn advance(&mut self, tick_ms: u32) -> Option<Pixels> {
        let FunctionKind::Matrix(matrix) = &self.function.kind else { return None };
        if self.is_over {
            return None;
        }
        self.clock.tick(tick_ms);
        let (draws, goes_on) =
            self.run.advance(&self.function, matrix, &mut self.loaded, &self.clock, tick_ms);
        self.is_over = !goes_on;
        let picture = draws.then(|| self.loaded.finish().clone());
        // Otherwise it would count as something new to show in every tick.
        self.loaded.has_new_problem();
        picture
    }
}

/// The most steps that [`matrix_steps`] makes. A script can ask for any number.
const MOST_STEPS: usize = 10_000;

/// Why a matrix has no steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSteps {
    DrawsNothing,
    TooMany,
    /// The pattern failed on the way.
    Fails,
}

/// What a matrix sends in each step of a round, there and back if it runs in ping pong.
pub fn matrix_steps(
    show: &Show,
    matrix: &Matrix,
    source: &mut dyn PatternSource,
) -> Result<Vec<Values>, NoSteps> {
    let group = matrix.group.and_then(|group| show.groups.get(&group));
    let (Some(group), Some(canvas)) = (group, Canvas::of(show, matrix)) else {
        return Err(NoSteps::DrawsNothing);
    };
    let heads: Vec<_> = (group.heads.iter())
        .filter_map(|at| {
            let fixture = show.fixtures.get(&at.fixture)?;
            let head = show.definitions.get(&fixture.def)?.head(&fixture.mode, at.head)?;
            Some((at, pixel_parts(&head, matrix.drives)))
        })
        .collect();
    let mut loaded = LoadedMatrix::new(matrix, canvas, source);
    if loaded.pattern.is_none() {
        return Err(NoSteps::DrawsNothing);
    }
    let mut run = loaded.start(matrix, 0);
    let steps = loaded.steps() as usize;
    let round = if matrix.order == RunOrder::PingPong && steps > 2 { 2 * steps - 2 } else { steps };
    if round > MOST_STEPS {
        return Err(NoSteps::TooMany);
    }
    let step = |_| {
        loaded.begin(run.rgb(), run.step);
        loaded.finish();
        run.next_step(matrix, loaded.fades_colour);
        let mut values = Values::new();
        for (at, parts) in &heads {
            let row = loaded.pixels.get(at.y as usize);
            let pixel = row.and_then(|row| row.get(at.x as usize)).copied().unwrap_or(0);
            let sent = parts.iter().map(|&(channel, part)| (channel, part.of(pixel)));
            values.entry(at.fixture).or_default().extend(sent);
        }
        values
    };
    if round == 0 {
        return Err(NoSteps::DrawsNothing);
    }
    let values = (0..round).map(step).collect();
    if loaded.problem().is_some() { Err(NoSteps::Fails) } else { Ok(values) }
}

/// The progress of a running matrix.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct MatrixRun {
    step: i32,
    steps: i32,
    colour: Rgb,
    backward: bool,
    elapsed_ms: u32,
    /// The duration of the step, which only changes with the next step when it counts beats.
    step_ms: u32,
    /// Beats since the last step that began on one, in thousandths.
    beats: u32,
    repaint: bool,
    /// Since the step began, also if that was between beats. `None` before the first tick.
    age_ms: Option<u32>,
    /// How often it began again.
    #[serde(default)]
    round: u32,
}

impl MatrixRun {
    /// Goes on after an edit, at the same point of the round.
    pub fn adapt(&mut self, matrix: &Matrix, loaded: &LoadedMatrix) {
        if self.steps != loaded.steps && self.steps > 0 && loaded.steps > 0 {
            let part = f64::from(self.step) / f64::from(self.steps);
            let step = (part * f64::from(loaded.steps)).round() as i32;
            self.step = step.clamp(0, loaded.steps - 1);
        }
        self.steps = loaded.steps;
        self.update_colour(matrix, loaded.fades_colour);
        self.repaint = true;
    }

    /// Goes on with another pattern from the next step on, like QLC+.
    pub fn switch(&mut self, matrix: &Matrix, loaded: &LoadedMatrix) {
        self.steps = loaded.steps;
        // QLC+ never turns around again if the new pattern has fewer steps.
        if matrix.order == RunOrder::PingPong {
            self.step = self.step.min(loaded.steps.saturating_sub(1)).max(0);
        }
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    /// Takes over what changed just when a round began.
    pub fn begin_round(&mut self, matrix: &Matrix, loaded: &LoadedMatrix) {
        self.steps = loaded.steps;
        let last = (self.steps - 1).max(0);
        self.step = match matrix.order {
            RunOrder::PingPong => self.step.clamp(0, last),
            _ if self.backward => last,
            _ => 0,
        };
        self.update_colour(matrix, loaded.fades_colour);
    }

    /// Goes on, or begins if it had to wait for its pattern from the start.
    pub fn go_on(&mut self, matrix: &Matrix, loaded: &mut LoadedMatrix) {
        if self.steps == 0 {
            *self = loaded.start(matrix, self.elapsed_ms);
        } else {
            self.adapt(matrix, loaded);
        }
    }

    pub fn rewind(&mut self) {
        self.elapsed_ms = 0;
        self.beats = 0;
    }

    /// The colour as 0xFFRRGGBB.
    fn rgb(&self) -> u32 {
        let [red, green, blue] = self.colour.map(|value| value as u32 & 0xff);
        0xff00_0000 | red << 16 | green << 8 | blue
    }

    /// Returns whether it begins to draw or has a late picture, and whether the matrix goes on.
    pub fn advance(
        &mut self,
        function: &Function,
        matrix: &Matrix,
        loaded: &mut LoadedMatrix,
        clock: &BeatClock,
        tick_ms: u32,
    ) -> (bool, bool) {
        self.age_ms = Some(self.age_ms.map_or(0, |age| age.saturating_add(tick_ms)));
        let duration = function.speed.duration;
        if loaded.pattern.is_none() || !loaded.is_ready || duration == 0 {
            return (false, true);
        }
        if function.tempo == Tempo::Time || self.elapsed_ms < tick_ms {
            self.step_ms = clock.to_ms(duration, function.tempo);
        }
        let mut draws = loaded.take_late();
        if self.elapsed_ms < tick_ms || self.repaint {
            self.repaint = false;
            loaded.begin(self.rgb(), self.step);
            draws = true;
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(tick_ms);
        let mut goes_on = true;
        if function.tempo == Tempo::Beats && clock.is_beat() {
            self.beats = self.beats.wrapping_add(1000);
            if self.beats.is_multiple_of(duration) {
                goes_on = self.next_step(matrix, loaded.fades_colour);
                self.rewind();
            }
        } else if self.elapsed_ms >= self.step_ms {
            // If a beat is about to come, the step waits for it.
            let next_beat_ms = clock.next_beat_ms().filter(|_| function.tempo == Tempo::Beats);
            if next_beat_ms.is_none_or(|next_ms| next_ms > self.step_ms / 16) {
                goes_on = self.next_step(matrix, loaded.fades_colour);
                self.elapsed_ms = self.elapsed_ms.checked_rem(self.step_ms).unwrap_or(0);
            }
        }
        (draws, goes_on)
    }

    /// Goes to the next step, unless the last tap was only just now. Returns whether the matrix goes on.
    pub fn tap(&mut self, duration: u32, matrix: &Matrix, loaded: &LoadedMatrix) -> bool {
        if !loaded.is_ready || self.age_ms.unwrap_or(0) < duration / 4 {
            return true;
        }
        let goes_on = self.next_step(matrix, loaded.fades_colour);
        self.rewind();
        goes_on
    }

    fn update_colour(&mut self, matrix: &Matrix, fades_colour: bool) {
        let (start, end) = colours(matrix);
        if self.steps == 1 {
            self.colour = start;
        } else if self.steps > 1 {
            let end = end.filter(|_| fades_colour).unwrap_or(start);
            self.colour = std::array::from_fn(|index| {
                start[index] + (end[index] - start[index]) * self.step / (self.steps - 1)
            });
        }
    }

    /// Returns false after the last step.
    fn next_step(&mut self, matrix: &Matrix, fades_colour: bool) -> bool {
        self.age_ms = Some(0);
        let (start, end) = colours(matrix);
        let last = self.steps - 1;
        let at_end = if self.backward { self.step <= 0 } else { self.step >= last };
        match matrix.order {
            RunOrder::PingPong => {
                if self.steps <= 1 {
                    // It never turns, so each step is a round.
                    self.round = self.round.wrapping_add(1);
                }
                // QLC+ only turns exactly at the last step.
                if !self.backward && self.step == last {
                    self.backward = true;
                    self.step = self.steps - 2;
                } else if self.backward && at_end {
                    self.backward = false;
                    self.step = 1;
                    self.round = self.round.wrapping_add(1);
                } else {
                    self.step += if self.backward { -1 } else { 1 };
                }
            }
            RunOrder::Once if at_end => return false,
            RunOrder::Loop | RunOrder::Random if at_end => {
                self.step = if self.backward { last } else { 0 };
                self.round = self.round.wrapping_add(1);
                self.colour = if self.backward { end.unwrap_or(self.colour) } else { start };
                return true;
            }
            _ => self.step += if self.backward { -1 } else { 1 },
        }
        self.update_colour(matrix, fades_colour);
        true
    }
}

/// What a channel takes from a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Red,
    Green,
    Blue,
    Cyan,
    Magenta,
    Yellow,
    Grey,
    /// Full unless the pixel is black.
    Open,
}

impl Part {
    pub fn of(self, pixel: u32) -> u8 {
        let [red, green, blue] = [16, 8, 0].map(|shift| (pixel >> shift) as u8);
        match self {
            Self::Red => red,
            Self::Green => green,
            Self::Blue => blue,
            Self::Cyan => ink(red, [red, green, blue]),
            Self::Magenta => ink(green, [red, green, blue]),
            Self::Yellow => ink(blue, [red, green, blue]),
            Self::Grey if red == green && green == blue => red,
            Self::Grey => {
                let [red, green, blue] = [red, green, blue].map(f64::from);
                (0.299 * red + 0.587 * green + 0.114 * blue).round() as u8
            }
            Self::Open => {
                if Self::Grey.of(pixel) == 0 {
                    0
                } else {
                    255
                }
            }
        }
    }
}

/// Cyan, magenta and yellow for a colour as 0xRRGGBB, as QLC+ 4 gives them to fixtures.
pub fn inks(rgb: u32) -> [u8; 3] {
    let [_, parts @ ..] = rgb.to_be_bytes();
    parts.map(|part| ink(part, parts))
}

/// Like Qt, which takes the black out of the other three inks.
fn ink(own: u8, rgb: [u8; 3]) -> u8 {
    let brightest = f64::from(rgb.into_iter().max().unwrap_or(0)) / 255.0;
    if brightest == 0.0 {
        return 0;
    }
    let black = 1.0 - brightest;
    let ink = (1.0 - f64::from(own) / 255.0 - black) / (1.0 - black);
    ((ink * 65535.0).round() as u32 >> 8) as u8
}
