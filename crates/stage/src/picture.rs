//! Calculates the light of each pixel.
//!
//! It runs on the processor, so that it looks the same on every computer and needs no driver. The beams are drawn
//! at half the size, because light in haze has no sharp edges.

use std::num::NonZero;
use std::ops::Range;
use std::sync::Arc;

use crate::camera::{Camera, Ray, View};
use crate::solid::{Hit, Shape, Solid};
use crate::{ScanPicture, Vector, Wall, stage_size};
use qlcrs_core::StagePlan;

type Light = [f32; 3];

/// How often a beam is looked at on the way through it.
const STEPS: usize = 8;
/// Beams end there if nothing is in their way.
const REACH: f32 = 30.0;
/// The darkest ground, so that the floor can be told from nothing.
const NIGHT: f32 = 0.006;
const FLOOR: f32 = 0.35;
const LINE: f32 = 0.9;
/// How bright the spot of a beam is, and the light in the haze. They only set the exposure.
const SPOT: f32 = 0.55;
const HAZE: f32 = 0.16;
/// How bright what was scanned is in the full light of the room. It then looks about as in the scan.
const SCANNED: f32 = 1.3;
/// A scan is not exact. A fixture that is not farther behind it than this is still in front, in metres.
const FUZZY: f32 = 0.5;
/// So far from a surface, something still is on it, in metres. Nobody measures more exactly.
const ON: f32 = 0.05;
/// A surface so close to a lamp is what the lamp hangs on.
const MOUNT: f32 = 0.3;
/// How many pixels wide the edge of a surface is, and how bright what is inside.
const EDGE: f32 = 1.5;
const INSIDE: f32 = 0.06;
/// The same for the one that somebody points at.
const MARKED: f32 = 0.35;
const GRID: Light = [0.1, 0.28, 0.4];
const UP: Vector = Vector::new(0.0, 1.0, 0.0);
/// Where the light comes from that is seen in smooth surfaces.
const SHINE: Vector = Vector::new(-0.36, 0.64, 0.68);

/// Parts of a fixture that move together.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub solid: Arc<Solid>,
    /// Where the 0 of the solid is, and where its X, Y and Z point.
    pub at: Vector,
    pub axes: [Vector; 3],
    /// What comes out of each head of the fixture, for the glass.
    pub lights: Arc<[Light]>,
}

/// Light that leaves a lens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub from: Vector,
    /// With a length of 1.
    pub way: Vector,
    /// The whole angle in degrees.
    pub angle: f32,
    /// The radius of the lens.
    pub lens: f32,
    pub light: Light,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub plan: StagePlan,
    pub bodies: Vec<Body>,
    pub beams: Vec<Beam>,
    /// The light in the room without the fixtures, from 0 to 1.
    pub room: f32,
    /// How much of the beams is seen in the air, from 0 to 1.
    pub haze: f32,
    /// Where light ends in the scanned room.
    pub walls: Vec<Wall>,
    /// Whether the edges of the walls are seen.
    pub has_edges: bool,
    /// The wall that somebody points at in a list. It is seen in any case, and more than the others.
    pub marked: Option<usize>,
    /// Whether the grid of the floor is seen through a scanned room, to put that in its place.
    pub has_grid: bool,
}

/// A beam as an endless cone.
struct Cone<'a> {
    tip: Vector,
    way: Vector,
    /// The tangent of half the angle.
    slope: f32,
    /// From the tip, where the lens is and where the light ends.
    near: f32,
    far: f32,
    light: Light,
    /// What can be in its way, and how far its tip is from each.
    walls: Vec<(&'a Wall, f32)>,
}

/// What is seen at a pixel without the haze.
#[derive(Clone, Copy)]
struct Surface {
    far: f32,
    light: Light,
}

fn add(light: &mut Light, more: Light, by: f32) {
    for (part, more) in light.iter_mut().zip(more) {
        *part += more * by;
    }
}

impl Body {
    fn turn(&self, way: Vector) -> Vector {
        self.axes[0] * way.x + self.axes[1] * way.y + self.axes[2] * way.z
    }

    pub fn middle(&self) -> Vector {
        self.at + self.turn(self.solid.middle())
    }

    /// What of it the ray hits first.
    fn hit(&self, ray: &Ray) -> Option<Hit> {
        let own = |way: Vector| {
            let [x, y, z] = self.axes.map(|axis| way.dot(axis));
            Vector::new(x, y, z)
        };
        let ray = Ray { from: own(ray.from - self.at), way: own(ray.way) };
        let (middle, half) = (self.solid.middle(), self.solid.half());
        let sides = [
            (ray.from.x - middle.x, ray.way.x, half.x),
            (ray.from.y - middle.y, ray.way.y, half.y),
            (ray.from.z - middle.z, ray.way.z, half.z),
        ];
        let (mut enters, mut leaves) = (0.0_f32, f32::MAX);
        for (at, way, half) in sides {
            if way.abs() < 1e-6 {
                if at.abs() > half {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-half - at) / way, (half - at) / way);
            enters = enters.max(a.min(b));
            leaves = leaves.min(a.max(b));
        }
        (enters < leaves).then(|| self.solid.hit(&ray, enters, leaves)).flatten()
    }

    /// The corners of the box around it.
    pub fn corners(&self) -> [Vector; 8] {
        let half = self.solid.half();
        std::array::from_fn(|corner| {
            let side = |bit: usize, half: f32| if corner & bit == 0 { -half } else { half };
            self.middle()
                + self.turn(Vector::new(side(1, half.x), side(2, half.y), side(4, half.z)))
        })
    }
}

impl<'a> Cone<'a> {
    fn new(beam: &Beam, walls: &'a [Wall]) -> Self {
        let slope = (beam.angle.clamp(1.0, 170.0) / 2.0).to_radians().tan();
        let near = beam.lens.max(0.01) / slope;
        // To where even its highest edge has reached the floor.
        let [side, up] = beam.way.across();
        let edge = |turn: u8| {
            let (sin, cos) = (f32::from(turn) * std::f32::consts::FRAC_PI_4).sin_cos();
            beam.way + (side * cos + up * sin) * slope
        };
        let falls = (0..8).map(|turn| edge(turn).y).fold(f32::MIN, f32::max);
        let tip = beam.from - beam.way * near;
        let floor = if falls < 0.0 { tip.y / -falls } else { f32::MAX };
        let far = floor.clamp(near + 0.01, near + REACH);
        let walls = walls.iter().filter(|wall| wall.is_in_cone(tip, beam.way, slope));
        let walls = walls.map(|wall| (wall, wall.off(tip))).collect();
        Self { tip, way: beam.way, slope, near, far, light: beam.light, walls }
    }

    /// Whether a wall is between the lamp and the point. Nothing counts that is nearer to the point than `but`.
    fn is_hidden(&self, point: Vector, but: f32) -> bool {
        let way = point - self.tip;
        // As parts of the way.
        let first = (self.near + MOUNT) / way.dot(self.way);
        let last = 1.0 - but / way.length();
        self.walls.iter().any(|(wall, off)| {
            let part = off / (off - wall.off(point));
            part > first && part < last && wall.has(wall.place(self.tip + way * part))
        })
    }

    /// The light that falls on a flat piece there, and not on what is behind something.
    fn falls(&self, point: Vector, side: Vector, but: f32) -> f32 {
        let share = self.at(point) * -self.way.dot(side);
        if share > 0.0 && !self.is_hidden(point, but) { share } else { 0.0 }
    }

    /// The share of its light that falls on a piece of its round there.
    fn at(&self, point: Vector) -> f32 {
        let way = point - self.tip;
        let along = way.dot(self.way);
        if along < self.near {
            return 0.0;
        }
        let radius = (along * self.slope).powi(2);
        let off = (way.dot(way) - along * along) / radius;
        if off >= 1.0 { 0.0 } else { (1.0 - off).powi(2) / radius }
    }

    /// Between which distances the ray is inside.
    fn through(&self, ray: &Ray) -> Option<Range<f32>> {
        let from = ray.from - self.tip;
        let (along, way) = (from.dot(self.way), ray.way.dot(self.way));
        let widens = 1.0 + self.slope * self.slope;
        // Inside is where along² * widens > distance² from the tip.
        let a = way * way * widens - 1.0;
        let b = along * way * widens - from.dot(ray.way);
        let c = along * along * widens - from.dot(from);
        // Where it is between lens and end.
        let ends = [self.near, self.far].map(|at| (at - along) / way);
        let (mut enters, mut leaves) = if way.abs() > 1e-5 {
            (ends[0].min(ends[1]), ends[0].max(ends[1]))
        } else if (self.near..self.far).contains(&along) {
            (0.0, f32::MAX)
        } else {
            return None;
        };
        let root = b * b - a * c;
        if root >= 0.0 && a.abs() > 1e-6 {
            let root = root.sqrt();
            let (one, two) = ((-b - root) / a, (-b + root) / a);
            let (first, last) = (one.min(two), one.max(two));
            if a < 0.0 {
                (enters, leaves) = (enters.max(first), leaves.min(last));
            } else if along + last * way >= 0.0 && along + first * way < 0.0 {
                // The first one is on the other side of the tip.
                if way > 0.0 { enters = enters.max(last) } else { leaves = leaves.min(last) }
            } else if way > 0.0 {
                enters = enters.max(last);
            } else {
                leaves = leaves.min(first);
            }
        } else if a < 0.0 {
            return None;
        }
        let enters = enters.max(0.0);
        (leaves > enters).then_some(enters..leaves)
    }

    /// The light in the haze on the way to what the pixel shows.
    fn glow(&self, ray: &Ray, until: f32) -> f32 {
        let Some(Range { start, end }) = self.through(ray) else { return 0.0 };
        let end = end.min(until);
        if end <= start {
            return 0.0;
        }
        let step = (end - start) / STEPS as f32;
        let all = (0..STEPS).map(|it| {
            let point = ray.at(start + (it as f32 + 0.5) * step);
            let share = self.at(point);
            if share > 0.0 && !self.is_hidden(point, 0.0) { share } else { 0.0 }
        });
        all.sum::<f32>() * step
    }

    /// The part of a picture where it can be seen.
    fn area(&self, view: &View, [width, height]: [usize; 2]) -> [Range<usize>; 2] {
        let [side, up] = self.way.across();
        let mut edges = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for at in [self.near, self.far] {
            for turn in 0..16_u8 {
                let (sin, cos) = (f32::from(turn) * std::f32::consts::FRAC_PI_8).sin_cos();
                // A little more, because the circle goes past its corners.
                let radius = at * self.slope * 1.03;
                let point = self.tip + self.way * at + (side * cos + up * sin) * radius;
                let Some([x, y]) = view.project(point) else { return [0..width, 0..height] };
                edges = [edges[0].min(x), edges[1].min(y), edges[2].max(x), edges[3].max(y)];
            }
        }
        within(edges, [width, height])
    }
}

/// Whole pixels, and only those of the picture.
fn within([left, top, right, bottom]: [f32; 4], [width, height]: [usize; 2]) -> [Range<usize>; 2] {
    // Casting takes what is left of the picture for 0.
    let range = |from: f32, to: f32, all: usize| {
        let from = (from.floor() as usize).min(all);
        from..((to.ceil() as usize).saturating_add(1)).clamp(from, all)
    };
    [range(left, right, width), range(top, bottom, height)]
}

/// Lines of the grid look equally thin near and far.
fn on_line(at: f32, cell: f32, pixel: f32) -> f32 {
    let off = (at / cell - (at / cell).round()).abs() * cell;
    (1.5 - off / pixel.max(0.002)).clamp(0.0, 1.0)
}

impl Scene {
    /// The lines on the floor of the stage, from 0 to 1. `off` is how far the point is from the stage.
    fn line(&self, ray: &Ray, point: Vector, off: f32, pixel: f32) -> f32 {
        if off > 0.0 {
            return 0.0;
        }
        let cell = if self.plan.is_in_feet { 0.3048 } else { 1.0 };
        let width = pixel * (point - ray.from).length() / -ray.way.y.min(-0.15);
        on_line(point.x, cell, width).max(on_line(point.z, cell, width))
    }

    /// How far a point of the floor is from the stage.
    fn off(&self, point: Vector) -> f32 {
        let size = stage_size(&self.plan);
        let past = |at: f32, size: f32| (-at).max(at - size).max(0.0);
        past(point.x, size.x).hypot(past(point.z, size.z))
    }

    /// What was scanned, in the light of the room and of the fixtures. Where the scan has nothing, it is dark.
    fn scanned(
        &self,
        cones: &[Cone],
        ray: &Ray,
        seen: Option<(Light, [f32; 2])>,
        pixel: f32,
    ) -> Surface {
        let (colour, [far, ends]) = seen.unwrap_or(([0.0; 3], [f32::INFINITY; 2]));
        // The scan looks soft where the surface is flat, and often a veil hangs in front of it.
        let on = self.walls.iter().filter_map(|wall| Some((wall.hit(ray)?, wall.side)));
        let on = on.filter(|(at, _)| far - FUZZY < *at && *at < ends + FUZZY);
        let wall = on.min_by(|(a, _), (b, _)| (a - ends).abs().total_cmp(&(b - ends).abs()));
        let far = wall.map_or(far, |(at, _)| at);
        let mut light = [NIGHT + self.room * SCANNED; 3];
        if far.is_finite() {
            let point = ray.at(far);
            for cone in cones {
                let share = match wall {
                    // Towards the camera.
                    Some((_, side)) => {
                        cone.falls(point, if side.dot(ray.way) > 0.0 { -side } else { side }, ON)
                    }
                    // Which way it looks is not known, and only roughly where it is.
                    None if cone.at(point) > 0.0 && cone.is_hidden(point, FUZZY) => 0.0,
                    None => cone.at(point),
                };
                add(&mut light, cone.light, share * SPOT);
            }
        }
        for (light, colour) in light.iter_mut().zip(colour) {
            *light *= colour;
        }
        let floor = ray.meets(Vector::default(), UP).filter(|_| self.has_grid && ray.way.y < 0.0);
        if let Some(point) = floor.map(|far| ray.at(far)) {
            add(&mut light, GRID, self.line(ray, point, self.off(point), pixel));
        }
        if self.has_edges || self.marked.is_some() {
            for (at, wall) in self.walls.iter().enumerate() {
                let is_marked = self.marked == Some(at);
                let Some(far) = wall.hit(ray).filter(|_| self.has_edges || is_marked) else {
                    continue;
                };
                let wide = pixel * far / wall.side.dot(ray.way).abs().max(0.15);
                let edge = (EDGE - wall.to_edge(wall.place(ray.at(far))) / wide).clamp(0.0, 1.0);
                add(&mut light, GRID, edge.max(if is_marked { MARKED } else { INSIDE }));
            }
        }
        Surface { far, light }
    }

    /// The floor and its light, or nothing above the horizon.
    fn floor(&self, cones: &[Cone], ray: &Ray, pixel: f32) -> Surface {
        let Some(far) = ray.meets(Vector::default(), UP).filter(|_| ray.way.y < 0.0) else {
            return Surface { far: f32::MAX, light: [0.0; 3] };
        };
        let point = ray.at(far);
        let off = self.off(point);
        let mut light = [NIGHT + self.room * 0.16; 3];
        for cone in cones {
            let falls = -cone.way.y;
            if falls > 0.0 {
                add(&mut light, cone.light, cone.at(point) * falls * SPOT);
            }
        }
        // The floor goes on around the stage, and fades away.
        let size = stage_size(&self.plan);
        let mut shade = FLOOR * (1.0 - off / (size.x + size.z)).clamp(0.0, 1.0);
        let line = self.line(ray, point, off, pixel);
        add(&mut light, [1.0; 3], line * 0.05);
        shade += (LINE - FLOOR) * line * 0.35;
        Surface { far, light: light.map(|part| part * shade) }
    }

    fn body(&self, cones: &[Cone], body: &Body, ray: &Ray, hit: &Hit) -> Light {
        let (point, side) = (ray.at(hit.far), body.turn(hit.side));
        let part = body.solid.part(hit.part);
        let own = part.head.and_then(|head| body.lights.get(head)).copied().unwrap_or_default();
        // A little light from above and the front shows the shape, also of what is black.
        let shape = 0.55 + 0.3 * side.y + 0.15 * side.z + 0.1 * side.x;
        let around = (0.07 + self.room * 0.3) * shape;
        let colour = body.solid.colour(hit).map(|part| 0.2 + part * 1.6);
        let mut light = colour.map(|part| part * around);
        for cone in cones {
            let falls = cone.falls(point, side, ON);
            if falls > 0.0 {
                let shines = (falls * SPOT).min(4.0) * 0.3;
                for (light, (cone, colour)) in light.iter_mut().zip(cone.light.iter().zip(colour)) {
                    *light += cone * colour * shines;
                }
            }
        }
        // Where the light of the room is seen in the surface.
        let mirrored = ray.way - side * (2.0 * ray.way.dot(side));
        let shine = mirrored.dot(SHINE).max(0.0).powi(24) * (0.02 + self.room * 0.3);
        let is_lit = own.iter().any(|part| *part > 0.002);
        add(&mut light, [1.0; 3], if is_lit { 0.0 } else { shine });
        add(&mut light, own, if matches!(part.shape, Shape::Glass { .. }) { 1.6 } else { 0.7 });
        light
    }
}

/// Cuts a picture into bands, and lets a thread fill each.
pub(crate) fn in_bands<T: Send>(
    picture: &mut [T],
    width: usize,
    fill: impl Fn(usize, &mut [T]) + Sync,
) {
    with_threads(all_threads(), picture, width, fill);
}

/// One stays free for the program that sends the light.
pub(crate) fn all_threads() -> usize {
    let threads = std::thread::available_parallelism().map_or(1, NonZero::get);
    (threads - 1).clamp(1, 8)
}

pub(crate) fn with_threads<T: Send>(
    threads: usize,
    picture: &mut [T],
    width: usize,
    fill: impl Fn(usize, &mut [T]) + Sync,
) {
    // Short ones, because most light is often in one part of the picture.
    let rows = (picture.len() / width).div_ceil(threads * 4).max(1);
    let bands = std::sync::Mutex::new(picture.chunks_mut(rows * width).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let next = bands.lock().ok().and_then(|mut bands| bands.next());
                    let Some((band, pixels)) = next else { return };
                    fill(band * rows, pixels);
                }
            });
        }
    });
}

/// Brighter light gets less steps, but keeps its colour: a strong red stays red instead of turning white.
fn expose(light: Light) -> [u8; 3] {
    let most = light.into_iter().fold(0.0, f32::max);
    let by = if most > 0.0 { (1.0 - (-most * 1.6).exp()) / most } else { 0.0 };
    // Casting stops at 255.
    light.map(|part| ((part * by).powf(1.0 / 2.2) * 255.0 + 0.5) as u8)
}

/// Four bytes for each pixel: blue, green, red and 255, as GPUI wants them.
///
/// `room` is what the same camera sees of a scanned room, in any size. Without one there is only a floor.
pub fn draw(
    scene: &Scene,
    room: Option<&ScanPicture>,
    camera: &Camera,
    [width, height]: [usize; 2],
) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let sides = [width as f32, height as f32];
    let view = camera.view(sides);
    let is_lit = |beam: &&Beam| beam.light.iter().any(|part| *part > 0.002);
    let cones: Vec<Cone> =
        scene.beams.iter().filter(is_lit).map(|beam| Cone::new(beam, &scene.walls)).collect();
    let pixel = (view.way([0.5, 0.5]) - view.way([1.5, 0.5])).length();
    let bodies: Vec<_> = scene
        .bodies
        .iter()
        .filter_map(|body| {
            let mut edges = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for corner in body.corners() {
                let [x, y] = view.project(corner)?;
                edges = [edges[0].min(x), edges[1].min(y), edges[2].max(x), edges[3].max(y)];
            }
            Some((body, within(edges, [width, height])))
        })
        .collect();

    let mut surfaces = vec![Surface { far: f32::MAX, light: [0.0; 3] }; width * height];
    in_bands(&mut surfaces, width, |first, pixels| {
        for (row, pixels) in (first..).zip(pixels.chunks_mut(width)) {
            let near: Vec<_> = bodies.iter().filter(|(_, [_, rows])| rows.contains(&row)).collect();
            for (column, surface) in pixels.iter_mut().enumerate() {
                let way = view.way([column as f32 + 0.5, row as f32 + 0.5]);
                let ray = Ray { from: view.from, way };
                let hits = near.iter().filter(|(_, [columns, _])| columns.contains(&column));
                let hits = hits.filter_map(|(body, _)| Some((body, body.hit(&ray)?)));
                let first = hits.min_by(|(_, a), (_, b)| a.far.total_cmp(&b.far));
                let seen = room.and_then(|room| {
                    let part = [(column as f32 + 0.5) / sides[0], (row as f32 + 0.5) / sides[1]];
                    room.at(part, way.dot(view.forward))
                });
                let is_hidden =
                    |far: f32| seen.is_some_and(|(_, [before, _])| before + FUZZY < far);
                *surface = match first.filter(|(_, hit)| !is_hidden(hit.far)) {
                    Some((body, hit)) => {
                        Surface { far: hit.far, light: scene.body(&cones, body, &ray, &hit) }
                    }
                    None if room.is_some() => scene.scanned(&cones, &ray, seen, pixel),
                    None => scene.floor(&cones, &ray, pixel),
                };
            }
        }
    });

    let half = [width.div_ceil(2), height.div_ceil(2)];
    let small = camera.view([sides[0] / 2.0, sides[1] / 2.0]);
    let areas: Vec<_> = cones.iter().map(|cone| (cone, cone.area(&small, half))).collect();
    let mut air = vec![[0.0; 3]; half[0] * half[1]];
    if scene.haze > 0.0 {
        in_bands(&mut air, half[0], |first, pixels| {
            for (row, pixels) in (first..).zip(pixels.chunks_mut(half[0])) {
                for (cone, [columns, rows]) in &areas {
                    if !rows.contains(&row) {
                        continue;
                    }
                    for column in columns.clone() {
                        let way = small.way([column as f32 + 0.5, row as f32 + 0.5]);
                        let ray = Ray { from: small.from, way };
                        let behind = surfaces
                            [(row * 2).min(height - 1) * width + (column * 2).min(width - 1)];
                        let glow = cone.glow(&ray, behind.far);
                        add(&mut pixels[column], cone.light, glow * scene.haze * HAZE);
                    }
                }
            }
        });
    }

    let mut picture = vec![0; width * height * 4];
    in_bands(&mut picture, width * 4, |first, bytes| {
        for (row, bytes) in (first..).zip(bytes.chunks_mut(width * 4)) {
            let (above, down) = between(row, half[1]);
            for (column, bytes) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (left, right) = between(column, half[0]);
                let mut light = surfaces[row * width + column].light;
                for (row, share) in [(above, 1.0 - down), ((above + 1).min(half[1] - 1), down)] {
                    add(&mut light, air[row * half[0] + left], share * (1.0 - right));
                    let next = (left + 1).min(half[0] - 1);
                    add(&mut light, air[row * half[0] + next], share * right);
                }
                let [red, green, blue] = expose(light);
                bytes.copy_from_slice(&[blue, green, red, u8::MAX]);
            }
        }
    });
    picture
}

/// The pixel of the small picture before this one, and how far it is to the next.
fn between(at: usize, all: usize) -> (usize, f32) {
    let place = ((at as f32 + 0.5) / 2.0 - 0.5).max(0.0);
    let before = (place as usize).min(all - 1);
    (before, place - before as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::Part;
    use crate::{Fit, Scan, Side};
    use qlcrs_core::RoomScan;

    const SIZE: [usize; 2] = [200, 150];
    const STAGE: [f32; 2] = [200.0, 150.0];

    fn shining(from: [f32; 3], way: [f32; 3], light: Light) -> Scene {
        let way = Vector::from(way).unit();
        let beam = Beam { from: from.into(), way, angle: 15.0, lens: 0.1, light };
        let plan = StagePlan { size: [8, 4, 6], ..StagePlan::default() };
        Scene { plan, beams: vec![beam], haze: 0.5, ..Scene::default() }
    }

    fn camera(side: Side) -> Camera {
        Camera::seeing(Vector::new(8.0, 4.0, 6.0), side, STAGE[0] / STAGE[1])
    }

    /// Red, green and blue at a point of the stage.
    fn at(scene: &Scene, camera: &Camera, point: [f32; 3]) -> [u8; 3] {
        let [x, y] = camera.project(point.into(), STAGE).unwrap().map(|it| it as usize);
        let picture = draw(scene, None, camera, SIZE);
        let pixel = (y * SIZE[0] + x) * 4;
        [picture[pixel + 2], picture[pixel + 1], picture[pixel]]
    }

    #[test]
    fn a_beam_is_seen_on_its_way_and_on_the_floor() {
        // From 4 m above the middle, 2 m to the right on the way down.
        let scene = shining([4.0, 4.0, 3.0], [0.5, -1.0, 0.0], [0.0, 1.0, 0.0]);
        for side in [Side::Audience, Side::Side, Side::FromStage, Side::Top] {
            let camera = camera(side);
            let [red, green, blue] = at(&scene, &camera, [6.0, 0.0, 3.0]);
            assert!(
                green > 120 && red < 60 && blue < 60,
                "floor from {side:?}: {red} {green} {blue}"
            );
        }
        let camera = camera(Side::Audience);
        assert!(at(&scene, &camera, [5.0, 2.0, 3.0])[1] > 60, "in the air");
        assert!(at(&scene, &camera, [3.0, 2.0, 3.0])[1] < 40, "beside it");
        let clear = Scene { haze: 0.0, ..scene };
        assert!(at(&clear, &camera, [5.0, 2.0, 3.0])[1] < 40, "without haze");
    }

    /// A flat piece of 1 m that looks to the audience.
    fn block(middle: Vector, colour: Light) -> Body {
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(Vector::from);
        let part = Part {
            shape: Shape::Box { half: Vector::new(0.5, 0.5, 0.1), corner: 0.0 },
            at: Vector::default(),
            colour,
            ribs: 0.0,
            head: None,
        };
        let solid = Solid::new(vec![part]).into();
        Body { solid, at: middle, axes, lights: Arc::default() }
    }

    #[test]
    fn a_body_hides_the_beam_behind_it() {
        let scene = shining([4.0, 4.0, 1.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        let camera = camera(Side::Audience);
        let seen = [4.0, 2.0, 1.0];
        let open = at(&scene, &camera, seen);
        let ray = camera.ray(camera.project(seen.into(), STAGE).unwrap(), STAGE);
        let middle =
            ray.at(ray.meets(Vector::new(0.0, 0.0, 4.0), Vector::new(0.0, 0.0, 1.0)).unwrap());
        let wall = block(middle, [0.5; 3]);
        let [red, green, _] = at(&Scene { bodies: vec![wall], ..scene }, &camera, seen);
        assert!(open[0] > 100 && red.abs_diff(green) < 10, "{open:?} {red} {green}");
    }

    /// The camera can be inside of a beam, where no edge of it is in the picture.
    #[test]
    fn a_beam_into_the_camera_fills_the_picture() {
        let camera = camera(Side::Audience);
        let from = camera.at;
        let eye = camera.ray([100.0, 75.0], STAGE).from;
        let way = eye - from;
        let scene = shining([from.x, from.y, from.z], [way.x, way.y, way.z], [0.0, 0.0, 1.0]);
        let picture = draw(&scene, None, &camera, SIZE);
        let middle = (75 * SIZE[0] + 100) * 4;
        assert!(picture[middle] > 60, "{}", picture[middle]);
    }

    #[test]
    fn an_empty_window_has_no_picture() {
        assert!(draw(&Scene::default(), None, &camera(Side::Top), [0, 10]).is_empty());
    }

    /// The scan is a wall behind the stage and its floor.
    #[test]
    fn light_ends_at_the_surfaces_of_the_room() {
        let wall = (0..8000_u16)
            .map(|it| Vector::new(f32::from(it % 100) * 0.08, f32::from(it / 100) * 0.05, 0.0));
        let floor = (0..9600_u16)
            .map(|it| Vector::new(f32::from(it % 120) * 0.07, 0.0, f32::from(it / 120) * 0.07));
        let own = RoomScan {
            file: "room.ply".into(),
            scale: 1.0,
            turn: [0.0, 0.0, 0.0, 1.0],
            at: [0.0; 3],
        };
        let (scan, fit) = (Scan::of_points(wall.chain(floor)), Fit::new(&own).unwrap());
        let camera = camera(Side::Audience);
        let room = scan.draw(&fit, &camera, SIZE);
        let at = |scene: &Scene, point: [f32; 3]| {
            let [x, y] = camera.project(point.into(), STAGE).unwrap().map(|it| it as usize);
            draw(scene, Some(&room), &camera, SIZE)[(y * SIZE[0] + x) * 4 + 1]
        };
        let surface = |corners: [[f32; 3]; 4]| {
            Wall::new(&qlcrs_core::Surface { corners: corners.to_vec() }, &fit).unwrap()
        };
        // From the left to the right, 1 m above the floor.
        let beam = shining([1.0, 1.0, 3.0], [1.0, -0.15, 0.0], [0.0, 1.0, 0.0]);
        let (before, behind) = ([3.0, 0.9, 3.0], [5.5, 0.6, 3.0]);
        let (open, shadow) = (at(&beam, behind), [6.5, 0.0, 3.0]);
        assert!(at(&beam, before) > 60 && open > 50 && at(&beam, shadow) > 60, "{open}");
        // A wall across, which nobody sees.
        let across = surface([[4.0, 0.0, 1.0], [4.0, 0.0, 5.0], [4.0, 3.0, 5.0], [4.0, 3.0, 1.0]]);
        let walled = Scene { walls: vec![across], ..beam.clone() };
        assert!(at(&walled, before) > 60, "on its way");
        assert!(at(&walled, behind) < 40 && at(&walled, shadow) < 40, "behind the wall");
        // The one that the lamp hangs on does not hide its light.
        let mount = surface([[1.1, 0.0, 1.0], [1.1, 0.0, 5.0], [1.1, 3.0, 5.0], [1.1, 3.0, 1.0]]);
        assert!(at(&Scene { walls: vec![mount], ..beam.clone() }, before) > 60);

        // Light from behind does not come through a wall, and light from the front stays on it.
        let back = surface([[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 4.0, 0.0], [0.0, 4.0, 0.0]]);
        let clear = |from: [f32; 3], way: [f32; 3]| Scene {
            haze: 0.0,
            walls: vec![back.clone()],
            ..shining(from, way, [0.0, 1.0, 0.0])
        };
        let point = [4.0, 2.0, 0.0];
        let front = clear([4.0, 2.0, 4.0], [0.0, 0.0, -1.0]);
        let lit = at(&front, point);
        assert!(lit > 100);
        // A fixture behind a wall is not lit through it, either.
        let between = surface([[3.0, 0.0, 2.0], [5.0, 0.0, 2.0], [5.0, 3.0, 2.0], [3.0, 3.0, 2.0]]);
        let body = |walls| {
            let bodies = vec![block([4.0, 2.0, 1.0].into(), [1.0; 3])];
            at(&Scene { bodies, walls, ..front.clone() }, [4.0, 2.0, 1.1])
        };
        let (open, hidden) = (body(Vec::new()), body(vec![between]));
        assert!(open > hidden + 20, "{open} {hidden}");
        // Its corners can go around it either way.
        let other = surface([[0.0, 4.0, 0.0], [8.0, 4.0, 0.0], [8.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        assert_eq!(at(&Scene { walls: vec![other], ..front }, point), lit);
        assert!(at(&clear([4.0, 2.0, -4.0], [0.0, 0.0, 1.0]), point) < 40);
        let seen = Scene { has_edges: true, ..clear([4.0, 9.0, 4.0], [0.0, 1.0, 0.0]) };
        let marked = Scene { has_edges: false, marked: Some(0), ..seen.clone() };
        assert!(at(&marked, point) > at(&seen, point) + 5);
        assert!(
            at(&seen, [0.03, 2.0, 0.0])
                > at(&Scene { has_edges: false, ..seen.clone() }, [0.03, 2.0, 0.0])
        );
    }

    #[test]
    fn a_beam_falls_on_the_scanned_room() {
        // A white wall across the stage.
        let wall = (0..8000_u16)
            .map(|it| Vector::new(f32::from(it % 100) * 0.08, f32::from(it / 100) * 0.05, 2.0));
        let own = RoomScan {
            file: "room.ply".into(),
            scale: 1.0,
            turn: [0.0, 0.0, 0.0, 1.0],
            at: [0.0; 3],
        };
        let (scan, fit) = (Scan::of_points(wall), Fit::new(&own).unwrap());
        let camera = camera(Side::Audience);
        let at = |scene: &Scene, size: [usize; 2], point: [f32; 3]| {
            let room = scan.draw(&fit, &camera, size);
            let [x, y] = camera.project(point.into(), STAGE).unwrap().map(|it| it as usize);
            let picture = draw(scene, Some(&room), &camera, SIZE);
            let pixel = (y * SIZE[0] + x) * 4;
            [picture[pixel + 2], picture[pixel + 1], picture[pixel]]
        };
        let scene = Scene {
            haze: 0.0,
            room: 0.0,
            ..shining([4.0, 2.0, 5.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0])
        };
        // While the camera moves, the room is drawn smaller.
        for size in [SIZE, [70, 52]] {
            let [red, green, blue] = at(&scene, size, [4.0, 2.0, 2.0]);
            assert!(blue > 100 && red < 40 && green < 40, "{size:?}: {red} {green} {blue}");
            assert!(at(&scene, size, [1.0, 2.0, 2.0])[2] < 40, "beside it");
        }
        let lit = Scene { room: 1.0, beams: Vec::new(), ..scene };
        // The lamp in front of it is seen, one close behind it as well, and the one farther away is not.
        for (z, is_seen) in [(4.0, true), (1.7, true), (0.5, false)] {
            let own = Vector::new(6.0, 2.0, 2.0);
            let ray = camera.ray(camera.project(own, STAGE).unwrap(), STAGE);
            let middle =
                ray.at(ray.meets(Vector::new(0.0, 0.0, z), Vector::new(0.0, 0.0, 1.0)).unwrap());
            let scene = Scene { bodies: vec![block(middle, [0.0, 0.0, 0.0])], ..lit.clone() };
            let [red, ..] = at(&scene, SIZE, [6.0, 2.0, 2.0]);
            assert_eq!(red < 180, is_seen, "{z}: {red}");
        }
        assert!(at(&lit, SIZE, [1.0, 2.0, 2.0])[0] > 200, "in the light of the room");
        // In front of the stage, where the scan has nothing, there is no floor.
        assert_eq!(at(&lit, SIZE, [1.5, 0.0, 5.5]), [0; 3]);
        let grid = Scene { has_grid: true, ..lit };
        assert!(at(&grid, SIZE, [1.0, 0.0, 5.0])[2] > 60, "the grid");
    }
}
