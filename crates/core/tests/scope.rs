mod common;

use common::*;
use qlcrs_core::*;

#[test]
fn a_scope_holds_what_is_below_it() {
    let mut history = rig();
    let in_folder = |folder: &str| Function { folder: folder.into(), ..scene(&[]) };
    let frame = |parent: Option<u32>| Widget {
        parent: parent.map(WidgetId),
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::Frame(Frame::default()),
    };
    let edit = vec![
        Command::PutFunction(FunctionId(1), in_folder("Hall")),
        Command::PutFunction(FunctionId(2), in_folder("Hall/Left")),
        Command::PutFunction(FunctionId(3), in_folder("Hall 2")),
        Command::PutFunction(FunctionId(4), in_folder("")),
        Command::PutWidget(WidgetId(1), frame(None)),
        Command::PutWidget(WidgetId(2), frame(Some(1))),
        Command::PutWidget(WidgetId(3), frame(Some(2))),
    ];
    history.apply("test", "Edit", edit).unwrap();
    let show = history.show();
    let functions = |scope: Scope| -> Vec<u32> {
        let is_in = |id: &u32| scope.contains(show, &Part::Function(FunctionId(*id)));
        (1..=4).filter(is_in).collect()
    };
    let hall = Scope::around(show, &Part::Function(FunctionId(1)));
    assert_eq!(hall, Scope::Folder("Hall".into()));
    assert_eq!(functions(hall), [1, 2]);
    assert_eq!(functions(Scope::around(show, &Part::Function(FunctionId(4)))), [4]);

    let widgets = |frame| -> Vec<u32> {
        let scope = Scope::Frame(WidgetId(frame));
        (1..=3).filter(|id| scope.contains(show, &Part::Widget(WidgetId(*id)))).collect()
    };
    assert_eq!((widgets(1), widgets(2)), (vec![1, 2, 3], vec![2, 3]));
    assert_eq!(Scope::around(show, &Part::Widget(WidgetId(3))), Scope::Frame(WidgetId(2)));
    assert!(Scope::Item(Part::Fixture(PAR)).contains(show, &Part::Places(PAR)));
}

#[test]
fn a_frame_counts_in_both_consoles() {
    let mut history = rig();
    let widget = |parent: Option<u32>| Widget {
        parent: parent.map(WidgetId),
        page: 0,
        layer: 0,
        caption: String::new(),
        area: Area::default(),
        style: Style::default(),
        kind: WidgetKind::Frame(Frame::default()),
    };
    let widgets =
        [(WidgetId(1), widget(None)), (WidgetId(2), widget(Some(1))), (WidgetId(3), widget(None))];
    let spare = SpareConsole { widgets: widgets.into(), ..SpareConsole::default() };
    let edit = vec![Command::SetSpare(Some(Box::new(spare)))];
    history.apply("test", "Edit", edit).unwrap();
    let scope = Scope::Frame(WidgetId(1));
    let in_spare = |id| Part::InSpare(Box::new(Part::Widget(WidgetId(id))));
    let held = |show: &Show| [2, 3].map(|id| scope.contains(show, &in_spare(id)));
    assert_eq!(held(history.show()), [true, false]);
    assert_eq!(Scope::around(history.show(), &in_spare(2)), Scope::Item(Part::Spare));
    assert!(Scope::Item(Part::Spare).contains(history.show(), &in_spare(3)));

    history.apply("test", "Change over", vec![Command::SwapConsoles]).unwrap();
    assert!(scope.contains(history.show(), &Part::Widget(WidgetId(2))));
    assert_eq!(held(history.show()), [false, false]);
}
