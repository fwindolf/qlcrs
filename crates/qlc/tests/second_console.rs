//! The second console, which QLC+ does not have. It stands behind what QLC+ reads, and beside the file.

use qlcrs_core::{
    Command, ConsoleSize, FixtureId, FunctionId, Show, Slider, SliderDrives, SpareConsole,
    WidgetId, WidgetKind,
};
use qlcrs_qlc::{Companion, Import, Library, Skipped, read_project_with};

const SHOW: &str = include_str!("show.qxw");

fn read(file: &str, companion: &Companion) -> Import {
    read_project_with(file, &Library::default(), companion).unwrap()
}

/// As QLC+ leaves it when it saves.
fn in_qlc(file: &str) -> &str {
    file.split_inclusive("</Workspace>").next().unwrap()
}

/// The show with a copy of its console that has lost one widget.
fn with_copy(import: &Import) -> (Show, WidgetId) {
    let mut show = import.show.clone();
    let widgets = show.console.clone();
    let (&lost, _) = widgets.iter().rfind(|(_, widget)| widget.frame().is_none()).unwrap();
    let spare = SpareConsole { widgets, size: show.console_size, is_first: false };
    let commands = [
        Command::SetSpare(Some(Box::new(spare))),
        Command::InSpare(Box::new(Command::RemoveWidget(lost))),
    ];
    show.apply(&commands).unwrap();
    (show, lost)
}

#[test]
fn both_consoles_come_back_and_qlc_gets_the_one_in_use() {
    check(SHOW);
}

#[test]
fn both_consoles_of_qlc_5_come_back() {
    check(&SHOW.replace("4.14.3", "5.0.0"));
}

fn check(file: &str) {
    let import = read(file, &Companion::default());
    let (mut show, lost) = with_copy(&import);
    let files = [&show, &import.show].map(|show| import.original.write(show));
    assert_eq!(in_qlc(&files[0]), in_qlc(&files[1]));
    for is_changed_over in [false, true] {
        if is_changed_over {
            show.apply(&[Command::SwapConsoles]).unwrap();
        }
        let file = import.original.write(&show);
        let companion = Companion::read(&import.original.companion(&show).write()).unwrap();
        let back = import.original.read_back(&show, &file, &Library::default(), &companion);
        let back = back.unwrap();
        assert_eq!(back.changed, Vec::<String>::new());
        let spare = back.show.spare.as_ref().unwrap();
        assert_eq!(spare.is_first, is_changed_over);
        assert_eq!(spare.widgets.contains_key(&lost), is_changed_over);
        assert_eq!(back.show.console.contains_key(&lost), !is_changed_over);

        // A copy of the project alone has both.
        let inside = Companion::in_project(&file).unwrap().unwrap();
        assert_eq!(read(&file, &inside).show.spare, back.show.spare);
        let file = in_qlc(&file);
        assert_eq!(read(file, &companion).show.spare, back.show.spare);
        let without = read(file, &Companion::default()).show;
        assert_eq!((without.console, without.spare), (back.show.console, None));
        assert!(companion.unknown_to_qlc(false).contains(&"the second console".to_owned()));
    }
}

#[test]
fn a_widget_lets_go_of_a_function_that_is_another_one_now() {
    let import = read(SHOW, &Companion::default());
    let (show, _) = with_copy(&import);
    let spare = show.spare.as_ref().unwrap();
    let id: FunctionId =
        spare.widgets.values().flat_map(|widget| widget.functions()).next().unwrap();
    let users = |show: &Show| {
        let widgets = show.spare.as_ref().unwrap().widgets.values();
        widgets.filter(|widget| widget.functions().any(|used| used == id)).count()
    };
    assert_ne!(users(&show), 0);
    let function = &show.functions[&id];
    let (file, companion) = (import.original.write(&show), import.original.companion(&show));
    let named = |name: &str| file.replace(&format!("Name=\"{}\"", function.name), name);
    let renamed = read(&named("Name=\"Other\""), &companion);
    assert_eq!(renamed.show.functions[&id].name, "Other");
    assert_eq!(users(&renamed.show), users(&show), "it has only got another name");

    let (kind, name) = (function.kind.name(), &function.name);
    let old = format!("Type=\"{kind}\" Name=\"{name}\"");
    assert!(file.contains(&old), "{old}");
    let other = if kind == "Collection" { "Script" } else { "Collection" };
    let back = read(&file.replace(&old, &format!("Type=\"{other}\" Name=\"Other\"")), &companion);
    assert_eq!(back.show.functions[&id].name, "Other");
    assert_eq!(users(&back.show), 0);
    let is_told = |skipped: &Skipped| matches!(skipped, Skipped::WidgetFunction { id: gone, .. } if *gone == id);
    assert!(back.skipped.iter().any(is_told), "{:?}", back.skipped);
}

/// The same with a fixture. What QLCrs did not know in the console has the old numbers, so it goes, too.
#[test]
fn a_widget_lets_go_of_a_fixture_that_is_another_one_now() {
    let file = SHOW.replacen("<Button ", "<Button Unknown=\"kept\" ", 1);
    let import = read(&file, &Companion::default());
    let (show, _) = with_copy(&import);
    let (file, companion) = (import.original.write(&show), import.original.companion(&show));
    let id = FixtureId(0);
    let is_used = |show: &Show| {
        show.spare.as_ref().unwrap().widgets.values().any(|widget| match &widget.kind {
            WidgetKind::Slider(Slider { drives: SliderDrives::Level(level), .. }) => {
                level.channels.iter().any(|(fixture, _)| *fixture == id)
            }
            _ => false,
        })
    };
    assert!(is_used(&show));
    let old = "<Model>Generic RGBW</Model>\n   <Mode>RGBW Dimmer</Mode>\n   <ID>0</ID>\n   <Name>Front</Name>";
    assert!(file.contains(old));
    for (model, name) in [("Other", "Other"), ("Other", "Front"), ("Generic RGBW", "Other")] {
        let new = old.replace("Generic RGBW", model).replace("Front", name);
        let back = read(&file.replacen(old, &new, 1), &companion);
        assert_eq!(back.show.fixtures[&id].name, name);
        let is_same = model != name;
        assert_eq!(is_used(&back.show), is_same, "{model} {name}");
        let mut show = back.show.clone();
        show.apply(&[Command::SwapConsoles]).unwrap();
        let file = back.original.write(&show);
        assert_eq!(in_qlc(&file).contains("Unknown"), is_same, "{model} {name}");
    }
}

#[test]
fn each_console_has_its_size_and_the_show_has_one_grand_master() {
    let import = read(SHOW, &Companion::default());
    let (mut show, _) = with_copy(&import);
    let size = ConsoleSize { width: 800, height: 600 };
    show.spare.as_mut().unwrap().size = size;
    let (file, companion) = (import.original.write(&show), import.original.companion(&show));
    let changed = file.replacen("ValueMode=\"Reduce\"", "ValueMode=\"Limit\"", 1);
    assert_ne!(changed, file);
    let back = read(&changed, &companion).show;
    assert_eq!((back.console_size, back.spare.unwrap().size), (show.console_size, size));
    assert!(back.grand_master.limits && !show.grand_master.limits);
}

/// Otherwise the whole show would not open.
#[test]
fn a_damaged_console_is_noticed_before() {
    let import = read(SHOW, &Companion::default());
    let (show, _) = with_copy(&import);
    let companion = import.original.companion(&show).write();
    let damaged = companion.replace("</VirtualConsole>", "");
    assert_ne!(companion, damaged);
    assert!(Companion::read(&damaged).is_err());
}

/// What QLC+ has in a console and QLCrs does not know is still there when the console comes back.
#[test]
fn a_console_out_of_use_keeps_what_is_unknown() {
    for version in ["4.14.3", "5.0.0"] {
        for is_copy in [true, false] {
            let file = SHOW.replace("4.14.3", version).replacen(
                "<Button ",
                "<Button Unknown=\"kept\" ",
                1,
            );
            assert_ne!(file, SHOW);
            let import = read(&file, &Companion::default());
            let mut show = import.show.clone();
            let mut widgets = show.console.clone();
            widgets.retain(|_, widget| is_copy || widget.is_page());
            let spare = SpareConsole { widgets, size: show.console_size, is_first: false };
            show.apply(&[Command::SetSpare(Some(Box::new(spare))), Command::SwapConsoles]).unwrap();
            let save = |import: &Import, show: &Show| {
                let file = import.original.write(show);
                let companion = import.original.companion(show);
                let back = import.original.read_back(show, &file, &Library::default(), &companion);
                assert_eq!(back.unwrap().changed, Vec::<String>::new());
                let companion = Companion::read(&companion.write()).unwrap();
                (read(&file, &companion), file)
            };
            let case = format!("{version}, copy: {is_copy}");
            let (again, file) = save(&import, &show);
            assert_eq!(file.contains("Unknown=\"kept\""), is_copy, "{case}");
            let mut show = again.show.clone();
            show.apply(&[Command::SwapConsoles]).unwrap();
            let (again, file) = save(&again, &show);
            assert!(file.contains("Unknown=\"kept\""), "{case}");
            // Without the other one, it is as before.
            let mut show = again.show.clone();
            show.apply(&[Command::SetSpare(None)]).unwrap();
            let (again, file) = save(&again, &show);
            assert!(file.contains("Unknown=\"kept\"") && again.show.spare.is_none(), "{case}");
        }
    }
}
