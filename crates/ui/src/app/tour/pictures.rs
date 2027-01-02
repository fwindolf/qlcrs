//! The pictures of the tour, in German and for everybody else in English. `tools/tour` takes them.

use qlcrs_language::spoken;

macro_rules! pictures {
    ($($language:literal: $age:literal $($id:literal)+;)+) => {
        &[$($((
            concat!("tour/", $language, "/", $id, "-", $age, ".webp"),
            include_bytes!(concat!("../../../../../design/tour/", $language, "/", $id, "-", $age, ".webp")),
        ),)+)+]
    };
}

macro_rules! in_both {
    ($($age:literal: $($id:literal)+;)+) => {
        [pictures!($("de": $age $($id)+;)+), pictures!($("en": $age $($id)+;)+)]
    };
}

const PICTURES: [&[(&str, &[u8])]; 2] = in_both! {
    "old": "one-bar" "project-menu" "properties-beside" "colour-edges" "console-fits" "faders-follow" "scene-tiles" "step-widths" "address-map" "settings-page" "green-bar" "find-files" "find-monitor" "find-address-tool" "find-full-screen" "find-live" "find-manual" "find-stop" "find-blackout" "find-new-function" "find-clone" "find-faders" "find-copy-values" "find-new-widget" "find-widget-looks" "find-console-settings" "find-new-fixture" "find-channels" "find-groups" "find-profiles" "find-add-to-show" "find-cues";
    "new": "one-bar" "project-menu" "properties-beside" "colour-edges" "console-fits" "faders-follow" "scene-tiles" "step-widths" "address-map" "settings-page" "green-bar" "find-files" "find-monitor" "find-address-tool" "find-full-screen" "find-live" "find-manual" "find-stop" "find-blackout" "find-look" "find-new-function" "find-clone" "find-faders" "find-copy-values" "find-new-widget" "find-widget-looks" "find-console-settings" "find-new-fixture" "find-channels" "find-groups" "find-profiles" "find-add-to-show" "find-cues" "new-undo" "new-search" "new-many-widgets" "new-align" "new-second-console" "new-central-colours" "new-selection-groups" "new-show-texts" "new-stage" "new-controllers" "new-remap-lines";
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Age {
    /// In QLC+ 4.
    Old,
    New,
}

/// Its name, if there is one.
pub(super) fn picture_of(topic: &str, age: Age) -> Option<&'static str> {
    let language = if spoken().code == "de" { "de" } else { "en" };
    let age = match age {
        Age::Old => "old",
        Age::New => "new",
    };
    let wanted = format!("tour/{language}/{topic}-{age}.webp");
    PICTURES.iter().copied().flatten().find(|(name, _)| *name == wanted).map(|(name, _)| *name)
}

pub(crate) fn picture(name: &str) -> Option<&'static [u8]> {
    PICTURES.iter().copied().flatten().find(|(it, _)| *it == name).map(|(_, bytes)| *bytes)
}
