//! A room that was scanned, as a cloud of soft spots (gaussian splats). It is the only way a room gets here, because
//! one that is built by hand would be a guess.

use std::io::{BufRead as _, BufReader, ErrorKind, Read};
use std::ops::Range;

use crate::camera::View;
use crate::fit::{Fit, turn_of};
use crate::picture::{all_threads, with_threads};
use crate::{Camera, Ray, Vector};

/// Spots that hide less than this are not seen.
const FAINTEST: f32 = 1.0 / 255.0;
/// So far from the middle of a spot, in its own size, it ends.
const EDGE: f32 = 3.0;
/// Nobody scans a room with more, and each needs memory.
const MOST: usize = 20_000_000;
/// In metres, nothing nearer is drawn. A scan has a few spots in the air, which would cover the picture of a camera that stands beside them.
pub const TOO_NEAR: f32 = 0.4;
/// Farther away than this part of the longest side of a scan, a soft spot can be a piece of a wall.
const FOG: f32 = 0.15;
/// So much still shines through where a thing ends.
const REST: f32 = 0.15;
/// Spots that hide more than this are things.
const SOLID: f32 = 0.95;
/// A wall is not thicker than this in a scan, in metres, with what hangs on it.
const WALL: f32 = 0.6;
/// The part of the height that a camera above the room does not see.
const CEILING: f32 = 0.45;
/// So many spots are enough to know how large a scan is.
const SAMPLE: usize = 20_000;
/// So many spots are enough while the camera moves.
const SKETCH: usize = 150_000;
/// Nobody writes a header that is longer.
const LONGEST_HEADER: u64 = 1 << 16;
/// So many spots are looked at in one go.
const PART: usize = 1 << 14;
/// The first factor of spherical harmonics.
const EVEN: f32 = 0.282_094_8;

/// As it is in the file. Only the camera knows how it is put around the stage, so that this can change at once.
struct Spot {
    at: Vector,
    /// How it spreads, as XX, XY, XZ, YY, YZ and ZZ.
    spread: [f32; 6],
    /// From 0 to 1.
    colour: [f32; 3],
    hides: f32,
}

pub struct Scan {
    spots: Vec<Spot>,
}

/// A place in the file, and three directions there that are as long as a metre of the stage.
pub(crate) struct Around {
    pub from: Vector,
    pub axes: [Vector; 3],
}

/// A spot as it is seen from there.
pub(crate) struct Piece {
    pub at: [f32; 3],
    pub spread: [[f32; 3]; 3],
    pub hides: f32,
}

/// A spot as it is in a picture.
struct Seen {
    far: f32,
    middle: [f32; 2],
    /// The upper half of the matrix that gives the square of the distance, in its own size.
    shape: [f32; 3],
    half: [f32; 2],
    colour: [f32; 3],
    hides: f32,
}

/// How far away a pixel is in metres, straight ahead of the camera. Infinite where there is nothing.
#[derive(Clone, Copy)]
struct Far {
    /// From where on other things are hidden. A veil in the air hides nothing.
    hides: f32,
    /// Where hardly anything shines through any more. Behind a veil that is far from `hides`, and in a thing it is not.
    ends: f32,
    /// Where most of that is what somebody sees there.
    shows: f32,
}

const NOTHING: Far = Far { hides: f32::INFINITY, ends: f32::INFINITY, shows: f32::INFINITY };

/// What a camera sees of a scan.
pub struct ScanPicture {
    pub size: [usize; 2],
    /// Red, green and blue of each pixel, row by row.
    pub colours: Vec<[u8; 3]>,
    far: Vec<Far>,
    camera: Camera,
}

/// Where the values that are needed stand in each row of the file.
struct Columns {
    rows: usize,
    width: usize,
    /// X, Y, Z, three sizes, four of the turn (W first), three colours and how much it hides.
    at: [usize; 14],
}

const NAMES: [&str; 14] = [
    "x", "y", "z", "scale_0", "scale_1", "scale_2", "rot_0", "rot_1", "rot_2", "rot_3", "f_dc_0",
    "f_dc_1", "f_dc_2", "opacity",
];

impl Columns {
    fn read(header: &str) -> Result<Self, String> {
        let mut lines = header.lines().map(str::trim);
        if lines.next() != Some("ply") || lines.next() != Some("format binary_little_endian 1.0") {
            return Err("It is no binary .ply file.".into());
        }
        let (mut rows, mut names) = (None, Vec::new());
        for line in lines {
            match line.split_whitespace().collect::<Vec<_>>()[..] {
                ["element", "vertex", number] if rows.is_none() => {
                    let number: usize =
                        number.parse().map_err(|_| "It has no number of points.")?;
                    rows = Some(number);
                }
                // Something else comes first or behind, which would need sizes of its own.
                ["element", ..] => return Err("It has more than points.".into()),
                ["property", "float", name] => names.push(name),
                ["property", ..] => return Err("It has values that are no floats.".into()),
                _ => {}
            }
        }
        let mut at = [0; NAMES.len()];
        for (at, name) in at.iter_mut().zip(NAMES) {
            let found = names.iter().position(|it| *it == name);
            *at = found.ok_or_else(|| {
                format!("It is no scan made of gaussian splats, because it has no \u{201c}{name}\u{201d}.")
            })?;
        }
        let rows = rows.ok_or("It has no points.")?;
        if rows > MOST {
            return Err(format!("It has {rows} points, which is too many."));
        }
        Ok(Self { rows, width: names.len() * 4, at })
    }
}

/// What is wrong with a file that cannot be read.
fn told(error: std::io::Error) -> String {
    match error.kind() {
        ErrorKind::UnexpectedEof => "It is cut off.".into(),
        _ => error.to_string(),
    }
}

fn longest(reaches: &[Range<f32>; 3]) -> f32 {
    reaches.iter().map(|it| it.end - it.start).fold(0.0, f32::max)
}

impl Scan {
    /// Reads a `.ply` file with gaussian splats, as most programs for them write it.
    ///
    /// It goes through the file piece by piece, because such a file has about four times of what is kept.
    pub fn read(file: impl Read) -> Result<Self, String> {
        let mut file = BufReader::new(file);
        let mut header = Vec::new();
        let mut start = (&mut file).take(LONGEST_HEADER);
        while !header.ends_with(b"end_header\n") {
            if start.read_until(b'\n', &mut header).map_err(told)? == 0 {
                return Err("It is no .ply file.".into());
            }
        }
        let header = std::str::from_utf8(&header).map_err(|_| "Its header is damaged.")?;
        let columns = Columns::read(header)?;
        let (mut spots, mut row) = (Vec::new(), vec![0; columns.width]);
        for _ in 0..columns.rows {
            file.read_exact(&mut row).map_err(told)?;
            let values = columns.at.map(|at| {
                let bytes = row[at * 4..at * 4 + 4].try_into().expect("four of them");
                f32::from_le_bytes(bytes)
            });
            spots.extend(Spot::new(values));
        }
        Ok(Self { spots })
    }

    /// How many spots it has.
    pub fn len(&self) -> usize {
        self.spots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spots.is_empty()
    }

    /// Between which values nearly all of it is, along a direction of the file. Nothing if it is empty.
    fn span(&self, axis: Vector) -> Option<Range<f32>> {
        // A part of them says the same, and takes no time.
        let step = self.spots.len().div_ceil(SAMPLE).max(1);
        let spots = self.spots.iter().step_by(step);
        let mut all: Vec<f32> = spots.map(|spot| spot.at.dot(axis)).collect();
        // A scan has a few spots far outside.
        let few = all.len() / 50;
        let last = all.len().checked_sub(few + 1)?;
        let first = *all.select_nth_unstable_by(few, f32::total_cmp).1;
        let last = *all.select_nth_unstable_by(last, f32::total_cmp).1;
        Some(first..last)
    }

    pub(crate) fn reach(&self, axes: [Vector; 3]) -> Option<[Range<f32>; 3]> {
        let [x, y, z] = axes.map(|axis| self.span(axis));
        Some([x?, y?, z?])
    }

    /// The two opposite corners that nearly all of it is between, in metres of the stage.
    pub fn room(&self, fit: &Fit) -> Option<[Vector; 2]> {
        let [x, y, z] = self.reach(fit.axes)?;
        let [across, up, deep] = fit.axes;
        let corner = |x, y, z| fit.to_stage(across * x + up * y + deep * z);
        Some([corner(x.start, y.start, z.start), corner(x.end, y.end, z.end)])
    }

    /// The walls and the ceiling between the camera and the room, as directions of the file and from where on along
    /// them nothing is drawn. Otherwise, somebody outside would see nothing else.
    fn open_sides(fit: &Fit, reaches: [Range<f32>; 3], from: Vector) -> Vec<(Vector, f32)> {
        let axes = fit.axes;
        let long = longest(&reaches);
        let sides =
            axes.into_iter().zip(reaches).enumerate().filter_map(|(side, (axis, reach))| {
                let (at, high) = (from.dot(axis), reach.end - reach.start);
                // A single wall is no room that somebody could look into.
                if high < long * 0.05 {
                    return None;
                }
                // How large the room is may not be known yet.
                let wall = (WALL / fit.scale).min(high * 0.1);
                // From inside of a wall, there is nothing but that wall to see.
                if at > reach.end - wall {
                    // Few ceilings are flat, and many things hang from them.
                    Some((axis, reach.end - if side == 1 { high * CEILING } else { wall }))
                } else if at < reach.start + wall {
                    Some((-axis, -reach.start - wall))
                } else {
                    None
                }
            });
        sides.collect()
    }

    /// Its spots around a place, without those that hide less.
    pub(crate) fn pieces<'a>(
        &'a self,
        around: &'a Around,
        hides: f32,
    ) -> impl Iterator<Item = Piece> + 'a {
        self.spots.iter().filter(move |spot| spot.hides >= hides).map(|spot| {
            let Around { from, axes } = around;
            let spread = axes.map(|axis| {
                let through = spot.through(axis);
                axes.map(|other| other.dot(through))
            });
            let at = axes.map(|axis| (spot.at - *from).dot(axis));
            Piece { at, spread, hides: spot.hides }
        })
    }

    /// Whether it reaches farther to this side of a flat surface than to the other.
    pub(crate) fn is_mostly(&self, side: Vector, point: Vector) -> bool {
        let at = point.dot(side);
        self.span(side).is_some_and(|span| span.end - at > at - span.start)
    }

    /// Draws what this camera sees, when the scan is put around the stage like this.
    ///
    /// It takes long, and the light goes on meanwhile. So it leaves half of the processor to others.
    pub fn draw(&self, fit: &Fit, camera: &Camera, size: [usize; 2]) -> ScanPicture {
        self.draw_every(1, all_threads().div_ceil(2), fit, camera, size)
    }

    /// The same as quickly as possible. Of a large scan, only some spots are drawn, each for its neighbours.
    pub fn sketch(&self, fit: &Fit, camera: &Camera, size: [usize; 2]) -> ScanPicture {
        let every = self.spots.len().div_ceil(SKETCH).max(1);
        self.draw_every(every, all_threads(), fit, camera, size)
    }

    fn draw_every(
        &self,
        every: usize,
        threads: usize,
        fit: &Fit,
        camera: &Camera,
        size: [usize; 2],
    ) -> ScanPicture {
        let [width, height] = size;
        if width == 0 || height == 0 {
            return ScanPicture::empty(camera, size);
        }
        let view = fit.view_of_scan(&camera.view(size.map(|side| side as f32)));
        let Some(reaches) = self.reach(fit.axes) else {
            return ScanPicture::empty(camera, size);
        };
        let fog = longest(&reaches) * fit.scale * FOG;
        let open = Self::open_sides(fit, reaches, view.from);
        let is_open = |spot: &Spot| open.iter().any(|(way, from)| spot.at.dot(*way) > *from);
        let mut parts: Vec<Vec<Seen>> = Vec::new();
        parts.resize_with(self.spots.len().div_ceil(every * PART), Vec::new);
        with_threads(threads, &mut parts, 1, |first, parts| {
            for (part, seen) in (first..).zip(parts) {
                let spots = self.spots.iter().step_by(every).skip(part * PART).take(PART);
                let spots = spots.filter(|spot| !is_open(spot));
                seen.extend(spots.filter_map(|spot| spot.seen(&view, size, fog, every as f32)));
            }
        });
        let mut seen: Vec<Seen> = parts.into_iter().flatten().collect();
        seen.sort_unstable_by(|a, b| a.far.total_cmp(&b.far));
        let mut pixels = vec![([0; 3], NOTHING); width * height];
        with_threads(threads, &mut pixels, width, |first, band| {
            let rows = first..first + band.len() / width;
            draw_rows(&seen, rows, width, band);
        });
        let (colours, far) = pixels.into_iter().unzip();
        ScanPicture { size, colours, far, camera: *camera }
    }
}

impl Spot {
    fn new(values: [f32; NAMES.len()]) -> Option<Self> {
        if values.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let [x, y, z, a, b, c, rw, rx, ry, rz, red, green, blue, hides] = values;
        let hides = 1.0 / (1.0 + (-hides).exp());
        let own = turn_of([rx, ry, rz, rw]).filter(|_| hides > FAINTEST)?;
        // Its three axes, as long as it reaches there.
        let column =
            |pick: fn(&Vector) -> f32| Vector::new(pick(&own[0]), pick(&own[1]), pick(&own[2]));
        let axes =
            [column(|it| it.x) * a.exp(), column(|it| it.y) * b.exp(), column(|it| it.z) * c.exp()];
        let sum = |pick: fn(&Vector) -> f32| axes.iter().map(pick).sum::<f32>();
        let spread = [
            sum(|it| it.x * it.x),
            sum(|it| it.x * it.y),
            sum(|it| it.x * it.z),
            sum(|it| it.y * it.y),
            sum(|it| it.y * it.z),
            sum(|it| it.z * it.z),
        ];
        Some(Self {
            at: Vector::new(x, y, z),
            spread,
            colour: [red, green, blue].map(|it| (0.5 + EVEN * it).clamp(0.0, 1.0)),
            hides,
        })
    }

    /// The product of how it spreads with a direction.
    fn through(&self, way: Vector) -> Vector {
        let [xx, xy, xz, yy, yz, zz] = self.spread;
        Vector::new(
            xx * way.x + xy * way.y + xz * way.z,
            xy * way.x + yy * way.y + yz * way.z,
            xz * way.x + yz * way.y + zz * way.z,
        )
    }

    /// Large soft spots hang in the air of every scan. Close to the camera, they lie over the picture like fog.
    fn is_fog(&self, far: f32, scale: f32, fog: f32) -> bool {
        let [xx, _, _, yy, _, zz] = self.spread;
        let reaches = EDGE * (xx + yy + zz).sqrt() * scale;
        far < reaches.min(fog) && self.hides < SOLID
    }

    fn seen(
        &self,
        view: &View,
        [width, height]: [usize; 2],
        fog: f32,
        for_all: f32,
    ) -> Option<Seen> {
        let middle = view.project(self.at)?;
        let far = (self.at - view.from).dot(view.forward);
        if far < TOO_NEAR || self.is_fog(far, view.forward.length(), fog) {
            return None;
        }
        // How a small way in the room moves it in the picture.
        let scale = view.scale / far;
        let [x, y] = [middle[0] - view.middle[0], middle[1] - view.middle[1]];
        let across = view.right * scale - view.forward * (x / far);
        let down = view.up * -scale - view.forward * (y / far);
        // At least about one pixel, so that what is small does not flicker.
        let wide = across.dot(self.through(across)) * for_all + 0.3;
        let high = down.dot(self.through(down)) * for_all + 0.3;
        let skew = across.dot(self.through(down)) * for_all;
        let area = wide * high - skew * skew;
        let half = [EDGE * wide.sqrt(), EDGE * high.sqrt()];
        let is_inside =
            |at: f32, half: f32, side: usize| at + half > 0.0 && at - half < side as f32;
        let fits = is_inside(middle[0], half[0], width) && is_inside(middle[1], half[1], height);
        (fits && area > 0.0).then(|| Seen {
            far,
            middle,
            shape: [high / area, -skew / area, wide / area],
            half,
            colour: self.colour,
            hides: self.hides,
        })
    }
}

/// From the front to the back, so that a pixel is done when nothing shines through any more.
fn draw_rows(seen: &[Seen], rows: Range<usize>, width: usize, band: &mut [([u8; 3], Far)]) {
    let mut lights = vec![([0.0_f32; 3], 1.0_f32, 0.0_f32); band.len()];
    for spot in seen {
        let top = (spot.middle[1] - spot.half[1]).max(rows.start as f32) as usize;
        let bottom = ((spot.middle[1] + spot.half[1]).max(0.0) as usize + 1).min(rows.end);
        let left = (spot.middle[0] - spot.half[0]).max(0.0) as usize;
        let right = ((spot.middle[0] + spot.half[0]).max(0.0) as usize + 1).min(width);
        for row in top..bottom {
            let y = row as f32 + 0.5 - spot.middle[1];
            let start = (row - rows.start) * width;
            for column in left..right {
                let (light, through, most) = &mut lights[start + column];
                if *through < FAINTEST {
                    continue;
                }
                let x = column as f32 + 0.5 - spot.middle[0];
                let [a, b, c] = spot.shape;
                let square = a * x * x + 2.0 * b * x * y + c * y * y;
                if square > EDGE * EDGE {
                    continue;
                }
                let hides = spot.hides * (-0.5 * square).exp();
                for (light, colour) in light.iter_mut().zip(spot.colour) {
                    *light += colour * hides * *through;
                }
                // The surface is what somebody sees there, and not a dark veil in front of it.
                let [red, green, blue] = spot.colour;
                let shows = hides * *through * (red + green + blue + 0.2);
                if shows > *most {
                    (*most, band[start + column].1.shows) = (shows, spot.far);
                }
                let before = *through;
                *through *= 1.0 - hides;
                if before > 0.5 && *through <= 0.5 {
                    band[start + column].1.hides = spot.far;
                }
                if before > REST && *through <= REST {
                    band[start + column].1.ends = spot.far;
                }
            }
        }
    }
    for ((pixel, far), (light, through, _)) in band.iter_mut().zip(lights) {
        if through > 0.8 {
            // Only a veil, with nothing behind it.
            *far = NOTHING;
        }
        *pixel = light.map(|it| (it.min(1.0) * 255.0).round() as u8);
    }
}

/// So many pixels on each side say together how far something is away.
const AROUND: usize = 2;

impl ScanPicture {
    fn empty(camera: &Camera, size: [usize; 2]) -> Self {
        let many = size[0] * size[1];
        let (colours, far) = (vec![[0; 3]; many], vec![NOTHING; many]);
        Self { size, colours, far, camera: *camera }
    }

    /// What this pixel shows, as light from 0 to 1, and from where to where along the line of sight that is.
    /// `along` is how much a metre of that line leads away from the camera, and `part` is the place in the
    /// picture from 0 to 1, whatever its size is.
    pub(crate) fn at(&self, part: [f32; 2], along: f32) -> Option<([f32; 3], [f32; 2])> {
        let [width, height] = self.size;
        let pixel =
            |part: f32, all: usize| ((part * all as f32) as usize).min(all.saturating_sub(1));
        let at = pixel(part[1], height) * width + pixel(part[0], width);
        let Far { hides, ends, .. } = *self.far.get(at)?;
        // Where a lot shines through to the end, it ends where it hides.
        let ends = if ends.is_finite() { ends } else { hides };
        let light = self.colours[at].map(|it| (f32::from(it) / 255.0).powf(2.2));
        Some((light, [hides / along, ends / along]))
    }

    /// Where in the room the surface is that this pixel shows. Nothing where there is none.
    ///
    /// Spots that hang in the air can come first, so a few pixels around it have a say, too. [`crossing`] of two
    /// pictures does not depend on them.
    pub fn place(&self, [x, y]: [f32; 2]) -> Option<Vector> {
        let [width, height] = self.size;
        if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
            return None;
        }
        let (column, row) = (x as usize, y as usize);
        let around = |at: usize, all: usize| at.saturating_sub(AROUND)..(at + AROUND + 1).min(all);
        let rows = around(row, height).flat_map(|row| {
            around(column, width).map(move |column| self.far[row * width + column].shows)
        });
        let mut all: Vec<f32> = rows.collect();
        let middle = all.len() / 2;
        let far = *all.select_nth_unstable_by(middle, f32::total_cmp).1;
        let size = self.size.map(|side| side as f32);
        let view = self.camera.view(size);
        let way = view.way([x, y]);
        far.is_finite().then(|| view.from + way * (far / way.dot(view.forward)))
    }
}

/// The place that all these lines come closest to, and how far the worst of them misses it. At least two are
/// needed, from different directions.
pub fn crossing(rays: &[Ray]) -> Option<(Vector, f32)> {
    // The sum of what is square to each line, as the upper half of a matrix.
    let (mut sum, mut goal) = ([0.0_f64; 6], [0.0_f64; 3]);
    for ray in rays {
        let way = [ray.way.x, ray.way.y, ray.way.z].map(f64::from);
        let from = [ray.from.x, ray.from.y, ray.from.z].map(f64::from);
        let along: f64 = way.iter().zip(from).map(|(way, from)| way * from).sum();
        let [x, y, z] = way;
        let own = [1.0 - x * x, -x * y, -x * z, 1.0 - y * y, -y * z, 1.0 - z * z];
        sum.iter_mut().zip(own).for_each(|(sum, own)| *sum += own);
        for (axis, goal) in goal.iter_mut().enumerate() {
            *goal += from[axis] - way[axis] * along;
        }
    }
    let [a, b, c, d, e, f] = sum;
    let inverse =
        [d * f - e * e, c * e - b * f, b * e - c * d, a * f - c * c, b * c - a * e, a * d - b * b];
    let whole = a * inverse[0] + b * inverse[1] + c * inverse[2];
    // Lines in nearly the same direction meet anywhere.
    if rays.len() < 2 || whole < 1e-3 {
        return None;
    }
    let row = |x: usize, y: usize, z: usize| {
        ((inverse[x] * goal[0] + inverse[y] * goal[1] + inverse[z] * goal[2]) / whole) as f32
    };
    let place = Vector::new(row(0, 1, 2), row(1, 3, 4), row(2, 4, 5));
    let misses = rays.iter().map(|ray| (place - ray.from).cross(ray.way).length());
    Some((place, misses.fold(0.0, f32::max)))
}

#[cfg(test)]
mod tests {
    use qlcrs_core::RoomScan;

    use super::*;

    impl Scan {
        /// Small spots that hide everything.
        pub(crate) fn of_points(points: impl IntoIterator<Item = Vector>) -> Self {
            let small = [0.001, 0.0, 0.0, 0.001, 0.0, 0.001];
            let spots = points.into_iter();
            let spots = spots.map(|at| Spot { at, spread: small, colour: [1.0; 3], hides: 1.0 });
            Self { spots: spots.collect() }
        }
    }

    /// Twice as large and upside down in the file.
    fn fit() -> Fit {
        let (turn, at) = ([1.0, 0.0, 0.0, 0.0], [1.0, 5.0, 4.0]);
        Fit::new(&RoomScan { file: "room.ply".into(), scale: 0.5, turn, at }).unwrap()
    }

    const SIZE: [usize; 2] = [240, 160];

    /// Round spots of this size, with a place and a colour each.
    fn file(size: f32, spots: &[([f32; 3], [f32; 3])]) -> Vec<u8> {
        let mut file =
            format!("ply\nformat binary_little_endian 1.0\nelement vertex {}\n", spots.len());
        // In another order than they are needed, and with one that is not.
        let names = NAMES.iter().rev().chain(&["f_rest_0"]);
        names.for_each(|name| file += &format!("property float {name}\n"));
        let mut file = (file + "end_header\n").into_bytes();
        for ([x, y, z], colour) in spots {
            let [red, green, blue] = colour.map(|it| (it - 0.5) / EVEN);
            let Vector { x, y, z } = fit().to_scan(Vector::new(*x, *y, *z));
            let size = (size * 2.0).ln();
            let row = [x, y, z, size, size, size, 1.0, 0.0, 0.0, 0.0, red, green, blue, 9.0];
            let row = row.iter().rev().chain(&[0.0]);
            row.for_each(|value| file.extend(value.to_le_bytes()));
        }
        file
    }

    fn sides() -> [f32; 2] {
        SIZE.map(|side| side as f32)
    }

    #[test]
    fn a_marked_lamp_is_found_from_its_surface_and_from_two_pictures() {
        // A red lamp in front of a green wall, and a blue spot that hangs in the air in front of the camera.
        let lamp = Vector::new(2.0, 3.0, 1.0);
        let wall = (0..400)
            .map(|it| ([(it % 20) as f32 * 0.3, (it / 20) as f32 * 0.3, 0.0], [0.0, 1.0, 0.0]));
        let from = Vector::new(2.5, 1.5, 6.0);
        let beside = from + (lamp - from).unit() * 0.1;
        let mut spots = vec![([lamp.x, lamp.y, lamp.z], [1.0, 0.0, 0.0])];
        spots.push(([beside.x, beside.y, beside.z], [0.0, 0.0, 1.0]));
        spots.extend(wall);
        let scan = Scan::read(&file(0.15, &spots)[..]).unwrap();
        let mut rays = Vec::new();
        for from in [from, Vector::new(5.0, 2.0, 4.0)] {
            let camera = Camera::between(from, Vector::new(2.5, 2.0, 0.5));
            let picture = scan.draw(&fit(), &camera, SIZE);
            let pixel = camera.project(lamp, sides()).unwrap();
            let [red, green, blue] =
                picture.colours[pixel[1] as usize * SIZE[0] + pixel[0] as usize];
            assert!(red > 200 && green < 50 && blue < 50, "{red} {green} {blue}");
            let place = picture.place(pixel).unwrap();
            assert!((place - lamp).length() < 0.05, "{place:?}");
            rays.push(camera.ray(pixel, sides()));
        }
        let (place, miss) = crossing(&rays).unwrap();
        assert!((place - lamp).length() < 0.001 && miss < 0.001, "{place:?} {miss}");
        assert!(crossing(&rays[..1]).is_none());
        assert!(crossing(&[rays[0], rays[0]]).is_none());
    }

    #[test]
    fn soft_spots_in_front_of_the_camera_are_no_fog() {
        let (from, at) = (Vector::new(2.0, 2.0, 6.0), Vector::new(2.0, 2.0, 0.0));
        let spot = |far: f32, size: f32, hides: f32, colour| {
            let spread = [size * size, 0.0, 0.0, size * size, 0.0, size * size];
            Spot { at: from + (at - from).unit() * far, spread, colour, hides }
        };
        let camera = Camera::between(from, at);
        let fit =
            RoomScan { file: "a".into(), scale: 1.0, turn: [0.0, 0.0, 0.0, 1.0], at: [0.0; 3] };
        let fit = Fit::new(&fit).unwrap();
        let red = |near: Spot| {
            let wall = spot(6.0, 1.0, 0.99, [1.0, 0.0, 0.0]);
            // The camera is inside of the room.
            let behind = spot(-3.0, 0.1, 0.99, [0.0; 3]);
            let picture = Scan { spots: vec![wall, near, behind] }.draw(&fit, &camera, SIZE);
            picture.colours[SIZE[0] * SIZE[1] / 2 + SIZE[0] / 2][0]
        };
        assert!(red(spot(1.0, 0.6, 0.7, [0.0; 3])) > 200);
        // A small thing and one that hides everything stay.
        assert!(red(spot(1.0, 0.1, 0.7, [0.0; 3])) < 120);
        assert!(red(spot(1.0, 0.6, 0.99, [0.0; 3])) < 50);
    }

    #[test]
    fn walls_between_the_camera_and_the_room_are_left_out() {
        let side = |it: u16| f32::from(it) * 0.1;
        let walls = (0..3600_u16).map(|it| (side(it % 60), side(it / 60)));
        // A red wall at the back, and a white one in front of the camera.
        let back = walls.clone().map(|(x, y)| ([x, y, 0.0], [1.0, 0.0, 0.0]));
        let spots: Vec<_> = back.chain(walls.map(|(x, y)| ([x, y, 8.0], [1.0; 3]))).collect();
        let scan = Scan::read(&file(0.1, &spots)[..]).unwrap();
        let seen = |z: f32, at: f32| {
            let camera = Camera::between(Vector::new(3.0, 3.0, z), Vector::new(3.0, 3.0, at));
            let picture = scan.draw(&fit(), &camera, SIZE);
            picture.colours[SIZE[0] * SIZE[1] / 2 + SIZE[0] / 2]
        };
        let (outside, inside) = (seen(12.0, 0.0), seen(4.0, 8.0));
        let within = seen(7.9, 0.0);
        assert!(within[0] > 200 && within[1] < 50, "{within:?}");
        assert!(outside[0] > 200 && outside[1] < 50, "{outside:?}");
        assert!(inside[1] > 200, "{inside:?}");
    }

    /// Whoever looks sees the wall, and a beam in front of it is not cut off.
    #[test]
    fn a_bright_veil_in_the_air_hides_nothing() {
        let wall = (0..400_u16).map(|it| {
            let at = Vector::new(f32::from(it % 20) * 0.2, f32::from(it / 20) * 0.2, 0.0);
            let spread = [0.02, 0.0, 0.0, 0.02, 0.0, 0.0001];
            Spot { at, spread, colour: [0.0, 0.1, 0.0], hides: 0.4 }
        });
        let veil = Spot {
            at: Vector::new(2.0, 2.0, 5.0),
            spread: [0.1, 0.0, 0.0, 0.1, 0.0, 0.0001],
            colour: [1.0; 3],
            hides: 0.3,
        };
        let scan = Scan { spots: wall.chain([veil]).collect() };
        let fit =
            RoomScan { file: "a".into(), scale: 1.0, turn: [0.0, 0.0, 0.0, 1.0], at: [0.0; 3] };
        let (from, at) = (Vector::new(2.0, 2.0, 9.0), Vector::new(2.0, 2.0, 0.0));
        let picture = scan.draw(&Fit::new(&fit).unwrap(), &Camera::between(from, at), SIZE);
        let [far, _] = picture.at([0.5; 2], 1.0).unwrap().1;
        assert!((far - 9.0).abs() < 0.1, "{far}");
    }

    #[test]
    fn a_damaged_file_says_what_is_wrong() {
        let error = |file: &[u8]| Scan::read(file).err().unwrap();
        let whole = file(0.1, &[([0.0; 3], [1.0; 3])]);
        assert!(error(&whole[..whole.len() - 1]).contains("cut off"));
        assert!(error(b"solid").contains("no .ply"));
        let points = b"ply\nformat binary_little_endian 1.0\nelement vertex 0\nproperty float x\nend_header\n";
        assert!(error(points).contains("gaussian splats"));
        let endless = [b"ply\n".as_slice(), &[b'x'; 1 << 17]].concat();
        assert!(error(&endless).contains("no .ply"));
        let huge =
            String::from_utf8_lossy(&whole[..80]).replace("vertex 1", "vertex 99999999999999");
        assert!(Scan::read(format!("{huge}\nend_header\n").as_bytes()).is_err());
    }
}
