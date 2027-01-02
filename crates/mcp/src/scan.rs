//! Shows agents the scan of the room, and finds places in it from what they mark in the pictures.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use image::ExtendedColorType;
use image::codecs::jpeg::JpegEncoder;
use qlcrs_api::Snapshot;
use qlcrs_core::{Fixture, FixtureId, Part, RoomScan, Show};
use qlcrs_stage::{
    Camera, Fit, Pose, Scan, Side, TOO_NEAR, Vector, body_size, corner, crossing, stage_size,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::items::{Fields, surface};
use crate::link::Link;
use crate::names::{Kind, Label, find};
use crate::values::{parse, to_thousandth};

/// Agents make larger pictures smaller before they look at them, and then mark other pixels.
const SIZE: [usize; 2] = [1024, 768];
const QUALITY: u8 = 85;
/// More shows only noise.
const MOST_BRIGHTER: f32 = 4.0;
/// An agent marks things in what it saw last.
const MOST_PICTURES: usize = 50;
/// In metres. Lines that miss each other by more do not show the same thing.
const MOST_MISSED: f32 = 0.15;

/// What was read of the scan, and the pictures that the agent has.
#[derive(Default)]
pub struct Room {
    known: Option<(Source, Scan)>,
    pictures: VecDeque<Picture>,
    last: u32,
}

/// A file as it was when it was read.
#[derive(Clone, PartialEq)]
struct Source {
    path: PathBuf,
    size: u64,
    changed: Option<SystemTime>,
}

struct Picture {
    number: u32,
    camera: Camera,
    /// The places change with both.
    scan: RoomScan,
    source: Source,
}

impl Source {
    fn of(now: &Snapshot, scan: &RoomScan) -> Result<Self, String> {
        let path = now.folder.as_deref().unwrap_or(Path::new("")).join(&scan.file);
        let about = std::fs::metadata(&path).map_err(|error| failed(&path, &error))?;
        // To open a pipe would wait for ever.
        if !about.is_file() {
            return Err(format!("{} is no file.", name_of(&path)));
        }
        Ok(Self { size: about.len(), changed: about.modified().ok(), path })
    }
}

fn failed(path: &Path, error: &std::io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => format!("The file {} is not there.", name_of(path)),
        _ => format!("The file {} cannot be read: {error}", name_of(path)),
    }
}

/// In metres, as the place of a fixture.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    from_left: f64,
    from_back: f64,
    height: f64,
}

impl Point {
    pub fn of(Vector { x, y, z }: Vector) -> Self {
        let [from_left, height, from_back] = [x, y, z].map(to_thousandth);
        Self { from_left, from_back, height }
    }

    pub fn vector(self) -> Vector {
        Vector::new(self.from_left as f32, self.height as f32, self.from_back as f32)
    }
}

/// What light goes to: the middle of a surface, or a place.
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "expected the name of a surface, or `from_left`, `from_back` and `height`"
)]
pub enum Target {
    Surface(String),
    Place(Point),
}

impl Target {
    pub fn place(&self, show: &Show) -> Result<Vector, String> {
        let name = match self {
            Self::Place(point) => return Ok(point.vector()),
            Self::Surface(name) => name,
        };
        let Part::Surface(name) = find(show, &BTreeSet::new(), name, &[Kind::Surface])? else {
            unreachable!("only surfaces were looked for")
        };
        surface::middle(show, &name).ok_or_else(|| format!("The surface {name} has no size."))
    }
}

impl Room {
    fn read(&mut self, source: &Source) -> Result<&Scan, String> {
        let known = match self.known.take().filter(|(known, _)| known == source) {
            Some(known) => known,
            None => {
                let path = &source.path;
                let file = File::open(path).map_err(|error| failed(path, &error))?;
                let scan = Scan::read(file)
                    .map_err(|error| format!("{} cannot be read. {error}", name_of(path)))?;
                (source.clone(), scan)
            }
        };
        Ok(&self.known.insert(known).1)
    }

    fn remember(&mut self, camera: Camera, scan: RoomScan, source: Source) -> u32 {
        self.last += 1;
        self.pictures.push_back(Picture { number: self.last, camera, scan, source });
        if self.pictures.len() > MOST_PICTURES {
            self.pictures.pop_front();
        }
        self.last
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

pub fn scan_of(show: &Show) -> Result<&RoomScan, String> {
    show.scan.as_ref().ok_or_else(|| {
        "The show has no scan of the room. The user can open one in the 3D view.".into()
    })
}

pub fn fit_of(scan: &RoomScan) -> Result<Fit, String> {
    Fit::new(scan).ok_or_else(|| "The scan has no size or direction.".into())
}

/// How large the body is, in metres.
fn size_of(show: &Show, fixture: &Fixture) -> Vector {
    let def = show.definitions.get(&fixture.def);
    Vector::from(body_size(def.map(|def| &**def), &fixture.mode)) * 0.001
}

/// Where the middles of the fixtures are that have a place in the picture.
fn fixtures_in(now: &Snapshot, camera: &Camera) -> BTreeMap<String, [f64; 2]> {
    let show = &now.show;
    let places = show.places.iter().filter_map(|(id, places)| {
        let place = places.iter().find(|place| place.is_own())?;
        let size = size_of(show, show.fixtures.get(id)?);
        let middle = corner(&show.stage, place, size) + size * 0.5;
        let [x, y] = camera.project(middle, sides())?;
        let is_inside = (0.0..sides()[0]).contains(&x) && (0.0..sides()[1]).contains(&y);
        is_inside.then(|| (Label(show, &Part::Fixture(*id)).to_string(), [x, y].map(to_tenth)))
    });
    places.collect()
}

/// The corners of each surface that is in front of the camera, also those beside the picture.
fn surfaces_in(show: &Show, fit: &Fit, camera: &Camera) -> BTreeMap<String, Vec<[f64; 2]>> {
    let surfaces = show.surfaces.iter().filter_map(|(name, surface)| {
        let corners = surface.corners.iter().map(|corner| {
            let pixel = camera.project(fit.to_stage(Vector::from(*corner)), sides())?;
            Some(pixel.map(to_tenth))
        });
        Some((
            Label(show, &Part::Surface(name.clone())).to_string(),
            corners.collect::<Option<_>>()?,
        ))
    });
    surfaces.collect()
}

fn to_tenth(pixel: f32) -> f64 {
    (f64::from(pixel) * 10.0).round() / 10.0
}

fn sides() -> [f32; 2] {
    SIZE.map(|side| side as f32)
}

/// Rooms with stage light are often dark, and a black lamp on a dark ceiling is easy to miss.
fn brighten(colours: &mut [[u8; 3]]) {
    let mut number = [0; 256];
    colours.iter().for_each(|it| number[usize::from(it[0].max(it[1]).max(it[2]))] += 1);
    // A few lamps that are on do not count.
    let mut left = colours.len() / 50;
    let brightest = (1..256_u16).rev().find(|&value| {
        let here = number[usize::from(value)];
        left = left.saturating_sub(here);
        left == 0 && here > 0
    });
    let Some(brightest) = brightest else { return };
    let times = (230.0 / f32::from(brightest)).clamp(1.0, MOST_BRIGHTER);
    colours.as_flattened_mut().iter_mut().for_each(|it| *it = (f32::from(*it) * times) as u8);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    from: Option<Point>,
    at: Option<Point>,
}

/// Returns a JPEG in base64, too.
pub fn look_at_scan(link: &mut Link, arguments: Fields) -> Result<(Value, String), String> {
    let Look { from, at } = parse(arguments)?;
    let now = link.connect()?.now().clone();
    let scan = scan_of(&now.show)?;
    let camera = match (from, at) {
        (None, None) => {
            let [width, height] = sides();
            Camera::seeing(stage_size(&now.show.stage), Side::Audience, width / height)
        }
        (Some(from), Some(at)) => {
            let (from, at) = (from.vector(), at.vector());
            let far = (from - at).length();
            if !(0.01..1e4).contains(&far) {
                return Err("`from` and `at` have to be different places in the room.".into());
            }
            Camera::between(from, at)
        }
        _ => return Err("Give both `from` and `at`, or none of them.".into()),
    };
    let fit = fit_of(scan)?;
    let source = Source::of(&now, scan)?;
    let read = link.room.read(&source)?;
    let room = read.room(&fit).map(|corners| corners.map(Point::of));
    let mut picture = read.draw(&fit, &camera, SIZE);
    brighten(&mut picture.colours);
    let mut file = Vec::new();
    let [width, height] = SIZE.map(|side| side as u32);
    JpegEncoder::new_with_quality(&mut file, QUALITY)
        .encode(picture.colours.as_flattened(), width, height, ExtendedColorType::Rgb8)
        .map_err(|error| error.to_string())?;
    let number = link.room.remember(camera, scan.clone(), source);
    let answer = json!({
        "picture": number,
        "size": SIZE,
        "from": Point::of(camera.ray(sides().map(|side| side / 2.0), sides()).from),
        "at": Point::of(camera.at),
        "room": room,
        "fixtures": fixtures_in(&now, &camera),
        "surfaces": surfaces_in(&now.show, &fit, &camera),
    });
    Ok((answer, BASE64_STANDARD.encode(file)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rough {
    corners: Vec<Point>,
}

/// Lays rough corners onto what was scanned there.
pub fn measure_surface(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Rough { corners } = parse(arguments)?;
    let now = link.connect()?.now().clone();
    let scan = scan_of(&now.show)?;
    let fit = fit_of(scan)?;
    let source = Source::of(&now, scan)?;
    let corners: Vec<_> = corners.into_iter().map(Point::vector).collect();
    let flat = link.room.read(&source)?.flat(&fit, &corners).ok_or(
        "Hardly anything flat was scanned there. The corners may be up to 0.3 m off, and have to go around the \
         surface in their order. Look at the place with `look_at_scan`.",
    )?;
    Ok(json!({
        "corners": flat.corners.into_iter().map(Point::of).collect::<Vec<_>>(),
        "missed_by": to_thousandth(flat.missed),
        "covered": (f64::from(flat.covered) * 100.0).round() / 100.0,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Locate {
    marks: Vec<Mark>,
    fixture: Option<String>,
    points_at: Option<Target>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    picture: u32,
    x: f32,
    y: f32,
}

pub fn locate(link: &mut Link, arguments: Fields) -> Result<Value, String> {
    let Locate { marks, fixture, points_at } = parse(arguments)?;
    let now = link.connect()?.now().clone();
    let show = &now.show;
    let scan = scan_of(show)?;
    let source = Source::of(&now, scan)?;
    let mut rays = Vec::new();
    for Mark { picture, x, y } in marks {
        let known = link.room.pictures.iter().find(|it| it.number == picture);
        let known = known.ok_or_else(|| {
            format!("Picture {picture} is not known any more. Take it again with `look_at_scan`.")
        })?;
        if known.scan != *scan || known.source != source {
            return Err(format!(
                "The scan was changed since picture {picture}. Take new ones with `look_at_scan`."
            ));
        }
        if !(0.0..=sides()[0]).contains(&x) || !(0.0..=sides()[1]).contains(&y) {
            return Err(format!("{x}, {y} is outside of picture {picture}."));
        }
        rays.push(known.camera.ray([x, y], sides()));
    }
    // Lines from nearly the same place meet at the camera, where nothing is drawn, or behind it.
    let is_seen =
        |place: &Vector| rays.iter().all(|ray| (*place - ray.from).dot(ray.way) >= TOO_NEAR);
    let (place, missed) = crossing(&rays).filter(|(place, _)| is_seen(place)).ok_or(
        "The marks do not meet in front of the cameras. Mark the same thing in two or more pictures that are taken \
         from clearly different places.",
    )?;
    if missed > MOST_MISSED {
        return Err(format!(
            "The marks do not show the same thing: their lines of sight miss each other by {} m.",
            to_thousandth(missed)
        ));
    }
    let mut answer = json!({ "at": Point::of(place), "missed_by": to_thousandth(missed) });
    if let Some(name) = fixture {
        let Part::Fixture(id) = find(show, &BTreeSet::new(), &name, &[Kind::Fixture])? else {
            return Err(format!("{name} is no fixture."));
        };
        let points_at = points_at.map(|at| at.place(show)).transpose()?;
        answer["place"] = place_of(show, id, place, points_at)?;
    } else if points_at.is_some() {
        return Err("`points_at` needs a `fixture`.".into());
    }
    Ok(answer)
}

/// As `edit` takes it, for a fixture with its middle there.
fn place_of(
    show: &Show,
    id: FixtureId,
    middle: Vector,
    points_at: Option<Vector>,
) -> Result<Value, String> {
    let from = middle - size_of(show, &show.fixtures[&id]) * 0.5;
    let mut place = json!(Point::of(from));
    if let Some(at) = points_at {
        let way = at - middle;
        if way.length() < 0.01 {
            return Err("`points_at` is where the fixture itself is.".into());
        }
        let [tilted, turned, rolled] = Pose::pointing(way.unit()).rotation();
        place["tilted"] = to_thousandth(tilted).into();
        place["turned"] = to_thousandth(turned).into();
        place["rolled"] = to_thousandth(rolled).into();
    }
    Ok(place)
}
