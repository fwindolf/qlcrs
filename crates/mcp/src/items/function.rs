use std::collections::BTreeMap;

use qlcrs_api::{IdKind, LibraryKey};
use qlcrs_core::{
    Audio, Axis, Blend, Chaser, Command, Drives, Efx, EfxFixture, Function, FunctionId,
    FunctionKind, MATRIX_COLOURS, Matrix, MatrixDrives, MatrixPicture, MatrixText, Part,
    PatternRef, RunOrder, Scene, Script, Sequence, Shape, Show, Speed, SpeedSource, Spread, Tempo,
    Timing, Video, VideoView,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::scene::SceneFields;
use super::script::rewritten;
use super::steps::StepsFields;
use super::{Fields, fixture_label, label, needed};
use crate::draft::Draft;
use crate::values::{Rgb, Time, from_one, parse, set, split, write};

pub const ADDABLE: [&str; 9] =
    ["scene", "collection", "chaser", "sequence", "efx", "rgb_matrix", "audio", "video", "script"];

/// What all functions have.
const COMMON: [&str; 7] = ["name", "folder", "fade_in", "fade_out", "duration", "tempo", "blend"];

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CommonFields {
    name: Option<String>,
    folder: Option<String>,
    fade_in: Option<Time>,
    fade_out: Option<Time>,
    duration: Option<Time>,
    tempo: Option<Tempo>,
    blend: Option<Blend>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CollectionFields {
    functions: Option<Vec<String>>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct EfxFields {
    shape: Option<Shape>,
    width: Option<u8>,
    height: Option<u8>,
    rotation: Option<u16>,
    x: Option<Axis>,
    y: Option<Axis>,
    start_offset: Option<u16>,
    order: Option<RunOrder>,
    backward: Option<bool>,
    spread: Option<Spread>,
    relative: Option<bool>,
    fixtures: Option<Vec<EfxHeadFields>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EfxHeadFields {
    fixture: String,
    head: Option<u32>,
    drives: Option<Drives>,
    backward: Option<bool>,
    start_offset: Option<u16>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MatrixFields {
    group: Option<String>,
    /// As QLC+ calls it.
    pattern: Option<String>,
    properties: Option<BTreeMap<String, String>>,
    /// For the pattern `Text`.
    text: Option<String>,
    /// For the pattern `Image`.
    picture: Option<String>,
    colours: Option<Vec<Rgb>>,
    /// By the place of the colour, counted from 1.
    follows: Option<BTreeMap<String, Option<String>>>,
    drives: Option<MatrixDrives>,
    order: Option<RunOrder>,
    backward: Option<bool>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct AudioFields {
    file: Option<String>,
    device: Option<String>,
    /// In percent.
    volume: Option<u8>,
    loops: Option<bool>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct VideoFields {
    source: Option<String>,
    loops: Option<bool>,
    screen: Option<u32>,
    full_screen: Option<bool>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ScriptFields {
    text: Option<String>,
}

pub fn add(draft: &mut Draft, kind: &str, mut fields: Fields) -> Result<Part, String> {
    let common: CommonFields = parse(split(&mut fields, &COMMON))?;
    let timing = Timing { duration: SpeedSource::Common, ..Timing::default() };
    let kind = match kind {
        "scene" => FunctionKind::Scene(Scene::default()),
        "collection" => FunctionKind::Collection(Vec::new()),
        "chaser" => FunctionKind::Chaser(Chaser { steps: Vec::new(), timing }),
        "sequence" => {
            let fields: StepsFields = parse(fields.clone())?;
            let scene = draft.function(&needed(fields.scene, "scene")?)?;
            FunctionKind::Sequence(Sequence { scene, steps: Vec::new(), timing })
        }
        "efx" => FunctionKind::Efx(Efx::default()),
        "rgb_matrix" => FunctionKind::Matrix(Matrix {
            followed: BTreeMap::new(),
            group: None,
            pattern: PatternRef::Plain,
            properties: BTreeMap::new(),
            colours: Vec::new(),
            drives: MatrixDrives::default(),
            order: RunOrder::default(),
            backward: false,
        }),
        "audio" => FunctionKind::Audio(Audio {
            file: String::new(),
            device: String::new(),
            volume: 100,
            loops: false,
        }),
        "video" => FunctionKind::Video(Video {
            source: String::new(),
            loops: false,
            view: VideoView::default(),
        }),
        _ => FunctionKind::Script(Script::default()),
    };
    let function = Function {
        name: needed(common.name.clone(), "name")?,
        folder: draft.folder.clone(),
        hidden: false,
        speed: Speed::default(),
        tempo: Tempo::default(),
        blend: Blend::default(),
        kind,
    };
    let function = changed(draft, function, common, fields)?;
    let id = FunctionId(draft.next_id(IdKind::Function)?);
    draft.run(vec![Command::PutFunction(id, function)])?;
    Ok(Part::Function(id))
}

pub fn change(draft: &mut Draft, id: FunctionId, mut fields: Fields) -> Result<(), String> {
    let common: CommonFields = parse(split(&mut fields, &COMMON))?;
    let function = draft.show.functions[&id].clone();
    let function = changed(draft, function, common, fields)?;
    draft.run(vec![Command::PutFunction(id, function)])
}

fn changed(
    draft: &mut Draft,
    mut function: Function,
    common: CommonFields,
    fields: Fields,
) -> Result<Function, String> {
    set(&mut function.name, common.name);
    set(&mut function.folder, common.folder);
    set(&mut function.tempo, common.tempo);
    set(&mut function.blend, common.blend);
    let tempo = function.tempo;
    let read = |time: Option<Time>| time.map(|time| time.read(tempo)).transpose();
    set(&mut function.speed.fade_in, read(common.fade_in)?);
    set(&mut function.speed.fade_out, read(common.fade_out)?);
    set(&mut function.speed.duration, read(common.duration)?);
    match &mut function.kind {
        FunctionKind::Scene(scene) => parse::<SceneFields>(fields)?.change(draft, scene)?,
        FunctionKind::Collection(members) => {
            if let Some(names) = parse::<CollectionFields>(fields)?.functions {
                let functions = names.iter().map(|name| draft.function(name));
                *members = functions.collect::<Result<_, _>>()?;
            }
        }
        FunctionKind::Chaser(chaser) => {
            parse::<StepsFields>(fields)?.change_chaser(draft, tempo, chaser)?;
        }
        FunctionKind::Sequence(sequence) => {
            parse::<StepsFields>(fields)?.change_sequence(draft, tempo, sequence)?;
        }
        FunctionKind::Efx(efx) => parse::<EfxFields>(fields)?.change(draft, efx)?,
        FunctionKind::Matrix(matrix) => parse::<MatrixFields>(fields)?.change(draft, matrix)?,
        FunctionKind::Audio(audio) => {
            let fields: AudioFields = parse(fields)?;
            set(&mut audio.file, fields.file);
            set(&mut audio.device, fields.device);
            set(&mut audio.volume, fields.volume);
            set(&mut audio.loops, fields.loops);
        }
        FunctionKind::Video(video) => {
            let fields: VideoFields = parse(fields)?;
            let screen = fields.screen.map(|number| from_one(number, "screen")).transpose()?;
            set(&mut video.source, fields.source);
            set(&mut video.loops, fields.loops);
            set(&mut video.view.screen, screen);
            set(&mut video.view.full_screen, fields.full_screen);
        }
        FunctionKind::Script(script) => {
            if let Some(text) = parse::<ScriptFields>(fields)?.text {
                *script = rewritten(draft, script, &text)?;
            }
        }
        FunctionKind::Timeline(_) if fields.is_empty() => {}
        FunctionKind::Timeline(_) => {
            return Err(format!("An agent can only change {} of a show.", COMMON.join(", ")));
        }
    }
    Ok(function)
}

impl EfxFields {
    fn change(self, draft: &Draft, efx: &mut Efx) -> Result<(), String> {
        set(&mut efx.shape, self.shape);
        set(&mut efx.width, self.width);
        set(&mut efx.height, self.height);
        set(&mut efx.rotation, self.rotation);
        set(&mut efx.x, self.x);
        set(&mut efx.y, self.y);
        set(&mut efx.start_offset, self.start_offset);
        set(&mut efx.order, self.order);
        set(&mut efx.backward, self.backward);
        set(&mut efx.spread, self.spread);
        set(&mut efx.relative, self.relative);
        if let Some(fixtures) = self.fixtures {
            let fixtures = fixtures.into_iter().map(|entry| {
                let fixture = draft.fixture(&entry.fixture)?;
                Ok(EfxFixture {
                    fixture,
                    head: draft.head(fixture, entry.head.unwrap_or(1))?,
                    drives: entry.drives.unwrap_or_default(),
                    backward: entry.backward.unwrap_or_default(),
                    start_offset: entry.start_offset.unwrap_or_default(),
                })
            });
            efx.fixtures = fixtures.collect::<Result<_, String>>()?;
        }
        Ok(())
    }

    fn of(show: &Show, efx: &Efx) -> Self {
        let fixtures = efx.fixtures.iter().map(|entry| EfxHeadFields {
            fixture: fixture_label(show, entry.fixture),
            head: Some(u32::from(entry.head) + 1),
            drives: Some(entry.drives),
            backward: Some(entry.backward),
            start_offset: Some(entry.start_offset),
        });
        Self {
            shape: Some(efx.shape),
            width: Some(efx.width),
            height: Some(efx.height),
            rotation: Some(efx.rotation),
            x: Some(efx.x),
            y: Some(efx.y),
            start_offset: Some(efx.start_offset),
            order: Some(efx.order),
            backward: Some(efx.backward),
            spread: Some(efx.spread),
            relative: Some(efx.relative),
            fixtures: Some(fixtures.collect()),
        }
    }
}

impl MatrixFields {
    fn change(self, draft: &mut Draft, matrix: &mut Matrix) -> Result<(), String> {
        if let Some(name) = self.group {
            matrix.group = Some(draft.group(&name)?);
        }
        if let Some(name) = self.pattern.filter(|name| name != matrix.pattern.name()) {
            matrix.pattern = PatternRef::named(&name);
            if let PatternRef::Script(name) = &matrix.pattern {
                draft.take_from_library(LibraryKey::Script(name.clone()))?;
            }
        }
        match (&mut matrix.pattern, self.text, self.picture) {
            (_, None, None) => {}
            (PatternRef::Text(MatrixText { text, .. }), Some(new), None) => *text = new,
            (PatternRef::Picture(MatrixPicture { file, .. }), None, Some(new)) => *file = new,
            _ => return Err("`text` is for the pattern Text, and `picture` for Image.".into()),
        }
        set(&mut matrix.properties, self.properties);
        let colours = self.colours.map(|it| it.into_iter().map(|Rgb(colour)| colour).collect());
        let is_new = colours.is_some();
        set(&mut matrix.colours, colours);
        let mut follows_any = false;
        for (place, colour) in self.follows.into_iter().flatten() {
            let number = place.parse().map_err(|_| format!("\"{place}\" is no number."))?;
            let index: u8 = from_one(number, "colour")?;
            if index >= MATRIX_COLOURS {
                return Err(format!("A matrix has up to {MATRIX_COLOURS} colours."));
            }
            let Some(colour) = colour else {
                matrix.followed.remove(&index);
                continue;
            };
            let id = draft.central_colour(&colour)?;
            let own = matrix.colours.get(usize::from(index)).copied().flatten();
            if is_new && own.is_some_and(|own| own != draft.show.central_colours[&id].rgb) {
                return Err(format!(
                    "Colour {place} in `colours` is another one than that which it `follows`. Leave out one of them."
                ));
            }
            matrix.follow(&draft.show, index, id);
            follows_any = true;
        }
        set(&mut matrix.drives, self.drives);
        if follows_any && matrix.drives != MatrixDrives::Colour {
            return Err("Only a matrix that drives colours can follow one.".into());
        }
        set(&mut matrix.order, self.order);
        set(&mut matrix.backward, self.backward);
        Ok(())
    }

    fn of(show: &Show, matrix: &Matrix) -> Self {
        let (text, picture) = match &matrix.pattern {
            PatternRef::Text(text) => (Some(text.text.clone()), None),
            PatternRef::Picture(picture) => (None, Some(picture.file.clone())),
            PatternRef::Plain | PatternRef::Script(_) | PatternRef::Sound => (None, None),
        };
        Self {
            group: matrix.group.map(|id| label(show, Part::Group(id))),
            pattern: Some(matrix.pattern.name().into()),
            properties: Some(matrix.properties.clone()),
            text,
            picture,
            colours: Some(matrix.colours.iter().copied().map(Rgb).collect()),
            follows: Some(
                matrix
                    .followed
                    .iter()
                    .map(|(index, id)| {
                        let name = label(show, Part::CentralColour(*id));
                        ((u32::from(*index) + 1).to_string(), Some(name))
                    })
                    .collect::<BTreeMap<_, _>>(),
            )
            .filter(|all| !all.is_empty()),
            drives: Some(matrix.drives),
            order: Some(matrix.order),
            backward: Some(matrix.backward),
        }
    }
}

pub fn read(show: &Show, function: &Function) -> Value {
    let Function { speed, tempo, .. } = *function;
    let mut fields = write(CommonFields {
        name: Some(function.name.clone()),
        folder: Some(function.folder.clone()),
        fade_in: Some(Time::new(tempo, speed.fade_in)),
        fade_out: Some(Time::new(tempo, speed.fade_out)),
        duration: Some(Time::new(tempo, speed.duration)),
        tempo: Some(tempo),
        blend: Some(function.blend),
    });
    let own = match &function.kind {
        FunctionKind::Scene(scene) => write(SceneFields::of(show, scene)),
        FunctionKind::Collection(members) => {
            let functions = members.iter().map(|id| label(show, Part::Function(*id)));
            write(CollectionFields { functions: Some(functions.collect()) })
        }
        FunctionKind::Chaser(chaser) => write(StepsFields::of_chaser(show, tempo, chaser)),
        FunctionKind::Sequence(sequence) => write(StepsFields::of_sequence(show, tempo, sequence)),
        FunctionKind::Efx(efx) => write(EfxFields::of(show, efx)),
        FunctionKind::Matrix(matrix) => write(MatrixFields::of(show, matrix)),
        FunctionKind::Audio(audio) => write(AudioFields {
            file: Some(audio.file.clone()),
            device: Some(audio.device.clone()),
            volume: Some(audio.volume),
            loops: Some(audio.loops),
        }),
        FunctionKind::Video(video) => write(VideoFields {
            source: Some(video.source.clone()),
            loops: Some(video.loops),
            screen: Some(video.view.screen.saturating_add(1)),
            full_screen: Some(video.view.full_screen),
        }),
        FunctionKind::Script(script) => write(ScriptFields { text: Some(script.text().into()) }),
        FunctionKind::Timeline(_) => Value::Null,
    };
    if let (Value::Object(fields), Value::Object(mut own)) = (&mut fields, own) {
        fields.append(&mut own);
    }
    fields
}
