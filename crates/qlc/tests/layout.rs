//! Files with layouts of controllers.

use std::collections::BTreeSet;

use qlcrs_core::{InputProfile, ProfileControl};
use qlcrs_qlc::{Library, read_layout, write_layout, write_profile};

const PADS: &str = r#"{ "profile": "Maker Pads", "size": [50, 40], "controls": [
    { "first": 7, "at": [10, 10], "shape": "round", "size": [8, 8] } ] }"#;

#[test]
fn the_layouts_that_come_with_qlcrs_have_all_controls() {
    let mut library = Library::default();
    library.add_shipped_layouts();
    let channels = |profile: &str| -> BTreeSet<u32> {
        let layout = library.layout(profile).unwrap();
        assert_eq!(read_layout(&write_layout(layout)).as_ref(), Ok(&**layout));
        layout.placed().map(|control| control.channel).collect()
    };
    // As in the profiles of QLC+.
    let apc = (48..=56).chain(128..=191).chain(228..=235).chain(240..=247).chain([250]);
    assert_eq!(channels("Akai APC Mini mk2"), apc.collect());
    let nano = [0..=7, 16..=23, 32..=39, 41..=46, 48..=55, 58..=62, 64..=71];
    assert_eq!(channels("KORG nanoKONTROL2"), nano.into_iter().flatten().collect());
}

#[test]
fn a_mistake_says_where_it_is() {
    let error = |file: &str| read_layout(file).unwrap_err().to_string();
    let typo = error(&PADS.replace("first", "fist"));
    assert!(typo.contains("`fist`") && typo.contains("line 2"), "{typo}");
    let wrong = PADS.replace("50, 40", "50, 10").replace("8, 8", "8, 0");
    assert_eq!(
        error(&wrong),
        "Entry 1 has a size that is not above 0, or a place that is no number."
    );
    let two = PADS.replace("Maker Pads", "").replace("50, 40", "5, 4");
    assert_eq!(
        error(&two),
        "The layout does not say which input profile it is for. \
         The controller has to be between 10 and 3000 mm in size."
    );
    assert!(read_layout(&format!("\u{feff}{PADS}")).is_ok());
    assert!(read_layout(&" ".repeat(2 << 20)).is_err());
}

#[test]
fn an_own_layout_stands_beside_the_profile_and_goes_first() {
    let folder = std::env::temp_dir().join(format!("qlcrs-layouts-{}", std::process::id()));
    let profile = InputProfile {
        manufacturer: "Maker".into(),
        model: "Pads 2.0".into(),
        controls: [(7, ProfileControl::default())].into(),
        ..InputProfile::default()
    };
    let layout = |size: &str| {
        let file = PADS.replace("Maker Pads", "Maker Pads 2.0").replace("50, 40", size);
        read_layout(&file).unwrap()
    };
    let mut library = Library::default();
    library.add_layout(layout("50, 40"));
    assert_eq!(library.keep_own_in(folder.clone()), []);
    let file = library.file_of_layout(&profile).unwrap();
    assert_eq!(file.file_name().unwrap(), "Maker-Pads2.0.layout.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, write_layout(&layout("60, 40"))).unwrap();
    std::fs::write(file.with_file_name("Maker-Pads2.0.qxi"), write_profile(&profile)).unwrap();
    std::fs::write(file.with_file_name("Broken.layout.json"), "{").unwrap();

    let mut again = Library::default();
    again.add_layout(layout("50, 40"));
    let failed = again.keep_own_in(folder.clone());
    assert_eq!(failed.len(), 1);
    assert!(failed[0].0.ends_with("Broken.layout.json"));
    assert_eq!(again.layout("Maker Pads 2.0").unwrap().size, [60.0, 40.0]);
    assert_eq!(again.file_of_layout(&profile), Some(file));
    assert!(again.profile("Maker Pads 2.0").is_some());
    std::fs::remove_dir_all(folder).unwrap();
}
