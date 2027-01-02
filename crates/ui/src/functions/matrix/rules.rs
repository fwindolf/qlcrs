//! What an edit of a matrix changes besides what the user chose, as in QLC+.

use std::collections::BTreeMap;

use qlcrs_core::{
    Blend, Command, Function, FunctionId, FunctionKind, Matrix, MatrixDrives, RunOrder, Scene,
    Sequence, SequenceStep, Show, SpeedSource, Timing, Values,
};
use qlcrs_language::tr;

pub const MOST_COLOURS: usize = 5;
const RED: u32 = 0xff_0000;
const WHITE: u32 = 0xff_ffff;

/// The colour in a place. Without any, the first one is red.
pub fn colour(matrix: &Matrix, index: usize) -> Option<u32> {
    match matrix.colours.is_empty() {
        true => (index == 0).then_some(RED),
        false => matrix.colours.get(index).copied().flatten(),
    }
}

pub fn set_colour(matrix: &mut Matrix, index: usize, colour: Option<u32>) {
    if matrix.colours.is_empty() {
        matrix.colours.push(Some(RED));
    }
    if matrix.colours.len() <= index {
        matrix.colours.resize(index + 1, None);
    }
    matrix.colours[index] = colour;
}

/// Makes the colours fit after a change. A mask is white, and what is not a colour channel only
/// knows shades of grey. `accepted` is how many colours the pattern uses.
pub fn fit_colours(matrix: &mut Matrix, blend: Blend, accepted: usize) {
    if accepted == 0 || (blend != Blend::Mask && matrix.drives == MatrixDrives::Colour) {
        return;
    }
    for index in 0..MOST_COLOURS {
        let fitting = match blend {
            Blend::Mask if index == 0 => Some(WHITE),
            // QLC+ keeps those that the pattern has no place for, and one more goes.
            Blend::Mask if accepted <= index + 1 => None,
            Blend::Mask => continue,
            _ if index > 0 && accepted <= index => None,
            _ => colour(matrix, index).map(grey),
        };
        if fitting != colour(matrix, index) {
            set_colour(matrix, index, fitting);
        }
    }
}

/// With the weights of QLC+.
fn grey(rgb: u32) -> u32 {
    let [red, green, blue] = [16, 8, 0].map(|shift| rgb >> shift & 0xff);
    (red * 11 + green * 16 + blue * 5) / 32 * 0x01_0101
}

/// Saves a matrix as a sequence with a step for each of its pictures, and the hidden scene that a
/// sequence needs.
pub fn to_sequence(show: &Show, id: FunctionId, steps: Vec<Values>) -> Option<Vec<Command>> {
    let function = show.functions.get(&id)?;
    let FunctionKind::Matrix(matrix) = &function.kind else { return None };
    let group = show.groups.get(&matrix.group?)?;
    let dark = |(&fixture, channels): (_, &BTreeMap<u16, u8>)| {
        (fixture, channels.keys().map(|&channel| (channel, 0)).collect())
    };
    let values = steps.first()?.iter().map(dark).collect();
    let scene = show.next_function_id();
    let sequence = FunctionId(scene.0 + 1);
    let speed = function.speed;
    let fade = |time| if time == 0 { SpeedSource::Function } else { SpeedSource::Step };
    let order = match matrix.order {
        // The steps go there and back already.
        RunOrder::PingPong => RunOrder::Loop,
        order => order,
    };
    let timing = Timing {
        order,
        backward: false,
        fade_in: fade(speed.fade_in),
        fade_out: fade(speed.fade_out),
        duration: SpeedSource::Step,
    };
    let step = |values| SequenceStep { values, speed, ..SequenceStep::default() };
    let steps = steps.into_iter().map(step).collect();
    let hidden = Function {
        name: group.name.clone(),
        hidden: true,
        speed: Default::default(),
        tempo: Default::default(),
        blend: Default::default(),
        kind: FunctionKind::Scene(Scene { values, ..Scene::default() }),
        folder: String::new(),
    };
    let saved = Function {
        name: tr!("{name} Sequence", name = function.name),
        blend: Default::default(),
        kind: FunctionKind::Sequence(Sequence { scene, steps, timing }),
        ..function.clone()
    };
    Some(vec![Command::PutFunction(scene, hidden), Command::PutFunction(sequence, saved)])
}

#[cfg(test)]
mod tests {
    use qlcrs_core::{Blend, Matrix, MatrixDrives, PatternRef, RunOrder};

    use super::{colour, fit_colours, set_colour};

    fn matrix(colours: Vec<Option<u32>>) -> Matrix {
        Matrix {
            group: None,
            pattern: PatternRef::Plain,
            properties: Default::default(),
            colours,
            followed: Default::default(),
            drives: MatrixDrives::Colour,
            order: RunOrder::Loop,
            backward: false,
        }
    }

    #[test]
    fn a_mask_is_white() {
        let mut masked = matrix(vec![Some(0xff_0000), Some(0x00_ff00), Some(1), None, None]);
        fit_colours(&mut masked, Blend::Mask, 2);
        assert_eq!(masked.colours, [Some(0xff_ffff), None, None, None, None]);
    }

    #[test]
    fn a_dimmer_has_only_shades_of_grey() {
        let mut dimmer = matrix(vec![Some(0xff_0000), Some(0xff_ffff), Some(0x00_00ff)]);
        fit_colours(&mut dimmer, Blend::Normal, 2);
        assert_eq!(colour(&dimmer, 0), Some(0xff_0000), "it still drives colours");
        dimmer.drives = MatrixDrives::Dimmer;
        fit_colours(&mut dimmer, Blend::Normal, 2);
        assert_eq!(dimmer.colours, [Some(0x57_5757), Some(0xff_ffff), None]);
    }

    #[test]
    fn a_matrix_without_colours_is_red() {
        let mut new = matrix(vec![]);
        assert_eq!(colour(&new, 0), Some(0xff_0000));
        set_colour(&mut new, 2, Some(5));
        assert_eq!(new.colours, [Some(0xff_0000), None, Some(5)]);
    }
}
