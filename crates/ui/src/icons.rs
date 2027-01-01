//! The icons of QLC+, for everything that has one there. The others are from Lucide.

use std::sync::{Arc, LazyLock};

use gpui_kit::component::Theme;
use gpui_kit::*;

macro_rules! icons {
    ($($name:ident = $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum QlcIcon {
            $($name,)*
        }

        static IMAGES: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
            let png = |bytes: &[u8]| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
            vec![$(png(include_bytes!(concat!("../../../design/icons/", $file, ".png"))),)*]
        });
    };
}

icons! {
    New = "filenew",
    Open = "fileopen",
    Global = "global",
    Save = "filesave",
    SaveAs = "filesaveas",
    Import = "fileimport",
    Export = "fileexport",
    Monitor = "monitor",
    FullScreen = "fullscreen",
    Help = "help",
    StopAll = "panic",
    Blackout = "blackout",
    Operate = "operate",
    Design = "design",
    Fixture = "fixture",
    Function = "function",
    Show = "show",
    Console = "virtualconsole",
    Desk = "slidermatrix",
    InputOutput = "input_output",
    Input = "input",
    Scene = "scene",
    Chaser = "chaser",
    Sequence = "sequence",
    Efx = "efx",
    Collection = "collection",
    Matrix = "rgbmatrix",
    Panel = "rgbpanel",
    Audio = "audio",
    Video = "video",
    Script = "script",
    Folder = "folder",
    Startup = "autostart",
    Copy = "editcopy",
    CopyToAll = "editcopyall",
    Paste = "editpaste",
    Delete = "editdelete",
    Check = "check",
    Uncheck = "uncheck",
    Add = "edit_add",
    Remove = "edit_remove",
    Play = "player_play",
    Pause = "player_pause",
    Stop = "player_stop",
    Intensity = "intensity",
    ColourWheel = "colorwheel",
    Effect = "star",
    Gobo = "gobo",
    Shutter = "shutter",
    Speed = "speed",
    Prism = "prism",
    Maintenance = "configure",
    Beam = "beam",
    Pan = "pan",
    Tilt = "tilt",
    Blind = "blind",
    CueList = "cuelist",
    XyPad = "xypad",
    Position = "position",
    Clock = "clock",
    AudioInput = "audioinput",
    Flash = "flash",
    Fade = "fade",
    Group = "group",
    Ungroup = "ungroup",
    Right = "forward",
    Left = "back",
    Up = "up",
    Down = "down",
    Square = "square",
    Close = "fileclose",
    Cut = "editcut",
    Undo = "undo",
    Other = "other",
    Shuffle = "random",
    Button = "button",
    ButtonMatrix = "buttonmatrix",
    Slider = "slider",
    Knob = "knob",
    Animation = "animation",
    Frame = "frame",
    SoloFrame = "soloframe",
    Label = "label",
    AudioTriggers = "audioinput",
    Edit = "edit",
    LiveEdit = "liveedit_vc",
    Rename = "editclear",
    Colour = "color",
    Picture = "image",
    TextColour = "fontcolor",
    Font = "fonts",
    Wizard = "wizard",
    Record = "record",
    Tabs = "tabview",
    DipSwitches = "diptool",
    Remap = "remap",
    Lock = "lock",
    Unlock = "unlock",
    Grid = "grid",
}

/// These are black in QLC+. On a dark background they have a light edge.
const EDGED: &[(QlcIcon, &[u8])] = &[
    (QlcIcon::Beam, include_bytes!("../../../design/icons/on-dark/beam.png")),
    (QlcIcon::CueList, include_bytes!("../../../design/icons/on-dark/cuelist.png")),
    (QlcIcon::Efx, include_bytes!("../../../design/icons/on-dark/efx.png")),
    (QlcIcon::Fixture, include_bytes!("../../../design/icons/on-dark/fixture.png")),
    (QlcIcon::Font, include_bytes!("../../../design/icons/on-dark/fonts.png")),
    (QlcIcon::Gobo, include_bytes!("../../../design/icons/on-dark/gobo.png")),
];

static ON_DARK: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
    let mut all = IMAGES.clone();
    for &(icon, bytes) in EDGED {
        all[icon as usize] = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    }
    all
});

impl QlcIcon {
    /// As large as the text of a button. Style it for another size.
    pub fn image(self) -> Sign {
        Sign { icon: self, style: StyleRefinement::default() }
    }
}

/// An icon in the picture that fits the theme.
#[derive(IntoElement)]
pub struct Sign {
    icon: QlcIcon,
    style: StyleRefinement,
}

impl Styled for Sign {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Sign {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let images = if Theme::global(cx).is_dark() { &ON_DARK } else { &IMAGES };
        let mut image = img(images[self.icon as usize].clone()).size_5().flex_shrink_0();
        image.style().refine(&self.style);
        image
    }
}
