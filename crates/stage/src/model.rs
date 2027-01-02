//! The body of a fixture type, from its look or from what its `.qxf` says.

use std::collections::BTreeSet;
use std::sync::Arc;

use qlcrs_core::{Fixture, FixtureDef, FixtureLook, LookLenses, LookPart, Paint, Show};

use crate::Moves;
use crate::Vector;
use crate::solid::{Part, Shape, Solid};

/// The space between parts that turn against each other, in metres.
const GAP: f32 = 0.008;

/// What a body is made from, if nobody has described it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Usual<'a> {
    /// Of the fixture, as QLC+ names it.
    pub kind: &'a str,
    /// Width, height and depth in millimetres.
    pub size: [f32; 3],
    pub turns: bool,
    /// Each of its heads tilts by itself.
    pub is_apart: bool,
    /// Columns and rows of its heads. No light comes out of it without any.
    pub heads: [u16; 2],
}

/// Where the light of a head comes out, measured from where the head turns or from the middle of the case.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Opening {
    pub at: Vector,
    pub radius: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub base: Arc<Solid>,
    pub arms: Arc<Solid>,
    /// Each head that tilts by itself, and where it turns from the middle of the arms. Or the case of a fixture that
    /// stands still.
    pub heads: Vec<(Vector, Arc<Solid>)>,
    /// From the plate that it is fixed with to where the head turns. Nothing for a case.
    pub axis: Option<f32>,
    /// One for each head of the fixture. With several in `heads`, each belongs to its own.
    pub openings: Vec<Opening>,
}

/// What QLC+ assumes if the fixture type does not say how large it is.
const SIDE: f32 = 300.0;

/// Width, height and depth in millimetres, as its type says it.
pub fn told_size(def: Option<&FixtureDef>, mode: &str) -> [f32; 3] {
    let size = def.map(|def| def.physical(mode));
    let size = size.map_or([0; 3], |it| [it.width_mm, it.height_mm, it.depth_mm]);
    size.map(|side| if side == 0 { SIDE } else { side as f32 })
}

/// The same as large as the body is drawn.
pub fn body_size(def: Option<&FixtureDef>, mode: &str) -> [f32; 3] {
    sane(def.map_or("", |def| def.kind.as_str()), told_size(def, mode))
}

/// What a fixture looks like, and how it turns. `shining` is how many of its heads give light.
pub fn model_of(show: &Show, fixture: &Fixture, shining: usize) -> (Moves, Model) {
    let def = show.definitions.get(&fixture.def).map(|def| &**def);
    let physical = def.map(|def| def.physical(&fixture.mode));
    let head = |index: u16| def?.head(&fixture.mode, index);
    let heads: Vec<_> = (0..u16::MAX).map_while(head).collect();
    let kind = def.map_or("", |def| def.kind.as_str());
    let moves = Moves::of(kind, heads.iter().any(|head| head.pan.is_some() || head.tilt.is_some()));
    if let Some(look) = show.looks.get(&fixture.def) {
        return (moves, Model::new(look, heads.len()));
    }
    let size = body_size(def, &fixture.mode);
    let [width, height, depth] = size;
    let own = physical.and_then(|it| it.layout).map(|(columns, rows)| [columns, rows]);
    let own = own.filter(|[columns, rows]| usize::from(*columns) * usize::from(*rows) == shining);
    let places = match shining {
        0 => [0; 2],
        _ => own.unwrap_or_else(|| {
            let front = if moves == Moves::Not { [width, height] } else { [width, depth] };
            // Lenses that are left over at the end stay dark.
            layout(shining, front).map(|side| side as u16)
        }),
    };
    let tilts: BTreeSet<_> = heads.iter().filter_map(|head| head.tilt).collect();
    let look = Usual {
        kind,
        size,
        turns: moves == Moves::Head,
        is_apart: shining > 1 && tilts.len() == shining,
        heads: places,
    };
    (moves, Model::new(&look.look(), heads.len()))
}

/// Columns and rows of the heads in a fixture of this size, so that they are as large as they can be.
pub fn layout(heads: usize, [width, height]: [f32; 2]) -> [usize; 2] {
    let heads = heads.max(1);
    let side = (width * height / heads as f32).sqrt().max(f32::EPSILON);
    let [mut columns, mut rows] = [width, height].map(|it| (it / side + 0.5) as usize);
    if rows <= 1 {
        columns = heads;
    }
    if columns <= 1 {
        rows = heads;
    }
    let columns = columns.clamp(1, heads);
    // QLC+ leaves heads out that do not fit.
    [columns, rows.max(heads.div_ceil(columns))]
}

/// The sides of a fixture in millimetres, without the mistakes that some files of QLC+ have, such as 4980 for 498.
fn sane(kind: &str, size: [f32; 3]) -> [f32; 3] {
    let is_long = kind.starts_with("LED Bar");
    let mut at = 0;
    size.map(|side| {
        // Bars are only long in their width.
        let most = if is_long && at == 0 { 3000.0 } else { 1200.0 };
        at += 1;
        let side = if side > most { side / 10.0 } else { side };
        side.clamp(40.0, most)
    })
}

fn paint(Paint(colour): Paint) -> [f32; 3] {
    // As the eye sees it, while the picture is calculated with light.
    [16, 8, 0].map(|shift| ((colour >> shift & 0xff) as f32 / 255.0).powf(2.2))
}

fn metres([x, y, z]: [f32; 3]) -> Vector {
    Vector::new(x, y, z) * 0.001
}

fn part(part: &LookPart, colour: Paint) -> Part {
    let long = |length: f32| length * 0.001;
    let shape = if let Some(size) = part.size {
        let half = metres(size) * 0.5;
        let most = half.x.min(half.y).min(half.z);
        Shape::Box { half, corner: long(part.corner).clamp(0.0, most) }
    } else if let Some(outline) = &part.turned {
        let mut outline: Vec<_> = outline.iter().map(|it| it.map(long)).collect();
        // It is closed along the axis.
        for (end, place) in [(outline[0], 0), (outline[outline.len() - 1], outline.len() + 1)] {
            if end[0] > 0.0 {
                outline.insert(place.min(outline.len()), [0.0, end[1]]);
            }
        }
        Shape::Turned(outline)
    } else if let Some([width, below, depth]) = part.yoke {
        let half = metres([width, below, depth]) * 0.5;
        Shape::Yoke { half, cut: long(part.cut), round: long(part.round) }
    } else {
        Shape::Fins {
            number: f32::from(part.fins.unwrap_or(1).max(1)),
            radius: part.radius.map(long),
            from: long(part.from),
            to: long(part.to),
        }
    };
    Part {
        shape,
        at: metres(part.at),
        colour: paint(part.colour.unwrap_or(colour)),
        ribs: part.ribs.into(),
        head: None,
    }
}

/// Where the lenses are around the middle of the front.
fn places(lenses: &LookLenses) -> Vec<[f32; 2]> {
    let step = (lenses.size + lenses.gap) * 0.001;
    if !lenses.rows.is_empty() {
        let middle = (lenses.rows.len() as f32 - 1.0) / 2.0;
        let row = |(at, &number): (usize, &u16)| {
            let y = (middle - at as f32) * step;
            (0..number).map(move |it| [(f32::from(it) - (f32::from(number) - 1.0) / 2.0) * step, y])
        };
        return lenses.rows.iter().enumerate().flat_map(row).collect();
    }
    if let Some(sides) = lenses.grid {
        let [columns, rows] = sides.map(f32::from);
        let row = |row: u16| {
            (0..sides[0]).map(move |column| {
                // The first one is at the top on the left.
                let x = (f32::from(column) - (columns - 1.0) / 2.0) * step;
                [x, ((rows - 1.0) / 2.0 - f32::from(row)) * step]
            })
        };
        return (0..sides[1]).flat_map(row).collect();
    }
    let mut all = Vec::new();
    let mut radius = 0.0_f32;
    for (ring, &number) in lenses.rings.iter().enumerate() {
        let angle = std::f32::consts::TAU / f32::from(number.max(1));
        let touching = if number > 1 { step / 2.0 / (angle / 2.0).sin() } else { 0.0 };
        radius = if ring == 0 { touching } else { touching.max(radius + step) };
        all.extend((0..number).map(|it| {
            let (sin, cos) = (angle * f32::from(it)).sin_cos();
            [cos * radius, sin * radius]
        }));
    }
    all
}

impl Model {
    /// `heads` is how many the `.qxf` has.
    pub fn new(look: &FixtureLook, heads: usize) -> Self {
        let solid =
            |parts: &[LookPart]| Solid::new(parts.iter().map(|it| part(it, look.colour)).collect());
        let mut openings = vec![Opening::default(); heads];
        let all: Vec<_> = (0..heads).collect();
        let bodies: Vec<_> = if look.heads_at.len() > 1 {
            let each = look.heads_at.iter().enumerate();
            each.map(|(number, at)| {
                let own = all.get(number..=number).unwrap_or_default();
                (metres(*at), Self::head(look, own, &mut openings).into())
            })
            .collect()
        } else {
            vec![(Vector::default(), Self::head(look, &all, &mut openings).into())]
        };
        let (base, arms) = (solid(&look.base), solid(&look.arms));
        let axis = look.case.is_empty().then(|| {
            let top = if base.is_empty() { 0.0 } else { base.middle().y + base.half().y };
            let below = match arms.is_empty() {
                true => {
                    bodies.iter().map(|(_, it): &(_, Arc<Solid>)| it.half().y).fold(0.0, f32::max)
                }
                false => arms.half().y - arms.middle().y,
            };
            top + GAP + below
        });
        Self { base: base.into(), arms: arms.into(), heads: bodies, axis, openings }
    }

    /// The part with the lenses, and where the light of its `owners` comes out of it.
    fn head(look: &FixtureLook, owners: &[usize], openings: &mut [Opening]) -> Solid {
        let parts = if look.case.is_empty() { &look.head } else { &look.case };
        let mut head: Vec<_> = parts.iter().map(|it| part(it, look.colour)).collect();
        let body = Solid::new(head.clone());
        let (middle, half) = (body.middle(), body.half());
        let plain =
            |shape, at| Part { shape, at, colour: paint(look.colour), ribs: 0.0, head: None };
        if look.bracket {
            // A bow over the back, and it goes on to where it is fixed.
            let (side, back) = (half.x + 0.012, half.z + 0.05);
            let arm = Vector::new(0.003, 0.02, back / 2.0);
            for way in [-1.0, 1.0] {
                let at = middle + Vector::new(side * way, 0.0, -back / 2.0);
                head.push(plain(Shape::Box { half: arm, corner: 0.001 }, at));
            }
            let over = Vector::new(side + 0.003, 0.02, 0.003);
            let at = middle + Vector::new(0.0, 0.0, -back);
            head.push(plain(Shape::Box { half: over, corner: 0.001 }, at));
        }
        if look.feet {
            for way in [-1.0, 1.0] {
                let half = Vector::new(0.007, half.y * 1.12, half.z * 1.12);
                let at = middle + Vector::new((body.half().x + 0.007) * way, 0.0, 0.0);
                head.push(plain(Shape::Box { half, corner: 0.003 }, at));
            }
        }
        let front = Vector::new(middle.x, middle.y, middle.z + half.z);
        for owner in owners {
            openings[*owner] = Opening { at: front, radius: half.x.min(half.y) * 0.8 };
        }
        if let Some(lenses) = &look.lenses {
            let at = lenses.at.map_or(front, metres);
            head.extend(glass(lenses, at, owners, openings));
        }
        Solid::new(head)
    }
}

/// The lenses and the plate behind them. `owners` are the heads that light them.
fn glass(lenses: &LookLenses, at: Vector, owners: &[usize], openings: &mut [Opening]) -> Vec<Part> {
    let places = places(lenses);
    let face = lenses.face.and_then(|head| owners.get(usize::from(head) - 1)).copied();
    let others: Vec<_> = owners.iter().copied().filter(|head| Some(*head) != face).collect();
    let radius = lenses.size * 0.000_5;
    let reach = |pick: fn(&[f32; 2]) -> f32| places.iter().map(pick).fold(0.0, f32::max);
    let (wide, high) = (reach(|it| it[0].abs()) + radius, reach(|it| it[1].abs()) + radius);
    let plate = if lenses.rings.is_empty() {
        Shape::Box { half: Vector::new(wide + 0.004, high + 0.004, 0.002), corner: 0.001 }
    } else {
        let edge = reach(|it| it[0].hypot(it[1])) + radius + 0.004;
        Shape::Turned(vec![[0.0, -0.002], [edge, -0.002], [edge, 0.001], [0.0, 0.001]])
    };
    let dark = if face.is_some() { [0.3; 3] } else { [0.01; 3] };
    let mut parts = vec![Part { shape: plate, at, colour: dark, ribs: 0.0, head: face }];
    if let Some(face) = face {
        openings[face] = Opening { at, radius: wide.min(high) };
    }
    // With fewer heads than lenses, each head has several beside each other.
    let owner = |number: usize| number * others.len() / places.len();
    for (number, &[x, y]) in places.iter().enumerate() {
        let (shape, at) = (Shape::Glass { radius: radius * 0.94 }, at + Vector::new(x, y, 0.001));
        let head = others.get(owner(number)).copied();
        parts.push(Part { shape, at, colour: [0.06, 0.065, 0.075], ribs: 0.0, head });
    }
    for (index, &head) in others.iter().enumerate() {
        let own = (0..places.len()).filter(|it| owner(*it) == index).map(|it| places[it]);
        let own: Vec<_> = own.collect();
        if own.is_empty() {
            continue;
        }
        let sum = own.iter().fold([0.0; 2], |sum, it| [sum[0] + it[0], sum[1] + it[1]]);
        let [x, y] = sum.map(|it| it / own.len() as f32);
        let far = own.iter().map(|it| (it[0] - x).hypot(it[1] - y)).fold(0.0, f32::max);
        // A long row lights as one lamp as wide as it is high.
        let radius = (far + radius).min(high.max(radius));
        openings[head] = Opening { at: at + Vector::new(x, y, 0.0), radius };
    }
    parts
}

/// How many lenses fit around each other, for the numbers that fixtures are built with.
fn rings(number: u16) -> Option<Vec<u16>> {
    let all: &[u16] = match number {
        1 => &[1],
        3 => &[3],
        4 => &[4],
        7 => &[1, 6],
        12 => &[3, 9],
        18 => &[6, 12],
        19 => &[1, 6, 12],
        37 => &[1, 6, 12, 18],
        _ => return None,
    };
    Some(all.to_vec())
}

impl Usual<'_> {
    /// A simple body that shows what kind of fixture it is.
    pub fn look(self) -> FixtureLook {
        let Self { kind, size: [width, height, depth], turns, is_apart, heads } = self;
        let number = heads[0] * heads[1];
        let cuboid = |size: [f32; 3], corner: f32| LookPart {
            size: Some(size),
            corner,
            ..LookPart::default()
        };
        // As large as there is room for, and never nothing.
        let lenses = |wide: f32, high: f32| {
            let in_rings = rings(number).filter(|_| wide < high * 1.5 && high < wide * 1.5);
            if let Some(rings) = in_rings {
                let across = match rings[..] {
                    [1] => 1.0,
                    [3] => 2.2,
                    [4] => 2.5,
                    [3, 9] => 4.2,
                    [6, 12] => 5.0,
                    _ => rings.len() as f32 * 2.0 - 1.0,
                };
                let step = wide.min(high) / across;
                let (size, gap) = (step * 0.9, step * 0.1);
                return LookLenses { rings, size, gap, ..LookLenses::default() };
            }
            let step = (wide / f32::from(heads[0])).min(high / f32::from(heads[1]));
            let (size, gap) = (step * 0.88, step * 0.12);
            LookLenses { grid: Some(heads), size, gap, ..LookLenses::default() }
        };
        let shines = number > 0;
        let mut look = FixtureLook { maker: "-".into(), model: kind.into(), ..Default::default() };
        if turns {
            let low = height * 0.2;
            look.base = vec![LookPart {
                at: [0.0, low / 2.0, 0.0],
                ..cuboid([width * 0.85, low, depth * 0.9], low * 0.2)
            }];
            if is_apart {
                return apart(look, [width, height, depth], number);
            }
            let (arm, below) = (width * 0.09, height * 0.43);
            let radius = (width * 0.5 - arm - 4.0).min(height * 0.36).max(10.0);
            look.arms = vec![LookPart {
                yoke: Some([width, below, depth * 0.34]),
                cut: (width * 0.5 - arm).min(below * 0.95),
                round: depth * 0.19,
                ..LookPart::default()
            }];
            let long = depth.clamp(radius * 1.5, radius * 2.6) / 2.0;
            if heads[0] > heads[1] * 2 {
                let size = [width * 0.78, radius * 1.1, radius * 1.1];
                look.head = vec![cuboid(size, radius * 0.1)];
                look.lenses = shines.then(|| lenses(size[0] * 0.95, size[1] * 0.85));
            } else {
                let outline = vec![
                    [0.0, -long],
                    [radius * 0.62, -long],
                    [radius * 0.9, -long * 0.55],
                    [radius, -long * 0.1],
                    [radius, long],
                    [radius * 0.94, long],
                    [radius * 0.94, long * 0.94],
                    [0.0, long * 0.94],
                ];
                look.head =
                    vec![LookPart { turned: Some(outline), ribs: 7, ..LookPart::default() }];
                look.lenses = shines.then(|| LookLenses {
                    at: Some([0.0, 0.0, long * 0.94]),
                    ..lenses(radius * 1.8, radius * 1.8)
                });
            }
            return look;
        }
        let is_can = matches!(kind, "Color Changer" | "Dimmer" | "Other")
            && shines
            && width < height * 1.6
            && height < width * 1.6;
        if is_can {
            let (radius, long) = (width.min(height) / 2.0, depth / 2.0);
            let outline = vec![
                [0.0, -long],
                [radius * 0.7, -long],
                [radius * 0.92, -long * 0.6],
                [radius, long],
                [radius * 0.94, long],
                [radius * 0.94, long * 0.9],
                [0.0, long * 0.9],
            ];
            look.case = vec![LookPart { turned: Some(outline), ribs: 6, ..LookPart::default() }];
            look.bracket = true;
            look.lenses = Some(LookLenses {
                at: Some([0.0, 0.0, long * 0.9]),
                ..lenses(radius * 1.8, radius * 1.8)
            });
        } else {
            let corner = width.min(height).min(depth) * 0.08;
            look.case = vec![cuboid([width, height, depth], corner)];
            look.feet = width > height * 2.5;
            look.lenses = shines.then(|| lenses(width * 0.94, height * 0.86));
        }
        look
    }
}

/// A bar that turns, with heads beside each other that tilt by themselves.
fn apart(mut look: FixtureLook, [width, height, depth]: [f32; 3], number: u16) -> FixtureLook {
    let step = width * 0.92 / f32::from(number);
    let radius = (step * 0.42).min(height * 0.32).max(10.0);
    let below = height * 0.4;
    look.arms = vec![LookPart {
        size: Some([width, below - radius * 0.9, depth * 0.5]),
        at: [0.0, -(below + radius * 0.9) / 2.0, 0.0],
        corner: 6.0,
        ..LookPart::default()
    }];
    let long = (depth * 0.45).clamp(radius * 0.8, radius * 1.4);
    let outline =
        vec![[0.0, -long], [radius * 0.8, -long], [radius, 0.0], [radius, long], [0.0, long]];
    look.head = vec![LookPart { turned: Some(outline), ribs: 5, ..LookPart::default() }];
    let middle = (f32::from(number) - 1.0) / 2.0;
    look.heads_at = (0..number).map(|it| [(f32::from(it) - middle) * step, 0.0, 0.0]).collect();
    look.lenses = Some(LookLenses { rings: vec![1], size: radius * 1.7, ..LookLenses::default() });
    look
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usual(kind: &str, size: [f32; 3], turns: bool, heads: [u16; 2]) -> Model {
        let look = Usual { kind, size, turns, is_apart: false, heads }.look();
        look.check().unwrap();
        Model::new(&look, usize::from(heads[0] * heads[1]))
    }

    #[test]
    fn a_body_without_a_look_is_as_large_as_its_type_says() {
        let model = usual("Moving Head", [300.0, 400.0, 300.0], true, [1, 1]);
        let axis = model.axis.unwrap();
        assert!((0.2..0.3).contains(&axis), "{axis}");
        assert!(model.heads[0].1.half().y + axis < 0.42 && model.arms.half().x <= 0.15);
        let bar = usual("LED Bar (Pixels)", [1000.0, 80.0, 90.0], false, [12, 1]);
        assert!((bar.heads[0].1.half().x - 0.514).abs() < 0.001);
        let lights: Vec<_> = bar.openings.iter().map(|it| it.at.x).collect();
        assert!(lights.is_sorted() && lights[0] < -0.3 && lights[11] > 0.3, "{lights:?}");
    }

    #[test]
    fn every_body_can_be_made_from_wrong_sizes() {
        for kind in ["Moving Head", "Color Changer", "LED Bar (Beams)", "Scanner", "Hazer"] {
            for size in [[1.0, 9.0, 7.0], [240.0, 4980.0, 300.0], [9000.0, 9000.0, 1.0]] {
                let size = sane(kind, size);
                assert!(size.iter().all(|side| (40.0..=3000.0).contains(side)), "{size:?}");
                for heads in [[0, 0], [1, 1], [7, 1], [5, 5], [40, 2]] {
                    for turns in [false, true] {
                        let number = usize::from(heads[0] * heads[1]);
                        assert_eq!(usual(kind, size, turns, heads).openings.len(), number);
                    }
                }
            }
        }
        assert_eq!(sane("Color Changer", [200.0, 4980.0, 200.0])[1], 498.0);
    }

    #[test]
    fn lenses_belong_to_the_heads_in_their_order() {
        let lenses = LookLenses {
            rings: vec![1, 6, 12],
            size: 35.0,
            gap: 3.0,
            face: Some(2),
            ..Default::default()
        };
        let case = vec![LookPart { size: Some([200.0; 3]), ..LookPart::default() }];
        let look = FixtureLook { case, lenses: Some(lenses), ..FixtureLook::default() };
        // One for all lenses, and one for the plate behind them.
        let model = Model::new(&look, 2);
        assert!(model.openings.iter().all(|it| it.radius > 0.09 && it.at.x.abs() < 0.001));
        let each = Model::new(&look, 20);
        assert_eq!(each.openings[0].at.x, 0.0);
        assert!((each.openings[2].at.x - 0.038).abs() < 0.001, "{:?}", each.openings[2]);
    }

    #[test]
    fn heads_that_tilt_by_themselves_have_a_body_each() {
        let size = [640.0, 250.0, 180.0];
        let look = Usual { kind: "Moving Head", size, turns: true, is_apart: true, heads: [5, 1] };
        let look = look.look();
        look.check().unwrap();
        let model = Model::new(&look, 5);
        assert_eq!(model.heads.len(), 5);
        assert!(model.heads[0].0.x < -0.2 && model.heads[4].0.x > 0.2);
        assert!(model.openings.iter().all(|it| it.at.x == 0.0 && it.radius > 0.02));
    }

    #[test]
    fn rows_can_have_different_lengths() {
        let lenses = LookLenses { rows: vec![3, 4, 4, 3], size: 20.0, ..LookLenses::default() };
        let places = places(&lenses);
        assert_eq!(places.len(), 14);
        assert!(places[1][0].abs() < 1e-6 && places[3][1] < places[0][1]);
    }

    #[test]
    fn every_head_has_a_cell() {
        assert_eq!(layout(1, [300.0, 300.0]), [1, 1]);
        assert_eq!(layout(8, [1000.0, 60.0]), [8, 1]);
        assert_eq!(layout(8, [60.0, 1000.0]), [1, 8]);
        assert_eq!(layout(16, [500.0, 500.0]), [4, 4]);
        for heads in 1..40 {
            let [columns, rows] = layout(heads, [500.0, 300.0]);
            assert!(columns * rows >= heads);
        }
    }
}
