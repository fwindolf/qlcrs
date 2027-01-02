//! What the tour tells, for somebody who knows QLC+ 4. Each topic points at its place in the window.

use qlcrs_core::FunctionKind;
use qlcrs_language::text;

use super::super::Page;
use super::super::preferences::Chapter;
use crate::functions::Fits;
use crate::shared::spot::Spot;

pub(super) struct Topic {
    /// Names its row in the list.
    pub id: &'static str,
    pub title: &'static str,
    /// How it was in QLC+ 4 for what has changed, and where it is for the rest.
    pub note: &'static str,
    /// Empty if the note says it all.
    pub text: &'static str,
    pub place: Place,
}

impl Topic {
    /// What somebody from QLC+ may search it by, and its texts do not say.
    pub fn words(&self) -> &'static [&'static str] {
        match self.id {
            "find-new-widget" => &[
                text!("Button"),
                text!("Button matrix"),
                text!("Slider"),
                text!("Slider matrix"),
                text!("Knob"),
                text!("Speed dial"),
                text!("XY pad"),
                text!("Cue list"),
                text!("Animation"),
                text!("Frame"),
                text!("Solo frame"),
                text!("Label"),
                text!("Audio triggers"),
                text!("Clock"),
            ],
            "find-new-function" => &[
                text!("Scene"),
                text!("Chaser"),
                text!("Sequence"),
                text!("EFX"),
                text!("Collection"),
                text!("RGB Matrix"),
                text!("Script"),
                text!("Audio"),
                text!("Video"),
            ],
            "find-console-settings" => &[text!("Grand master")],
            "green-bar" => &[text!("Design")],
            _ => &[],
        }
    }
}

/// Where the window has to be for it.
#[derive(Clone, Copy)]
pub(super) enum Place {
    Bar(Spot),
    /// In the menu of the project.
    Menu(Spot),
    Page(Page, Spot),
    Scene(Spot),
    Steps(Spot),
    Settings(Chapter),
}

impl Place {
    pub fn spot(self) -> Spot {
        match self {
            Self::Bar(spot)
            | Self::Menu(spot)
            | Self::Page(_, spot)
            | Self::Scene(spot)
            | Self::Steps(spot) => spot,
            Self::Settings(_) => Spot::Settings,
        }
    }

    pub fn page(self) -> Option<Page> {
        match self {
            Self::Page(page, _) => Some(page),
            Self::Scene(_) | Self::Steps(_) => Some(Page::Functions),
            _ => None,
        }
    }

    /// The bar and its menu are there in every window.
    pub fn needs_room(self) -> bool {
        !matches!(self, Self::Bar(_) | Self::Menu(_))
    }

    /// What has to be open there, and what is missing if the show has none.
    pub fn example(self) -> Option<(Fits, &'static str)> {
        match self {
            Self::Scene(_) => Some((
                |kind| matches!(kind, FunctionKind::Scene(scene) if !scene.values.is_empty()),
                text!("This show has no scene with fixtures yet."),
            )),
            Self::Steps(_) => Some((
                |kind| match kind {
                    FunctionKind::Chaser(chaser) => !chaser.steps.is_empty(),
                    FunctionKind::Sequence(sequence) => !sequence.steps.is_empty(),
                    _ => false,
                },
                text!("This show has no chaser with steps yet."),
            )),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Changed,
    Moved,
    Added,
}

impl Part {
    pub const ALL: [Self; 3] = [Self::Changed, Self::Moved, Self::Added];

    pub fn title(self) -> &'static str {
        match self {
            Self::Changed => text!("What has changed"),
            Self::Moved => text!("Where to find it"),
            Self::Added => text!("What is new"),
        }
    }

    pub fn topics(self) -> &'static [Topic] {
        match self {
            Self::Changed => CHANGED,
            Self::Moved => MOVED,
            Self::Added => ADDED,
        }
    }
}

const CHANGED: &[Topic] = &[
    Topic {
        id: "one-bar",
        title: text!("One bar for everything"),
        note: text!("Tools in two rows at the top, the areas as tabs at the bottom"),
        text: text!(
            "The areas are tabs at the top, in one line with Search, Stop all and Blackout. So the page below is higher. \
             A double click on a tab still opens the area in a window of its own."
        ),
        place: Place::Bar(Spot::Areas),
    },
    Topic {
        id: "project-menu",
        title: text!("A menu behind the name of the show"),
        note: text!("A button in the toolbar for each tool"),
        text: text!(
            "What you need only now and then is in this menu, with its name. What you need all the time stays in the bar."
        ),
        place: Place::Menu(Spot::Menu),
    },
    Topic {
        id: "properties-beside",
        title: text!("Properties beside the console"),
        note: text!("A double click opens a window for one widget, and changes count after OK"),
        text: text!(
            "Select a widget, and its caption, function and color are here. What you change counts at once, and the \
             console stays in sight. “All properties…” or a double click opens the window that you know."
        ),
        place: Place::Page(Page::Console, Spot::AboutWidgets),
    },
    Topic {
        id: "colour-edges",
        title: text!("Colors as an edge"),
        note: text!("The color fills the whole button"),
        text: text!(
            "The color of a button is a wide edge at its bottom. So you can read the text on every color, and see \
             whether the button is on. The settings of the Virtual Console can fill the buttons again."
        ),
        place: Place::Page(Page::Console, Spot::Console),
    },
    Topic {
        id: "console-fits",
        title: text!("The console fits the window"),
        note: text!("It has a fixed size, and you scroll"),
        text: text!(
            "While you build it, the console gets as small as the window needs, so that you see all of it. Once you zoom \
             here, it keeps your size."
        ),
        place: Place::Page(Page::Console, Spot::Zoom),
    },
    Topic {
        id: "faders-follow",
        title: text!("Faders don’t jump"),
        note: text!("A click beside the handle moves it there"),
        text: text!(
            "A fader goes on from where it is when you drag it. So a slip doesn’t change the light."
        ),
        place: Place::Page(Page::Console, Spot::Console),
    },
    Topic {
        id: "scene-tiles",
        title: text!("A scene shows its light"),
        note: text!("A tab full of faders for each fixture"),
        text: text!(
            "You see all fixtures at once, each in the color that the scene gives it. Select some: their faders are \
             below, their colors and positions on the right."
        ),
        place: Place::Scene(Spot::SceneFixtures),
    },
    Topic {
        id: "step-widths",
        title: text!("Steps as wide as they last"),
        note: text!("A table of times"),
        text: text!(
            "The strip shows the rhythm of the whole chaser. The table is below it, and the times of the selected steps \
             are on the right."
        ),
        place: Place::Steps(Spot::Steps),
    },
    Topic {
        id: "address-map",
        title: text!("A map of the addresses"),
        note: text!("Only the list of the fixtures"),
        text: text!(
            "Each fixture is as long as its channels, so you see where there is room. A click selects it, and what you \
             can do with it is on the right."
        ),
        place: Place::Page(Page::Fixtures, Spot::Addresses),
    },
    Topic {
        id: "settings-page",
        title: text!("Settings on one page"),
        note: text!("Several windows, each with OK and Cancel"),
        text: text!(
            "The settings of the show and those of this computer are in one list. What you choose counts at once."
        ),
        place: Place::Settings(Chapter::Console),
    },
    Topic {
        id: "green-bar",
        title: text!("A green bar during the show"),
        note: text!("Only the button tells the mode"),
        text: text!(
            "“Operate” starts the show. Then the whole bar is green, and you see the mode from afar."
        ),
        place: Place::Bar(Spot::Mode),
    },
];

const IN_MENU: &str = text!("In the menu of the show");

const MOVED: &[Topic] = &[
    Topic {
        id: "find-files",
        title: text!("New, Open and Save as"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::Files),
    },
    Topic {
        id: "find-monitor",
        title: text!("Monitor"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::Monitor),
    },
    Topic {
        id: "find-address-tool",
        title: text!("Address tool"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::AddressTool),
    },
    Topic {
        id: "find-full-screen",
        title: text!("Full screen"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::FullScreen),
    },
    Topic {
        id: "find-live",
        title: text!("Dump DMX and Live edit"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::Live),
    },
    Topic {
        id: "find-manual",
        title: text!("Manual of QLC+"),
        note: IN_MENU,
        text: "",
        place: Place::Menu(Spot::Manual),
    },
    Topic {
        id: "find-stop",
        title: text!("Stop all functions"),
        note: text!("In the bar, with its fade times behind the arrow"),
        text: "",
        place: Place::Bar(Spot::Stop),
    },
    Topic {
        id: "find-blackout",
        title: text!("Blackout"),
        note: text!("In the bar, beside Stop all"),
        text: "",
        place: Place::Bar(Spot::Blackout),
    },
    Topic {
        id: "find-look",
        title: text!("Light and dark, Classic and Modern"),
        note: text!("In the settings, under “Look”"),
        text: "",
        place: Place::Settings(Chapter::Look),
    },
    Topic {
        id: "find-new-function",
        title: text!("New functions and the wizard"),
        note: text!("Behind “New”, below the list"),
        text: "",
        place: Place::Page(Page::Functions, Spot::NewFunction),
    },
    Topic {
        id: "find-clone",
        title: text!("Startup function, clone and delete"),
        note: text!("Below the list, for what is selected"),
        text: "",
        place: Place::Page(Page::Functions, Spot::ListedFunctions),
    },
    Topic {
        id: "find-faders",
        title: text!("The faders of all fixtures in a scene"),
        note: text!("Under “Faders”, above the fixtures"),
        text: "",
        place: Place::Scene(Spot::SceneViews),
    },
    Topic {
        id: "find-copy-values",
        title: text!("Copy values, enable all channels"),
        note: text!("Behind “…”, above the fixtures of a scene"),
        text: "",
        place: Place::Scene(Spot::SceneMore),
    },
    Topic {
        id: "find-new-widget",
        title: text!("New widgets"),
        note: text!("Behind “Widget”, below the console"),
        text: "",
        place: Place::Page(Page::Console, Spot::NewWidget),
    },
    Topic {
        id: "find-widget-looks",
        title: text!("Color, picture and font of widgets"),
        note: text!("On the right, for what is selected"),
        text: "",
        place: Place::Page(Page::Console, Spot::AboutWidgets),
    },
    Topic {
        id: "find-console-settings",
        title: text!("Virtual Console settings"),
        note: text!("In the settings, under “Virtual Console”"),
        text: "",
        place: Place::Settings(Chapter::Console),
    },
    Topic {
        id: "find-new-fixture",
        title: text!("New fixtures"),
        note: text!("Below the list"),
        text: "",
        place: Place::Page(Page::Fixtures, Spot::NewFixture),
    },
    Topic {
        id: "find-channels",
        title: text!("Channel properties and remapping"),
        note: text!("Above the addresses"),
        text: "",
        place: Place::Page(Page::Fixtures, Spot::Channels),
    },
    Topic {
        id: "find-groups",
        title: text!("Fixture groups"),
        note: text!("On the right, for the selected fixtures"),
        text: "",
        place: Place::Page(Page::Fixtures, Spot::AboutFixtures),
    },
    Topic {
        id: "find-profiles",
        title: text!("Input profiles"),
        note: text!("Under “Profile”"),
        text: "",
        place: Place::Page(Page::Devices, Spot::DeviceTabs),
    },
    Topic {
        id: "find-add-to-show",
        title: text!("Functions, sounds and videos for a show"),
        note: text!("Behind “Add”, above the timeline"),
        text: "",
        place: Place::Page(Page::Shows, Spot::AddToShow),
    },
    Topic {
        id: "find-cues",
        title: text!("The cue stack of Simple Desk"),
        note: text!("Beside the faders"),
        text: "",
        place: Place::Page(Page::Desk, Spot::Cues),
    },
];

const ADDED: &[Topic] = &[
    Topic {
        id: "new-undo",
        title: text!("Undo and redo"),
        note: text!("In the bar"),
        text: text!(
            "You can take back every edit, also one of many things at once. That’s why deleting asks nothing. Starting, \
             stopping and faders are not taken back."
        ),
        place: Place::Bar(Spot::History),
    },
    Topic {
        id: "new-search",
        title: text!("Search in the whole show"),
        note: text!("In the bar"),
        text: text!(
            "It finds functions, widgets and fixtures. You can open what it finds, or start and stop it right there."
        ),
        place: Place::Bar(Spot::Search),
    },
    Topic {
        id: "new-many-widgets",
        title: text!("Change many widgets at once"),
        note: text!("Beside the console"),
        text: text!(
            "Select several widgets, and what you set here goes to all of them. “Select” in the context menu finds the \
             ones for the same fixtures, the same type or with the same color."
        ),
        place: Place::Page(Page::Console, Spot::AboutWidgets),
    },
    Topic {
        id: "new-align",
        title: text!("Align and swap widgets"),
        note: text!("In the context menu of the console"),
        text: text!(
            "Select several widgets. The context menu lines them up, gives them the same distance or lets them \
             change places."
        ),
        place: Place::Page(Page::Console, Spot::Console),
    },
    Topic {
        id: "new-second-console",
        title: text!("A second console"),
        note: text!("At the console"),
        text: text!(
            "Build another console while the first one runs the show, and change over when it’s ready. Keys and pads \
             belong to the one in use."
        ),
        place: Place::Page(Page::Console, Spot::SecondConsole),
    },
    Topic {
        id: "new-central-colours",
        title: text!("Central colors"),
        note: text!("Behind “New”, below the functions"),
        text: text!(
            "Add a color behind “New” that many scenes and matrices share. Change it in one place, and it changes in \
             all of them, also while they run."
        ),
        place: Place::Page(Page::Functions, Spot::NewFunction),
    },
    Topic {
        id: "new-selection-groups",
        title: text!("Selection groups"),
        note: text!("Above the fixtures of a scene"),
        text: text!(
            "Keep the fixtures that you have selected as a group. One click selects them again, in every scene."
        ),
        place: Place::Scene(Spot::SelectionGroups),
    },
    Topic {
        id: "new-show-texts",
        title: text!("Texts and sound in the timeline"),
        note: text!("In Shows"),
        text: text!(
            "Texts above the tracks name the parts of a song, and labels from Audacity can be imported. A sound shows \
             how loud it is and where that changes."
        ),
        place: Place::Page(Page::Shows, Spot::Timeline),
    },
    Topic {
        id: "new-stage",
        title: text!("The stage in 3D"),
        note: text!("In the monitor"),
        text: text!(
            "The monitor has a 3D view with the beams of your fixtures. A scan of the room can be the stage."
        ),
        place: Place::Menu(Spot::Monitor),
    },
    Topic {
        id: "new-controllers",
        title: text!("A picture of the controller"),
        note: text!("In Inputs/Outputs, under “Profile”"),
        text: text!(
            "Under “Profile”, a controller that QLCrs has a drawing of looks like the real one. So you find a pad by \
             its place, and not by its number."
        ),
        place: Place::Page(Page::Devices, Spot::DeviceTabs),
    },
    Topic {
        id: "new-remap-lines",
        title: text!("Remap fixtures with lines"),
        note: text!("Above the addresses"),
        text: text!(
            "With “Connect by dragging”, you draw a line from the old fixture to the new one. One button clones all that are \
             not connected yet."
        ),
        place: Place::Page(Page::Fixtures, Spot::Channels),
    },
];
