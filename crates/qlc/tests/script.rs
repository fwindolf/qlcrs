//! Scripts of QLC+ 4: read, edited and written.

use qlcrs_core::*;
use qlcrs_qlc::{Import, Library, Skipped, read_project};

const IT: FunctionId = FunctionId(1);

/// As QLC+ 4.14.3 saves it.
const LINES: &str = "<Command>startfunction%3A3%20%2F%2F%20Gr%C3%BCn</Command><Command></Command>\
    <Command>wait%3A1s</Command>";

fn read(attributes: &str, lines: &str) -> Import {
    let file = format!(
        "<Workspace><Engine><Function ID=\"1\" Type=\"Script\" Name=\"Steps\"{attributes}>\
         <Speed FadeIn=\"0\" FadeOut=\"0\" Duration=\"0\"/><Direction>Forward</Direction>\
         <RunOrder>Loop</RunOrder>{lines}</Function>\
         <Function ID=\"2\" Type=\"Video\" Name=\"Clip\"/></Engine></Workspace>"
    );
    read_project(&file, &Library::default()).unwrap()
}

fn with(show: &Show, id: FunctionId, text: &str) -> Show {
    let function =
        Function { kind: FunctionKind::Script(Script::new(text)), ..show.functions[&IT].clone() };
    let mut history = History::new(show.clone());
    history.apply("Test", "Edit", vec![Command::PutFunction(id, function)]).unwrap();
    history.show().clone()
}

fn text(show: &Show, id: FunctionId) -> &str {
    let FunctionKind::Script(script) = &show.functions[&id].kind else { panic!("not a script") };
    script.text()
}

#[test]
fn a_script_stays_the_same_in_the_file() {
    let import = read("", LINES);
    assert_eq!(text(&import.show, IT), "startfunction:3 // Grün\n\nwait:1s");
    let file = import.original.write(&with(&import.show, IT, "wait:1s\r\n\r\n// 100 %: \"ä\"\r\n"));
    let lines = "<Command>wait%3A1s</Command><Command/>\
        <Command>%2F%2F%20100%20%25%3A%20%22%C3%A4%22</Command>";
    let found: String = file.split_inclusive('>').map(str::trim_start).collect();
    assert!(found.contains(lines), "{file}");
    let again = read_project(&file, &Library::default()).unwrap();
    assert_eq!(text(&again.show, IT), "wait:1s\n\n// 100 %: \"ä\"");
}

#[test]
fn a_script_follows_a_function_that_gets_another_number() {
    let import = read("", "<Command>wait%3A1s</Command>");
    // The file has a video with this number, which is not in the show.
    let show = with(&import.show, FunctionId(2), "wait:1");
    let show = with(&show, IT, "startfunction:2\nwait:2");
    let again = read_project(&import.original.write(&show), &Library::default()).unwrap().show;
    let new = again.functions.keys().find(|&&id| id != IT).unwrap();
    assert_eq!(text(&again, IT), format!("startfunction:{}\nwait:2", new.0));
}

#[test]
fn what_a_script_cannot_do_is_listed() {
    // A video cannot play yet.
    let import = read("", "<Command>waitfunctionstop%3A2</Command>");
    assert!(import.show.functions.is_empty());
    let left_out = Skipped::Function { id: IT, name: "Steps".into(), uses: "Video".into() };
    assert!(import.skipped.contains(&left_out), "{:?}", import.skipped);

    // What does not exist does nothing in QLC+ either.
    let import = read("", "<Command>startfunction%3A9</Command><Command>setfixture%3A7</Command>");
    assert!(import.show.functions.contains_key(&IT));
    let values = Skipped::Values { id: IT, name: "Steps".into(), count: 1 };
    assert!(import.skipped.contains(&values), "{:?}", import.skipped);
}

#[test]
fn a_script_of_qlc_5_is_skipped() {
    let import = read(" Version=\"2\"", "<Command>Engine.waitTime(1)%3B</Command>");
    assert!(import.show.functions.is_empty());
    let what = |skipped: &Skipped| matches!(skipped, Skipped::Unsupported { what, .. } if what == "Function/Script");
    assert!(import.skipped.iter().any(what), "{:?}", import.skipped);
}
