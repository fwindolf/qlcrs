use serde::{Deserialize, Serialize};

/// The stage that fixtures stand on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StagePlan {
    /// Width, height and depth, in metres or feet. A flat plan shows width and depth.
    pub size: [u32; 3],
    pub is_in_feet: bool,
    pub view: StageView,
    /// Where the light leaves a moving head, in metres from the place of the fixture. The 3D view
    /// of QLC+ finds it out from its model of a moving head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<[f32; 3]>,
}

// The commands only let finite numbers through.
impl Eq for StagePlan {}

impl StagePlan {
    /// QLC+ divides by the size, and draws a line for each metre.
    pub const LARGEST: u32 = 1000;

    pub(crate) fn is_valid(&self) -> bool {
        self.size.iter().all(|size| (1..=Self::LARGEST).contains(size))
            && self.lens.iter().flatten().all(|number| number.is_finite())
    }

    /// Where a point of a flat plan is once somebody chose the view, as QLC+ 5 does it.
    pub(crate) fn unfold(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let unit = if self.is_in_feet { 304.8 } else { 1000.0 };
        let [_, height, depth] = self.size.map(|size| size as f32 * unit);
        match self.view {
            StageView::Flat => [x, y, z],
            StageView::Top => [x, if z == 0.0 { 1000.0 } else { z }, y],
            StageView::Front => [x, height - y, 1000.0],
            StageView::Right => [0.0, y, depth - x],
            StageView::Left => [0.0, y, x],
        }
    }

    /// Width, height and depth in metres.
    pub fn metres(&self) -> [f32; 3] {
        let unit = if self.is_in_feet { 0.3048 } else { 1.0 };
        self.size.map(|size| size as f32 * unit)
    }

    /// QLC+ 4 knows no height, and nobody has said one since.
    pub fn is_height_unknown(&self, place: &Place) -> bool {
        self.view == StageView::Flat && place.position[2] == 0.0
    }

    /// The lowest corner at the back on the left of a fixture that is not turned, which is what QLC+ saves. From the
    /// left, the floor and the back of the stage, in metres, whatever the view.
    ///
    /// A lamp whose height nobody knows hangs at the top of the stage. `height` is its own.
    pub fn corner(&self, place: &Place, height: f32) -> [f32; 3] {
        let [x, y, z] = place.position.map(|way| way / 1000.0);
        match self.view {
            StageView::Flat if self.is_height_unknown(place) => {
                [x, (self.metres()[1] - height).max(0.0), y]
            }
            StageView::Flat => [x, z, y],
            StageView::Top | StageView::Front | StageView::Right | StageView::Left => [x, y, z],
        }
    }

    /// Puts this corner of a fixture there. The plan from above shows the same.
    pub fn put_corner(&self, place: &mut Place, corner: [f32; 3]) {
        let [x, y, z] = corner.map(|way| way * 1000.0);
        place.position = match self.view {
            // 0 stands for a height that nobody knows.
            StageView::Flat => [x, z, if y == 0.0 { 1.0 } else { y }],
            StageView::Top | StageView::Front | StageView::Right | StageView::Left => [x, y, z],
        };
    }
}

/// What QLC+ starts with.
impl Default for StagePlan {
    fn default() -> Self {
        Self { size: [5, 3, 5], is_in_feet: false, view: StageView::Flat, lens: None }
    }
}

/// From where the plan of the stage is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageView {
    /// The only one of QLC+ 4, where nobody says what up and down on the plan mean. Only the first
    /// two coordinates count, from the top left, and the second one goes along the depth. QLCrs keeps the height in
    /// the third one, where 0 means that nobody knows it.
    #[default]
    Flat,
    Top,
    Front,
    Right,
    Left,
}

/// Where a fixture stands, or one of its heads.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// 0 is also the whole fixture.
    pub head: u16,
    /// The same fixture can stand in several places, for lamps with the same address. 0 is the
    /// fixture itself.
    pub copy: u16,
    /// Only copies have one.
    pub name: String,
    /// In millimetres.
    pub position: [f32; 3],
    /// In degrees, around each axis. The flat plan of QLC+ 4 only shows the second one.
    pub rotation: [f32; 3],
    /// The colour of the filter in front of a lamp that has none itself, as 0xRRGGBB.
    pub gel: Option<u32>,
    /// The angle of the beam in degrees, if it is not the one of the fixture type.
    pub zoom: Option<u16>,
    pub is_hidden: bool,
    pub is_pan_inverted: bool,
    pub is_tilt_inverted: bool,
    /// Cannot be moved by accident.
    pub is_locked: bool,
}

// The commands only let finite numbers through.
impl Eq for Place {}

impl Place {
    /// Of the fixture itself, and not of a copy or a single head.
    pub fn is_own(&self) -> bool {
        self.head == 0 && self.copy == 0
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.position.iter().chain(&self.rotation).all(|number| number.is_finite())
            && self.gel.is_none_or(|colour| colour <= 0xff_ffff)
            // Neither has a place in a file.
            && self.zoom != Some(0)
            && (self.copy > 0 || self.name.is_empty())
    }
}
