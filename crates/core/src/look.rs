//! What a fixture looks like: a small file of our own beside the `.qxf` of QLC+, which stays as it is.
//!
//! It names simple parts with sizes in millimetres, so that a person or an agent can write it from a manual or photos.

use serde::{Deserialize, Serialize};

use crate::{DefKey, Paint};

/// The body of a fixture type. Either `case` for one that stands still, or `base`, `arms` and `head`.
///
/// X goes to the right and Z to where the light goes, as the fixture stands on a table with its light forwards. Y goes up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureLook {
    /// As in the `.qxf`.
    pub maker: String,
    pub model: String,
    /// Where the sizes come from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default = "usual_paint")]
    pub colour: Paint,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub case: Vec<LookPart>,
    /// Stands still, with its feet at a height of 0.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base: Vec<LookPart>,
    /// Turn with pan. They are measured from where the head turns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arms: Vec<LookPart>,
    /// Turns with pan and tilt. It is measured from where it turns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub head: Vec<LookPart>,
    /// Where several heads turn, if each tilts by itself. They look the same, and the first one is the first of the
    /// `.qxf`. Measured as the arms are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heads_at: Vec<[f32; 3]>,
    /// The case hangs in a bow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bracket: bool,
    /// The case has a plate at each end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub feet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lenses: Option<LookLenses>,
}

/// One part, which has exactly one of `box`, `turned`, `yoke` and `fins`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LookPart {
    /// Width, height and depth.
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 3]>,
    /// The outline of something round, as radius and Z, from the back to the front.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turned: Option<Vec<[f32; 2]>>,
    /// Both arms in one piece: the width, how far it goes below where the head turns, and the depth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yoke: Option<[f32; 3]>,
    /// The number of cooling fins all around.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fins: Option<u16>,
    pub at: [f32; 3],
    /// The radius of the edges of a box.
    pub corner: f32,
    /// Dark lines across a box or something round.
    pub ribs: u16,
    /// Instead of the colour of the whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<Paint>,
    /// For a yoke: the radius of the opening for the head, and that of the discs where it hangs.
    pub cut: f32,
    pub round: f32,
    /// For fins: where they begin and end from the middle, and along Z.
    pub radius: [f32; 2],
    pub from: f32,
    pub to: f32,
    /// What is printed on it. It is not drawn yet.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// The lenses in the front, in the order of the heads in the `.qxf`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LookLenses {
    /// How many are in each ring, from the middle.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rings: Vec<u16>,
    /// How many are in each row, from the top, for rows of different length. Each row is in the middle.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<u16>,
    /// Columns and rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<[u16; 2]>,
    /// The diameter of one, and the space to the next.
    pub size: f32,
    pub gap: f32,
    /// Without it, they are in the middle of the front.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f32; 3]>,
    /// The head, counted from 1, that lights the plate behind the lenses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<u16>,
}

// The reader only lets finite numbers through, and JSON has no others.
impl Eq for FixtureLook {}

/// Most fixtures are nearly black.
const USUAL: Paint = Paint(0x3a_3c40);

fn usual_paint() -> Paint {
    USUAL
}

/// Nothing on a stage is larger, in millimetres.
const LARGEST: f32 = 5000.0;
const MOST_PARTS: usize = 64;
const MOST_LENSES: u32 = 1024;

impl LookPart {
    fn check(&self) -> Result<(), String> {
        let kinds =
            [self.size.is_some(), self.turned.is_some(), self.yoke.is_some(), self.fins.is_some()];
        if kinds.into_iter().filter(|is_there| *is_there).count() != 1 {
            return Err("a part needs exactly one of box, turned, yoke and fins".into());
        }
        let sides = self.size.iter().chain(&self.yoke).flatten();
        if sides.clone().any(|side| *side <= 0.0) {
            return Err("a side of a box or yoke is not above 0".into());
        }
        let outline = self.turned.iter().flatten();
        if self.turned.as_ref().is_some_and(|all| !(2..=MOST_PARTS).contains(&all.len())) {
            return Err(format!("an outline needs 2 to {MOST_PARTS} points"));
        }
        if outline.clone().any(|[radius, _]| *radius < 0.0) {
            return Err("a radius is below 0".into());
        }
        if self.fins.is_some()
            && !(0.0 < self.radius[0] && self.radius[0] < self.radius[1] && self.from < self.to)
        {
            return Err("fins need a radius from inside to outside, and from before to".into());
        }
        let others = [self.corner, self.cut, self.round, self.from, self.to];
        let all = sides.chain(outline.flatten()).chain(&self.at).chain(&self.radius).chain(&others);
        within(all.copied())
    }
}

fn within(mut lengths: impl Iterator<Item = f32>) -> Result<(), String> {
    match lengths.find(|length| !(-LARGEST..=LARGEST).contains(length)) {
        Some(length) => Err(format!("{length} mm is too large")),
        None => Ok(()),
    }
}

impl LookLenses {
    fn check(&self) -> Result<(), String> {
        let kinds = [!self.rings.is_empty(), !self.rows.is_empty(), self.grid.is_some()];
        if kinds.into_iter().filter(|is_there| *is_there).count() != 1 {
            return Err("lenses need exactly one of rings, rows and grid".into());
        }
        if self.size <= 0.0 || self.gap < 0.0 {
            return Err("lenses need a size above 0, and no gap below 0".into());
        }
        if self.rings.len() + self.rows.len() > MOST_PARTS {
            return Err(format!("more than {MOST_PARTS} rings or rows"));
        }
        let in_grid = self.grid.map_or(0, |[columns, rows]| u32::from(columns) * u32::from(rows));
        let number =
            in_grid + self.rings.iter().chain(&self.rows).map(|it| u32::from(*it)).sum::<u32>();
        if !(1..=MOST_LENSES).contains(&number) {
            return Err(format!("{number} lenses are not between 1 and {MOST_LENSES}"));
        }
        if self.face == Some(0) {
            return Err("heads are counted from 1".into());
        }
        within(self.at.into_iter().flatten().chain([self.size, self.gap]))
    }
}

impl Default for FixtureLook {
    fn default() -> Self {
        Self {
            maker: String::new(),
            model: String::new(),
            source: String::new(),
            colour: USUAL,
            case: Vec::new(),
            base: Vec::new(),
            arms: Vec::new(),
            head: Vec::new(),
            heads_at: Vec::new(),
            bracket: false,
            feet: false,
            lenses: None,
        }
    }
}

impl FixtureLook {
    /// The fixture type that it is for.
    pub fn key(&self) -> DefKey {
        DefKey::new(&self.maker, &self.model)
    }

    /// Says what is wrong with it, for whoever wrote the file.
    pub fn check(&self) -> Result<(), String> {
        if self.maker.is_empty() || self.model.is_empty() {
            return Err("maker or model is missing".into());
        }
        let has_case = !self.case.is_empty();
        let moves = !self.head.is_empty();
        if has_case == moves || !moves && !(self.base.is_empty() && self.arms.is_empty()) {
            return Err("it needs either a case, or a head with a base and arms".into());
        }
        if moves && (self.bracket || self.feet) {
            return Err("only a case has a bracket or feet".into());
        }
        if !moves && !self.heads_at.is_empty() {
            return Err("heads_at is only for a head that turns".into());
        }
        if self.heads_at.len() == 1 || self.heads_at.len() > MOST_PARTS {
            return Err(format!("heads_at needs 2 to {MOST_PARTS} places"));
        }
        within(self.heads_at.iter().flatten().copied())?;
        for (group, parts) in
            [("case", &self.case), ("base", &self.base), ("arms", &self.arms), ("head", &self.head)]
        {
            if parts.len() > MOST_PARTS {
                return Err(format!("{group}: more than {MOST_PARTS} parts"));
            }
            for (number, part) in (1..).zip(parts) {
                part.check().map_err(|problem| format!("{group}, part {number}: {problem}"))?;
            }
        }
        self.lenses.as_ref().map_or(Ok(()), LookLenses::check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<FixtureLook, String> {
        let look: FixtureLook =
            serde_json::from_str(text).map_err(|problem| problem.to_string())?;
        look.check().map(|()| look)
    }

    #[test]
    fn a_look_comes_back_as_it_was_written() {
        let text = r##"{"maker":"Maker","model":"Head","colour":"#131416","base":[{"box":[222,78,138],"at":[0,39,0]}],
            "arms":[{"yoke":[302,171,80],"cut":126,"round":46}],"head":[{"turned":[[0,-78],[90,70],[0,70]]},
            {"fins":44,"radius":[84,104],"from":-50,"to":-14}],"lenses":{"rings":[1,6,12],"size":35}}"##;
        let look = read(text).unwrap();
        assert_eq!(look.colour, Paint(0x13_1416));
        assert_eq!(read(&serde_json::to_string(&look).unwrap()), Ok(look));
    }

    #[test]
    fn a_wrong_look_says_what_is_wrong() {
        let case =
            |inside: &str| read(&format!(r#"{{"maker":"M","model":"N",{inside}}}"#)).unwrap_err();
        for (inside, problem) in [
            (r#""case":[{"bxo":[1,2,3]}]"#, "unknown field `bxo`"),
            (r#""case":[{}]"#, "case, part 1: a part needs exactly one"),
            (r#""case":[{"box":[1,0,3]}]"#, "not above 0"),
            (r#""case":[{"box":[1,9000,3]}]"#, "9000 mm is too large"),
            (r#""case":[{"box":[1,1,1]}],"head":[{"box":[1,1,1]}]"#, "either a case"),
            (r#""base":[{"box":[1,1,1]}]"#, "either a case"),
            (r#""colour":"red","case":[{"box":[1,1,1]}]"#, "\"red\" is no colour"),
            (r#""case":[{"box":[1,1,1]}],"lenses":{"size":3}"#, "one of rings, rows and grid"),
            (r#""head":[{"box":[1,1,1]}],"heads_at":[[0,0,0]]"#, "needs 2 to 64"),
            (r#""case":[{"box":[1,1,1]}],"lenses":{"grid":[900,900],"size":3}"#, "810000 lenses"),
        ] {
            let said = case(inside);
            assert!(said.contains(problem), "{said}");
        }
        // More than 32 bits can count.
        let many = vec!["65535"; 65_537].join(",");
        let said =
            case(&format!(r#""case":[{{"box":[1,1,1]}}],"lenses":{{"rings":[{many}],"size":3}}"#));
        assert!(said.contains("more than 64 rings"), "{said}");
    }
}
