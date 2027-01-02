//! The icons of everything that has one in QLC+. The classic look has the pictures of QLC+, the modern one its own.
//! All others are from Lucide, through the kit.

use std::sync::{Arc, LazyLock};

use gpui_kit::component::{Icon, Theme};
use gpui_kit::*;
use qlcrs_core::{Fixture, Show};

use crate::settings::Skin;
use crate::theme::{modern_colours, sizes, skin};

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

        const DRAWN: &[&str] =
            &[$(include_str!(concat!("../../../design/modern/icons/", $file, ".svg")),)*];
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
    Dump = "add_dump",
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
    CentralColours = "centralcolours",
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
    LiveEdit = "liveedit",
    LiveEditConsole = "liveedit_vc",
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
    Dimmer = "dimmer",
    EffectFixture = "effect",
    Fan = "fan",
    Flower = "flower",
    Hazer = "hazer",
    Laser = "laser",
    MovingHead = "movinghead",
    Scanner = "scanner",
    Smoke = "smoke",
    Strobe = "strobe",
    BeamBar = "ledbar_beams",
    PixelBar = "ledbar_pixels",
    Expand = "expand",
    Collapse = "collapse",
}

/// These are black or dark blue in QLC+. On a dark background they have a light edge.
const EDGED: &[(QlcIcon, &[u8])] = &[
    (QlcIcon::Beam, include_bytes!("../../../design/icons/on-dark/beam.png")),
    (QlcIcon::CueList, include_bytes!("../../../design/icons/on-dark/cuelist.png")),
    (QlcIcon::Efx, include_bytes!("../../../design/icons/on-dark/efx.png")),
    (QlcIcon::Fan, include_bytes!("../../../design/icons/on-dark/fan.png")),
    (QlcIcon::Fixture, include_bytes!("../../../design/icons/on-dark/fixture.png")),
    (QlcIcon::Flash, include_bytes!("../../../design/icons/on-dark/flash.png")),
    (QlcIcon::Font, include_bytes!("../../../design/icons/on-dark/fonts.png")),
    (QlcIcon::Gobo, include_bytes!("../../../design/icons/on-dark/gobo.png")),
    (QlcIcon::MovingHead, include_bytes!("../../../design/icons/on-dark/movinghead.png")),
];

static ON_DARK: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
    let mut all = IMAGES.clone();
    for &(icon, bytes) in EDGED {
        all[icon as usize] = Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()));
    }
    all
});

/// The tokens of the colours in the icons of the modern look.
pub const INKS: [&str; 8] = [
    "icon-plain",
    "icon-go",
    "icon-no",
    "icon-blue",
    "icon-sand",
    "icon-violet",
    "icon-teal",
    "icon-pink",
];

/// The files have the colours of the light theme.
static MODERN: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| drawn(|file| file.to_owned()));
static MODERN_ON_DARK: LazyLock<Vec<Arc<Image>>> = LazyLock::new(|| {
    let inks = INKS.map(modern_colours);
    drawn(|file| inks.iter().fold(file.to_owned(), |file, [light, dark]| file.replace(light, dark)))
});

fn drawn(coloured: impl Fn(&str) -> String) -> Vec<Arc<Image>> {
    let svg =
        |file: &&str| Arc::new(Image::from_bytes(ImageFormat::Svg, coloured(file).into_bytes()));
    DRAWN.iter().map(svg).collect()
}

impl QlcIcon {
    /// By the type in its definition, as in QLC+.
    pub fn of_fixture(show: &Show, fixture: &Fixture) -> Self {
        // Without one, its channels are dimmers.
        show.definitions.get(&fixture.def).map_or(Self::Dimmer, |def| Self::of_type(&def.kind))
    }

    pub fn of_type(kind: &str) -> Self {
        match kind {
            "Color Changer" => Self::Fixture,
            "Dimmer" => Self::Dimmer,
            "Effect" => Self::EffectFixture,
            "Fan" => Self::Fan,
            "Flower" => Self::Flower,
            "Hazer" => Self::Hazer,
            "Laser" => Self::Laser,
            "Moving Head" => Self::MovingHead,
            "Scanner" => Self::Scanner,
            "Smoke" => Self::Smoke,
            "Strobe" => Self::Strobe,
            "LED Bar (Beams)" => Self::BeamBar,
            "LED Bar (Pixels)" => Self::PixelBar,
            _ => Self::Other,
        }
    }

    /// As large as the text of a button. Style it for another size.
    pub fn image(self) -> Sign {
        Sign { icon: self, ink: None, is_off: false, style: StyleRefinement::default() }
    }

    /// As large as on a tool, and grey where that cannot be used.
    pub fn of_tool(self, enabled: bool, cx: &App) -> Sign {
        Sign { is_off: !enabled, ..self.image() }.size(sizes(cx).sign)
    }

    /// On a colour that does not come from the theme. The modern look draws it like text in `ink` there,
    /// if it has an [outline](Self::outline).
    pub fn image_in(self, ink: Rgba) -> Sign {
        Sign { ink: Some(ink), ..self.image() }
    }

    /// The same picture as in the modern look, in one colour.
    fn outline(self) -> Option<&'static str> {
        Some(match self {
            Self::Lock => "icons/lock.svg",
            Self::Flash => "icons/zap.svg",
            Self::Blackout => "icons/lightbulb-off.svg",
            Self::StopAll => "icons/octagon-x.svg",
            _ => return None,
        })
    }
}

/// An icon in the picture that fits the look and the theme.
#[derive(IntoElement)]
pub struct Sign {
    icon: QlcIcon,
    ink: Option<Rgba>,
    is_off: bool,
    style: StyleRefinement,
}

impl Styled for Sign {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Sign {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = self.ink.filter(|_| skin(cx) == Skin::Modern);
        if let Some((ink, outline)) = ink.zip(self.icon.outline()) {
            let mut icon = Icon::empty().path(outline).size_5().flex_shrink_0().text_color(ink);
            icon.style().refine(&self.style);
            return icon.into_any_element();
        }
        let images = match (skin(cx), Theme::global(cx).is_dark()) {
            (Skin::Classic, false) => &IMAGES,
            (Skin::Classic, true) => &ON_DARK,
            (Skin::Modern, false) => &MODERN,
            (Skin::Modern, true) => &MODERN_ON_DARK,
        };
        let mut image = img(images[self.icon as usize].clone()).size_5().flex_shrink_0();
        if self.is_off {
            image = image.grayscale(true).opacity(0.4);
        }
        image.style().refine(&self.style);
        image.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use qlcrs_core::FIXTURE_KINDS;

    use super::{DRAWN, INKS, QlcIcon, modern_colours};

    /// As `Fixture::iconResource` of QLC+ has them.
    #[test]
    fn each_type_of_fixture_has_the_icon_of_qlc() {
        let icons = [
            ("Color Changer", QlcIcon::Fixture),
            ("Dimmer", QlcIcon::Dimmer),
            ("Effect", QlcIcon::EffectFixture),
            ("Fan", QlcIcon::Fan),
            ("Flower", QlcIcon::Flower),
            ("Hazer", QlcIcon::Hazer),
            ("Laser", QlcIcon::Laser),
            ("Moving Head", QlcIcon::MovingHead),
            ("Scanner", QlcIcon::Scanner),
            ("Smoke", QlcIcon::Smoke),
            ("Strobe", QlcIcon::Strobe),
            ("LED Bar (Beams)", QlcIcon::BeamBar),
            ("LED Bar (Pixels)", QlcIcon::PixelBar),
            ("Other", QlcIcon::Other),
        ];
        for (kind, icon) in icons {
            assert_eq!(QlcIcon::of_type(kind), icon, "{kind}");
        }
    }

    /// In the icons with several colours, which are the same in both themes.
    const KEPT: [&str; 8] =
        ["#2bb8c4", "#3b82f6", "#3fb950", "#8a919d", "#b06cf0", "#e5484d", "#f5b52e", "#ffffff"];

    #[test]
    fn the_icons_only_have_colours_that_the_dark_theme_knows() {
        let inks = INKS.map(|ink| modern_colours(ink)[0]);
        let used: BTreeSet<&str> = (DRAWN.iter())
            .flat_map(|file| file.match_indices('#').map(|(start, _)| &file[start..start + 7]))
            .collect();
        let known: BTreeSet<&str> = inks.into_iter().chain(KEPT).collect();
        assert!(used.is_subset(&known), "{:?}", used.difference(&known));
        assert!(inks.iter().all(|ink| used.contains(ink)), "a colour without an icon");
    }

    /// Colour alone does not tell two kinds apart.
    #[test]
    fn every_kind_of_fixture_has_its_own_picture() {
        let mut kinds = BTreeMap::new();
        for kind in FIXTURE_KINDS {
            let mut shape = DRAWN[QlcIcon::of_type(kind) as usize].to_owned();
            while let Some(start) = shape.find('#') {
                shape.replace_range(start..start + 7, "");
            }
            if let Some(other) = kinds.insert(shape, kind) {
                panic!("{kind} looks like {other}");
            }
        }
    }
}
