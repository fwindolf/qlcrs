//! A room that was scanned, as a cloud of soft spots (gaussian splats). It is the only way a room gets here, because
//! one that is built by hand would be a guess.

use std::ops::Range;

use crate::camera::View;
use crate::picture::in_bands;
use crate::{Camera, Ray, Vector};

/// Spots that hide less than this are not seen.
const FAINTEST: f32 = 1.0 / 255.0;
/// So far from the middle of a spot, in its own size, it ends.
const EDGE: f32 = 3.0;
/// Nobody scans a room with more, and each needs memory.
const MOST: usize = 20_000_000;
/// A scan has a few spots in the air, which would cover the picture of a camera that stands beside them.
const TOO_NEAR: f32 = 0.4;
/// The first factor of spherical harmonics.
const EVEN: f32 = 0.282_094_8;

/// How a scan is put into the room, whose floor is at a height of 0. First it is made larger, then turned, then moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Metres for a length of 1 in the file.
    pub scale: f32,
    /// A quaternion as X, Y, Z and W.
    pub turn: [f32; 4],
    pub at: Vector,
}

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

/// What a camera sees of a scan.
pub struct ScanPicture {
    pub size: [usize; 2],
    /// Red, green and blue of each pixel, row by row.
    pub colours: Vec<[u8; 3]>,
    /// How far away it is in metres, straight ahead of the camera. Infinite where there is nothing.
    far: Vec<f32>,
    camera: Camera,
}

type Turn = [Vector; 3];

/// The rows of the matrix.
fn turn_of([x, y, z, w]: [f32; 4]) -> Option<Turn> {
    let length = (x * x + y * y + z * z + w * w).sqrt();
    if !(length > 1e-6 && length.is_finite()) {
        return None;
    }
    let [x, y, z, w] = [x, y, z, w].map(|it| it / length);
    Some([
        Vector::new(1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - w * z), 2.0 * (x * z + w * y)),
        Vector::new(2.0 * (x * y + w * z), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - w * x)),
        Vector::new(2.0 * (x * z - w * y), 2.0 * (y * z + w * x), 1.0 - 2.0 * (x * x + y * y)),
    ])
}

fn turned(turn: &Turn, way: Vector) -> Vector {
    Vector::new(turn[0].dot(way), turn[1].dot(way), turn[2].dot(way))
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
            return Err(format!("It has {rows} points, and {MOST} are possible."));
        }
        Ok(Self { rows, width: names.len() * 4, at })
    }
}

impl Scan {
    /// Reads a `.ply` file with gaussian splats, as most programs for them write it.
    pub fn read(file: &[u8], fit: Fit) -> Result<Self, String> {
        const END: &[u8] = b"end_header\n";
        let start = &file[..file.len().min(1 << 16)];
        let end = start.windows(END.len()).position(|it| it == END);
        let end = end.ok_or("It is no .ply file.")?;
        let header = std::str::from_utf8(&file[..end]).map_err(|_| "Its header is damaged.")?;
        let columns = Columns::read(header)?;
        let points = &file[end + END.len()..];
        if points.len() < columns.rows * columns.width {
            return Err("It is cut off.".into());
        }
        let room = turn_of(fit.turn).filter(|_| fit.scale > 0.0);
        let room = room.ok_or("It has no direction or size in the room.")?;
        let spots = points.chunks_exact(columns.width).take(columns.rows).filter_map(|row| {
            let values = columns.at.map(|at| {
                let bytes = row[at * 4..at * 4 + 4].try_into().expect("four of them");
                f32::from_le_bytes(bytes)
            });
            Spot::new(values, fit, &room)
        });
        Ok(Self { spots: spots.collect() })
    }

    /// How many spots it has.
    pub fn len(&self) -> usize {
        self.spots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spots.is_empty()
    }

    /// Draws what this camera sees.
    pub fn draw(&self, camera: &Camera, size: [usize; 2]) -> ScanPicture {
        let [width, height] = size;
        if width == 0 || height == 0 {
            return ScanPicture { size, colours: Vec::new(), far: Vec::new(), camera: *camera };
        }
        let view = camera.view(size.map(|side| side as f32));
        let mut seen: Vec<Seen> =
            self.spots.iter().filter_map(|spot| spot.seen(&view, size)).collect();
        seen.sort_unstable_by(|a, b| a.far.total_cmp(&b.far));
        let mut pixels = vec![([0; 3], f32::INFINITY); width * height];
        in_bands(&mut pixels, width, |first, band| {
            let rows = first..first + band.len() / width;
            draw_rows(&seen, rows, width, band);
        });
        let (colours, far) = pixels.into_iter().unzip();
        ScanPicture { size, colours, far, camera: *camera }
    }
}

impl Spot {
    fn new(values: [f32; NAMES.len()], fit: Fit, room: &Turn) -> Option<Self> {
        if values.iter().any(|value| !value.is_finite()) {
            return None;
        }
        let [x, y, z, a, b, c, rw, rx, ry, rz, red, green, blue, hides] = values;
        let hides = 1.0 / (1.0 + (-hides).exp());
        let own = turn_of([rx, ry, rz, rw]).filter(|_| hides > FAINTEST)?;
        // The directions of its three axes in the room, as long as it reaches there.
        let axis = |way: Vector, size: f32| turned(room, way) * (size.exp() * fit.scale);
        let column =
            |pick: fn(&Vector) -> f32| Vector::new(pick(&own[0]), pick(&own[1]), pick(&own[2]));
        let axes =
            [axis(column(|it| it.x), a), axis(column(|it| it.y), b), axis(column(|it| it.z), c)];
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
            at: turned(room, Vector::new(x, y, z) * fit.scale) + fit.at,
            spread,
            colour: [red, green, blue].map(|it| (0.5 + EVEN * it).clamp(0.0, 1.0)),
            hides,
        })
    }

    fn seen(&self, view: &View, [width, height]: [usize; 2]) -> Option<Seen> {
        let middle = view.project(self.at)?;
        let far = (self.at - view.from).dot(view.forward);
        if far < TOO_NEAR {
            return None;
        }
        // How a small way in the room moves it in the picture.
        let scale = view.scale / far;
        let [x, y] = [middle[0] - view.middle[0], middle[1] - view.middle[1]];
        let across = view.right * scale - view.forward * (x / far);
        let down = view.up * -scale - view.forward * (y / far);
        let [xx, xy, xz, yy, yz, zz] = self.spread;
        let through = |way: Vector| {
            Vector::new(
                xx * way.x + xy * way.y + xz * way.z,
                xy * way.x + yy * way.y + yz * way.z,
                xz * way.x + yz * way.y + zz * way.z,
            )
        };
        // At least about one pixel, so that what is small does not flicker.
        let wide = across.dot(through(across)) + 0.3;
        let high = down.dot(through(down)) + 0.3;
        let skew = across.dot(through(down));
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
fn draw_rows(seen: &[Seen], rows: Range<usize>, width: usize, band: &mut [([u8; 3], f32)]) {
    let mut lights = vec![([0.0_f32; 3], 1.0_f32); band.len()];
    for spot in seen {
        let top = (spot.middle[1] - spot.half[1]).max(rows.start as f32) as usize;
        let bottom = ((spot.middle[1] + spot.half[1]).max(0.0) as usize + 1).min(rows.end);
        let left = (spot.middle[0] - spot.half[0]).max(0.0) as usize;
        let right = ((spot.middle[0] + spot.half[0]).max(0.0) as usize + 1).min(width);
        for row in top..bottom {
            let y = row as f32 + 0.5 - spot.middle[1];
            let start = (row - rows.start) * width;
            for column in left..right {
                let (light, through) = &mut lights[start + column];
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
                let before = *through;
                *through *= 1.0 - hides;
                // Where half of it is hidden is the surface.
                if before >= 0.5 && *through < 0.5 {
                    band[start + column].1 = spot.far;
                }
            }
        }
    }
    for ((pixel, _), (light, _)) in band.iter_mut().zip(lights) {
        *pixel = light.map(|it| (it.min(1.0) * 255.0).round() as u8);
    }
}

impl ScanPicture {
    /// Where in the room the surface is that this pixel shows. Nothing where there is none.
    ///
    /// Spots that hang in the air can come first. [`crossing`] of two pictures does not depend on them.
    pub fn place(&self, [x, y]: [f32; 2]) -> Option<Vector> {
        let [width, height] = self.size;
        if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
            return None;
        }
        let far = self.far[y as usize * width + x as usize];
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
    use super::*;

    const AS_IT_IS: Fit =
        Fit { scale: 1.0, turn: [0.0, 0.0, 0.0, 1.0], at: Vector::new(0.0, 0.0, 0.0) };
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
            let size = size.ln();
            let row = [*x, *y, *z, size, size, size, 1.0, 0.0, 0.0, 0.0, red, green, blue, 9.0];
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
        let scan = Scan::read(&file(0.15, &spots), AS_IT_IS).unwrap();
        let mut rays = Vec::new();
        for from in [from, Vector::new(5.0, 2.0, 4.0)] {
            let camera = Camera::between(from, Vector::new(2.5, 2.0, 0.5));
            let picture = scan.draw(&camera, SIZE);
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
    fn a_scan_is_put_into_the_room() {
        // Half a turn around X, as most scans have the height upside down.
        let fit = Fit { scale: 2.0, turn: [1.0, 0.0, 0.0, 0.0], at: Vector::new(1.0, 5.0, 4.0) };
        let scan = Scan::read(&file(0.1, &[([0.5, 1.0, 1.0], [1.0; 3])]), fit).unwrap();
        let spot = &scan.spots[0];
        assert!((spot.at - Vector::new(2.0, 3.0, 2.0)).length() < 1e-5, "{:?}", spot.at);
        assert!((spot.spread[0] - 0.04).abs() < 1e-5, "{:?}", spot.spread);
    }

    #[test]
    fn a_damaged_file_says_what_is_wrong() {
        let error = |file: &[u8], fit| Scan::read(file, fit).err().unwrap();
        let whole = file(0.1, &[([0.0; 3], [1.0; 3])]);
        assert!(error(&whole[..whole.len() - 1], AS_IT_IS).contains("cut off"));
        assert!(error(b"solid", AS_IT_IS).contains("no .ply"));
        let points = b"ply\nformat binary_little_endian 1.0\nelement vertex 0\nproperty float x\nend_header\n";
        assert!(error(points, AS_IT_IS).contains("gaussian splats"));
        assert!(error(&whole, Fit { scale: 0.0, ..AS_IT_IS }).contains("size in the room"));
        let huge =
            String::from_utf8_lossy(&whole[..80]).replace("vertex 1", "vertex 99999999999999");
        assert!(Scan::read(format!("{huge}\nend_header\n").as_bytes(), AS_IT_IS).is_err());
    }
}
