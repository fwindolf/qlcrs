use serde::{Deserialize, Serialize};

/// A scan of the room that the stage is in, and how it is put around the stage.
///
/// A point of the file is first made larger, then turned, then moved. The result is in metres: X to the right as the
/// audience sees it, Y up from the floor, and Z to the audience, from the back left corner of the stage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomScan {
    /// A `.ply` file with gaussian splats. Seen from the folder of the project, if it is in there.
    pub file: String,
    /// Metres for a length of 1 in the file.
    pub scale: f32,
    /// A quaternion as X, Y, Z and W.
    pub turn: [f32; 4],
    pub at: [f32; 3],
}

// The commands only let finite numbers through.
impl Eq for RoomScan {}

impl RoomScan {
    /// Nothing that somebody can walk through is larger or smaller than this, whatever its file counts in.
    const SCALES: std::ops::RangeInclusive<f32> = 1e-5..=1e5;

    /// Files and other programs can bring one that is not.
    pub fn is_valid(&self) -> bool {
        let length: f32 = self.turn.iter().map(|part| part * part).sum();
        !self.file.is_empty()
            && Self::SCALES.contains(&self.scale)
            && (1e-6..1e6).contains(&length)
            && self.at.iter().all(|number| number.is_finite())
    }
}
