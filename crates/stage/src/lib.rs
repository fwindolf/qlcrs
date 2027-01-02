//! Draws the stage in three dimensions, with the beams of the fixtures.
//!
//! Lengths are in metres. X goes to the right as the audience sees it, Y goes up, and Z comes towards the
//! audience, as in QLC+ 5. The corner at the back on the left of the floor is 0.

mod camera;
mod fit;
mod flat;
mod measure;
mod model;
mod picture;
mod pose;
mod scan;
mod solid;
mod vector;
mod wall;
mod yoke;

pub use camera::{Camera, Ray, Side};
pub use fit::{Fit, Shown, Stands};
pub use flat::Flat;
pub use measure::{Aim, ENOUGH, Found, measure};
pub use model::{Model, Opening, Usual, body_size, layout, model_of, told_size};
pub use picture::{Beam, Body, Scene, draw};
pub use pose::{Pose, corner, is_height_unknown, put_corner, stage_size};
pub use scan::{Scan, ScanPicture, TOO_NEAR, crossing};
pub use solid::{Part, Shape, Solid};
pub use vector::Vector;
pub use wall::Wall;
pub use yoke::{Moves, Points, aim, pivot, ranges};
