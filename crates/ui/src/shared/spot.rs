//! Places in the window that the tour points at. Each is found while it is drawn, wherever it stands by then.

use gpui_kit::component::ElementExt as _;
use gpui_kit::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The button with the name of the show, and what is in its menu.
    Project,
    Menu,
    Files,
    Monitor,
    AddressTool,
    FullScreen,
    Live,
    Manual,
    History,
    Areas,
    Search,
    Stop,
    Blackout,
    Mode,
    Settings,
    NewFunction,
    ListedFunctions,
    SceneViews,
    SceneFixtures,
    SceneMore,
    SelectionGroups,
    Steps,
    Console,
    AboutWidgets,
    NewWidget,
    Zoom,
    SecondConsole,
    NewFixture,
    Addresses,
    Channels,
    AboutFixtures,
    DeviceTabs,
    Timeline,
    AddToShow,
    Cues,
}

#[derive(Default)]
struct Wanted {
    spot: Option<Spot>,
    found: Option<(AnyWindowHandle, Bounds<Pixels>)>,
}

impl Global for Wanted {}

/// A button would tell where its label is, so it gets a `div` around it.
pub trait Spotted {
    /// Says that this is the place.
    fn spot(self, spot: Spot) -> Self;
}

impl Spotted for Div {
    fn spot(self, spot: Spot) -> Self {
        self.on_prepaint(told(spot))
    }
}

impl Spotted for Stateful<Div> {
    fn spot(self, spot: Spot) -> Self {
        self.on_prepaint(told(spot))
    }
}

fn told(spot: Spot) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) {
    move |bounds, window, cx| {
        let window = window.window_handle();
        let wanted = cx.default_global::<Wanted>();
        if wanted.spot == Some(spot) {
            wanted.found = Some((window, bounds));
        }
    }
}

/// From now on, this one is looked for.
pub fn look_for(spot: Option<Spot>, cx: &mut App) {
    cx.set_global(Wanted { spot, found: None });
}

/// Where it was drawn in this frame. To call once in a frame, after everything that may have it.
pub fn take_found(window: &Window, cx: &mut App) -> Option<Bounds<Pixels>> {
    let (found_in, bounds) = cx.default_global::<Wanted>().found.take()?;
    (found_in == window.window_handle()).then_some(bounds)
}
