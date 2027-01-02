//! Flat pieces of the scanned room, which light ends on.

use qlcrs_core::{Command, Part, Show, Surface};
use qlcrs_stage::{Fit, Vector};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Fields, needed};
use crate::draft::Draft;
use crate::scan::{Point, fit_of, scan_of};
use crate::values::{parse, write};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SurfaceFields {
    name: Option<String>,
    corners: Option<Vec<Point>>,
}

pub fn put(draft: &mut Draft, old: Option<&str>, fields: Fields) -> Result<Part, String> {
    let SurfaceFields { name, corners } = parse(fields)?;
    let scan = scan_of(&draft.show)?;
    let fit = fit_of(scan)?;
    let name = match (old, name) {
        (Some(old), Some(name)) if name != old => {
            return Err("A surface keeps its name. Delete it and add another one.".into());
        }
        (Some(old), _) => old.to_owned(),
        (None, name) => needed(name, "name")?,
    };
    if old.is_none() && draft.show.surfaces.contains_key(&name) {
        return Err(format!("There is a surface {name} already. Change that one."));
    }
    let before = draft.show.surfaces.get(&name);
    let surface = match (corners, before) {
        (None, Some(before)) => before.clone(),
        (corners, before) => {
            let corners = needed(corners, "corners")?;
            let known = before.map(|before| points_of(&fit, before)).unwrap_or_default();
            // What `read` gives is rounded, and sent back it changes nothing.
            match before.filter(|_| known == corners) {
                Some(before) => before.clone(),
                None => {
                    let corners = corners.into_iter().map(|it| fit.to_scan(it.vector()));
                    Surface { corners: corners.map(|Vector { x, y, z }| [x, y, z]).collect() }
                }
            }
        }
    };
    let scan = scan.file.clone();
    draft.run(vec![Command::PutSurface { name: name.clone(), scan, surface }])?;
    Ok(Part::Surface(name))
}

fn points_of(fit: &Fit, surface: &Surface) -> Vec<Point> {
    let corners = surface.corners.iter().map(|corner| fit.to_stage(Vector::from(*corner)));
    corners.map(Point::of).collect()
}

pub fn read(show: &Show, name: &str) -> Option<Value> {
    let fit = Fit::new(show.scan.as_ref()?)?;
    let corners = points_of(&fit, show.surfaces.get(name)?);
    Some(write(SurfaceFields { name: Some(name.into()), corners: Some(corners) }))
}

pub fn info(show: &Show, name: &str) -> Option<Value> {
    Some(json!({ "middle": Point::of(middle(show, name)?) }))
}

/// Where light for it has to go.
pub fn middle(show: &Show, name: &str) -> Option<Vector> {
    let fit = Fit::new(show.scan.as_ref()?)?;
    show.surfaces.get(name)?.middle().map(|middle| fit.to_stage(Vector::from(middle)))
}
