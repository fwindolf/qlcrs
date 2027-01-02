//! Files that say what fixtures look like.

use qlcrs_core::DefKey;
use qlcrs_qlc::{Library, read_look, write_look};

/// The examples of the description.
fn examples() -> Vec<&'static str> {
    let parts = include_str!("../looks.md").split("```json").skip(1);
    parts.map(|part| part.split("```").next().unwrap()).collect()
}

#[test]
fn the_examples_of_the_description_can_be_read() {
    assert_eq!(examples().len(), 2);
    for file in examples() {
        let look = read_look(file).unwrap();
        assert_eq!(read_look(&write_look(&look)), Ok(look));
    }
}

#[test]
fn a_mistake_says_where_it_is() {
    let error = |file: &str| read_look(file).unwrap_err().to_string();
    let typo = error(&examples()[0].replace("arms", "amrs"));
    assert!(typo.contains("`amrs`") && typo.contains("line"), "{typo}");
    assert!(read_look(&format!("\u{feff}{}", examples()[0])).is_ok());
    // As editors on Windows end lines.
    assert!(read_look(&examples()[0].replace("\r\n", "\n").replace('\n', "\r\n")).is_ok());
    assert!(read_look(&" ".repeat(2 << 20)).is_err());
}

#[test]
fn an_own_look_goes_first() {
    let folder = std::env::temp_dir().join(format!("qlcrs-looks-{}", std::process::id()));
    let look = |width: u16| {
        let case = format!(r#""case":[{{"box":[{width},100,100]}}]"#);
        read_look(&format!(r#"{{"maker":"Maker","model":"Par 2.0",{case}}}"#)).unwrap()
    };
    let fixtures = folder.join(if cfg!(target_os = "linux") { "fixtures" } else { "Fixtures" });
    std::fs::create_dir_all(&fixtures).unwrap();
    std::fs::write(fixtures.join("Any name.look.json"), write_look(&look(300))).unwrap();
    std::fs::write(fixtures.join("Broken.look.json"), "{").unwrap();

    let mut library = Library::default();
    library.add_look(look(200));
    let failed = library.keep_own_in(folder.clone());
    assert_eq!(failed.len(), 1);
    assert!(failed[0].0.ends_with("Broken.look.json"));
    assert_eq!(**library.look(&DefKey::new("Maker", "Par 2.0")).unwrap(), look(300));
    std::fs::remove_dir_all(folder).unwrap();
}
