//! Building the virtual console in design mode.

pub mod frames;
mod picking;
pub mod properties;
pub mod sliders;

use qlcrs_ui::session::Session;

use qlcrs_core::{Border, ConsoleSize};

use super::*;

pub fn tests() -> Vec<Test> {
    let mut all = tests![
        console_add_widget,
        console_add_by_key,
        console_add_button_matrix,
        console_add_slider_matrix,
        console_select_several,
        console_move,
        console_resize,
        console_copy_paste,
        console_cut_paste,
        console_delete,
        console_stacking,
        console_align,
        console_rename,
        console_background,
        console_picture,
        console_border,
        console_size,
        live_edit_console,
        console_default_sizes,
        console_button_status_style,
        button_icon,
        console_text_colour,
        console_font,
        console_zoom,
        console_reset_looks,
        console_context_menu,
    ];
    all.extend(picking::tests());
    all.extend(properties::tests());
    all.extend(frames::tests());
    all.extend(sliders::tests());
    all
}

const LABEL: WidgetId = WidgetId(104);
type IsKind = fn(&WidgetKind) -> bool;

pub fn operate(screen: &Screen, cx: &mut TestAppContext) {
    screen.click("mode", cx);
    screen.wait(cx, |session| session.now().live.operating);
}

/// What the first widget that is added gets.
const NEW: WidgetId = WidgetId(105);

fn label(x: i32, y: i32) -> Widget {
    widget(place(x, y, 50, 50), WidgetKind::Label)
}

/// Shows two buttons and a label in [`FRAME`], in design mode.
pub fn designing(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing_with(|_| None, name, story);
}

/// The same with an engine that finds its programs for devices like this.
fn designing_with(
    find: fn(&str) -> Option<PathBuf>,
    name: &str,
    story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe,
) {
    in_window_with(find, name, |screen, cx| {
        let around = place(720, 10, 400, 300);
        let around = Widget { parent: None, ..widget(around, WidgetKind::Frame(plain())) };
        let widgets = [
            (FRAME, around),
            (A, toggle(10, WARM)),
            (B, toggle(100, WARM)),
            (LABEL, label(200, 50)),
        ];
        let commands = widgets.map(|(id, widget)| Command::PutWidget(id, widget));
        apply(screen, commands.into(), cx);
        screen.wait(cx, |session| session.now().show.console.contains_key(&FRAME));
        screen.click("Virtual Console", cx);
        story(screen, cx);
    });
}

pub fn get(session: &Session, id: WidgetId) -> &Widget {
    &session.now().show.console[&id]
}

fn area(session: &Session, id: WidgetId) -> (i32, i32, u32, u32) {
    let Area { x, y, width, height } = get(session, id).area;
    (x, y, width, height)
}

fn has(id: WidgetId) -> impl Fn(&Session) -> bool {
    move |session| session.now().show.console.contains_key(&id)
}

/// A point in the frame, from its corner.
fn in_frame(screen: &Screen, x: f32, y: f32, cx: &mut TestAppContext) -> Point<Pixels> {
    center(screen, on(FRAME), cx) + point(px(x - 200.0), px(y - 150.0))
}

fn click_there(screen: &Screen, at: Point<Pixels>, cx: &mut TestAppContext) {
    down(screen, at, cx);
    up(screen, at, cx);
}

pub fn drag_by(screen: &Screen, from: Point<Pixels>, by: (f32, f32), cx: &mut TestAppContext) {
    down(screen, from, cx);
    let to = from + point(px(by.0), px(by.1));
    let button = Some(MouseButton::Left);
    let half = from + point(px(by.0 / 2.0), px(by.1 / 2.0));
    for position in [half, to] {
        let event = MouseMoveEvent { position, pressed_button: button, ..Default::default() };
        mouse(screen, event, cx);
    }
    up(screen, to, cx);
}

fn shift_click(screen: &Screen, id: WidgetId, cx: &mut TestAppContext) {
    click_with(screen, id, Modifiers { shift: true, ..Default::default() }, cx);
}

fn click_with(screen: &Screen, id: WidgetId, modifiers: Modifiers, cx: &mut TestAppContext) {
    click_by_hand(screen, center(screen, on(id), cx), modifiers, cx);
}

pub fn undo(screen: &Screen, cx: &mut TestAppContext) {
    screen.settle(cx);
    screen.press(&["main-z"], cx);
    screen.settle(cx);
}

/// Writes into a field instead of what is there.
pub fn fill(screen: &Screen, field: impl Into<ElementId>, text: &str, cx: &mut TestAppContext) {
    screen.click(field.into(), cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

fn console_add_widget() {
    designing("story-console-add", |screen, cx| {
        let wanted: [(&str, IsKind); 12] = [
            ("new-button", |kind| matches!(kind, WidgetKind::Button(_))),
            ("new-slider", |kind| matches!(kind, WidgetKind::Slider(slider) if !slider.knob)),
            ("new-knob", |kind| matches!(kind, WidgetKind::Slider(slider) if slider.knob)),
            ("new-dial", |kind| matches!(kind, WidgetKind::SpeedDial(_))),
            ("new-pad", |kind| matches!(kind, WidgetKind::XyPad(_))),
            ("new-cues", |kind| matches!(kind, WidgetKind::CueList(_))),
            ("new-animation", |kind| matches!(kind, WidgetKind::Matrix(_))),
            ("new-clock", |kind| matches!(kind, WidgetKind::Clock(_))),
            ("new-triggers", |kind| matches!(kind, WidgetKind::AudioTriggers(_))),
            ("new-label", |kind| matches!(kind, WidgetKind::Label)),
            (
                "new-solo",
                |kind| matches!(kind, WidgetKind::Frame(frame) if frame.solo == Some(Solo::default())),
            ),
            ("new-frame", |kind| matches!(kind, WidgetKind::Frame(frame) if frame.solo.is_none())),
        ];
        for (tool, fits) in wanted {
            let at = in_frame(screen, 32.0, 108.0, cx);
            click_there(screen, at, cx);
            screen.click(tool, cx);
            screen.wait(cx, has(NEW));
            screen.session.read_with(cx, |session, _| {
                let widget = get(session, NEW);
                assert!(fits(&widget.kind), "{tool}: {widget:?}");
                // On the grid, and inside the frame, which is 300 high.
                let y = 105.min(300 - widget.area.height as i32);
                assert_eq!((widget.parent, widget.area.x, widget.area.y), (Some(FRAME), 30, y));
            });
            undo(screen, cx);
        }
    });
}

fn console_add_by_key() {
    designing("story-console-key-add", |screen, cx| {
        for key in ["b", "s", "k", "d", "x", "c", "f", "o", "l", "t", "a", "r"] {
            let free = in_frame(screen, 20.0, 110.0, cx);
            click_there(screen, free, cx);
            screen.press(&[&format!("main-shift-{key}")], cx);
            screen.wait(cx, has(NEW));
            undo(screen, cx);
        }
    });
}

fn console_add_button_matrix() {
    designing("story-console-buttons", |screen, cx| {
        screen.click("new-buttons", cx);
        screen.click("add-functions", cx);
        screen.click(row(PALETTES), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(row(LOOP), CTRL, cx);
        })
        .unwrap();
        screen.press(&["enter"], cx);
        fill(screen, "Horizontal button count", "2", cx);
        fill(screen, "Vertical button count", "2", cx);
        fill(screen, "Button size", "40", cx);
        screen.click("solo-frame", cx);
        screen.click("take", cx);
        screen.wait(cx, has(NEW));
        screen.session.read_with(cx, |session, _| {
            let frame = get(session, NEW);
            assert_eq!((frame.area.width, frame.area.height), (100, 100));
            assert_eq!(frame.frame().unwrap().solo, Some(Solo::default()));
            let buttons = session.now().show.widgets_inside(NEW);
            assert_eq!(buttons.len(), 4);
            for (button, function) in buttons.iter().zip([PALETTES, LOOP]) {
                let button = get(session, *button);
                assert_eq!(button.function(), Some(function));
                assert_eq!(button.caption, session.now().show.functions[&function].name);
            }
        });
    });
}

fn console_add_slider_matrix() {
    designing("story-console-sliders", |screen, cx| {
        screen.press(&["main-shift-i"], cx);
        fill(screen, "Quantity", "3", cx);
        fill(screen, "Height", "120", cx);
        fill(screen, "Width", "30", cx);
        screen.click("take", cx);
        screen.wait(cx, has(NEW));
        screen.session.read_with(cx, |session, _| {
            let area = get(session, NEW).area;
            assert_eq!((area.width, area.height), (110, 140));
            assert_eq!(session.now().show.widgets_inside(NEW).len(), 3);
        });
    });
}

fn console_select_several() {
    designing("story-console-select", |screen, cx| {
        screen.click(on(A), cx);
        shift_click(screen, B, cx);
        shift_click(screen, LABEL, cx);
        shift_click(screen, B, cx);
        for (id, selected) in [(A, true), (B, false), (LABEL, true)] {
            assert_eq!(is_there(screen, part("selected", id), cx), selected, "{id:?}");
        }
        screen.press(&["delete"], cx);
        screen.wait(cx, |session| !has(A)(session) && !has(LABEL)(session));
        screen.session.read_with(cx, |session, _| assert!(has(B)(session)));
        // With a frame drawn by the mouse, on the console itself.
        let corner = in_frame(screen, 0.0, 0.0, cx);
        drag_by(screen, corner + point(px(-20.0), px(100.0)), (50.0, 50.0), cx);
        assert!(is_there(screen, part("selected", FRAME), cx));
        assert!(!is_there(screen, part("selected", B), cx));
    });
}

fn console_move() {
    designing("story-console-move", |screen, cx| {
        let there = center(screen, on(A), cx);
        drag_by(screen, there, (17.0, 63.0), cx);
        screen.wait(cx, |session| area(session, A) == (25, 110, 50, 50));
        // Several go together, and none of them leaves the frame.
        shift_click(screen, B, cx);
        let there = center(screen, on(A), cx);
        drag_by(screen, there, (900.0, 0.0), cx);
        screen.wait(cx, |session| area(session, B) == (350, 50, 50, 50));
        screen.session.read_with(cx, |session, _| assert_eq!(area(session, A), (275, 110, 50, 50)));
        screen.press(&["left", "left", "down"], cx);
        screen.wait(cx, |session| area(session, B) == (340, 55, 50, 50));
        // A click alone moves nothing, and Escape takes a drag back.
        let there = center(screen, on(B), cx);
        click_there(screen, there, cx);
        down(screen, there, cx);
        let position = there + point(px(-50.0), px(0.0));
        mouse(screen, MouseMoveEvent { position, ..Default::default() }, cx);
        screen.press(&["escape"], cx);
        up(screen, position, cx);
        screen.settle(cx);
        screen.session.read_with(cx, |session, _| assert_eq!(area(session, B), (340, 55, 50, 50)));
    });
}

fn console_resize() {
    designing("story-console-resize", |screen, cx| {
        let corner = center(screen, on(A), cx) + point(px(22.0), px(22.0));
        drag_by(screen, corner, (33.0, 21.0), cx);
        screen.wait(cx, |session| area(session, A) == (10, 50, 80, 70));

        // The corner can be reached outside of a frame that is smaller, too.
        let inner = Widget { area: place(10, 150, 60, 60), ..label(0, 0) };
        let inner = Widget { kind: WidgetKind::Frame(plain()), ..inner };
        let large =
            Widget { parent: Some(INNER), ..widget(place(0, 0, 150, 120), WidgetKind::Label) };
        let commands = vec![Command::PutWidget(INNER, inner), Command::PutWidget(NEW, large)];
        apply(screen, commands, cx);
        screen.wait(cx, has(NEW));
        let inside = in_frame(screen, 40.0, 180.0, cx);
        click_there(screen, inside, cx);
        let corner = in_frame(screen, 157.0, 267.0, cx);
        drag_by(screen, corner, (-100.0, -70.0), cx);
        screen.wait(cx, |session| area(session, NEW) == (0, 0, 50, 50));

        // It does not grow beyond that frame again.
        let corner = in_frame(screen, 57.0, 197.0, cx);
        drag_by(screen, corner, (100.0, 100.0), cx);
        screen.wait(cx, |session| area(session, NEW) == (0, 0, 60, 60));
    });
}

fn console_copy_paste() {
    designing("story-console-copy", |screen, cx| {
        screen.click(on(A), cx);
        shift_click(screen, B, cx);
        screen.press(&["main-c"], cx);
        let free = in_frame(screen, 50.0, 200.0, cx);
        click_there(screen, free, cx);
        screen.press(&["main-v"], cx);
        let second = WidgetId(NEW.0 + 1);
        screen.wait(cx, has(second));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(area(session, NEW), (50, 200, 50, 50));
            assert_eq!(area(session, second), (140, 200, 50, 50));
            assert_eq!(get(session, NEW).kind, get(session, A).kind);
            assert_eq!(get(session, NEW).caption, get(session, A).caption);
        });
    });
}

fn console_cut_paste() {
    designing("story-console-cut", |screen, cx| {
        let inner = Widget { area: place(10, 150, 150, 120), ..label(0, 0) };
        let inner = Widget { kind: WidgetKind::Frame(plain()), ..inner };
        apply(screen, vec![Command::PutWidget(INNER, inner)], cx);
        screen.wait(cx, has(INNER));
        screen.click(on(A), cx);
        screen.press(&["main-x"], cx);
        let inside = in_frame(screen, 40.0, 200.0, cx);
        click_there(screen, inside, cx);
        screen.press(&["main-v"], cx);
        screen.wait(cx, |session| get(session, A).parent == Some(INNER));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(area(session, A), (30, 50, 50, 50));
            assert!(!has(NEW)(session));
        });
    });
}

fn console_delete() {
    designing("story-console-delete", |screen, cx| {
        let free = in_frame(screen, 300.0, 250.0, cx);
        click_there(screen, free, cx);
        screen.click("delete", cx);
        screen.wait(cx, |session| !has(FRAME)(session));
        screen.session.read_with(cx, |session, _| assert!(!has(A)(session) && !has(B)(session)));
        undo(screen, cx);
        screen.session.read_with(cx, |session, _| assert!(has(FRAME)(session) && has(A)(session)));
    });
}

fn console_stacking() {
    designing("story-console-stack", |screen, cx| {
        apply(screen, vec![Command::PutWidget(B, toggle(30, WARM))], cx);
        screen.wait(cx, |session| area(session, B).0 == 30);
        let on_both = in_frame(screen, 45.0, 75.0, cx);
        for (tool, front) in [("to-back", A), ("to-front", B)] {
            screen.click(on(LABEL), cx);
            // Where only B is.
            let only_b = in_frame(screen, 70.0, 75.0, cx);
            click_there(screen, only_b, cx);
            screen.click(tool, cx);
            screen.settle(cx);
            click_there(screen, on_both, cx);
            assert!(is_there(screen, part("selected", front), cx), "{tool}");
        }
    });
}

fn console_align() {
    designing("story-console-align", |screen, cx| {
        // On the left, where the menus open to the right.
        let frame =
            Widget { parent: None, ..widget(place(10, 10, 400, 300), WidgetKind::Frame(plain())) };
        let commands = vec![
            Command::PutWidget(FRAME, frame),
            Command::PutWidget(B, Widget { area: place(70, 90, 50, 50), ..toggle(70, WARM) }),
            Command::PutWidget(LABEL, label(200, 120)),
        ];
        apply(screen, commands, cx);
        screen.wait(cx, |session| area(session, LABEL).1 == 120);
        screen.click(on(A), cx);
        shift_click(screen, B, cx);
        shift_click(screen, LABEL, cx);
        let places = |session: &Session| {
            [A, B, LABEL].map(|id| {
                let (x, y, ..) = area(session, id);
                (x, y)
            })
        };
        use_menu(screen, A, DISTRIBUTE, 0, cx);
        screen.wait(cx, |session| places(session) == [(10, 50), (105, 90), (200, 120)]);
        use_menu(screen, A, ALIGN, 0, cx);
        screen.wait(cx, |session| places(session) == [(10, 50), (10, 90), (10, 120)]);
        // Each was one step.
        screen.press(&["main-z"], cx);
        screen.wait(cx, |session| places(session) == [(10, 50), (105, 90), (200, 120)]);
    });
}

fn console_rename() {
    designing("story-console-rename", |screen, cx| {
        screen.click(on(A), cx);
        shift_click(screen, B, cx);
        screen.click("rename", cx);
        // Capital letters are shortcuts of the console, but not here.
        screen.press(&["shift-b"], cx);
        screen.write("lue", cx);
        screen.press(&["enter"], cx);
        screen.wait(cx, |session| get(session, A).caption.ends_with("lue"));
        screen.session.read_with(cx, |session, _| {
            assert_eq!(get(session, A).caption, get(session, B).caption);
        });
    });
}

/// Selects both buttons and gives them this colour with a tool.
fn colour_both(screen: &Screen, tool: &'static str, cx: &mut TestAppContext) {
    screen.click(on(A), cx);
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    click_with(screen, B, ctrl, cx);
    screen.click(tool, cx);
    screen.click(("colour", 0xff_0000_usize), cx);
    screen.click("take", cx);
}

fn console_background() {
    designing("story-console-background", |screen, cx| {
        colour_both(screen, "background", cx);
        for id in [A, B] {
            screen.wait(cx, move |session| get(session, id).style.background == Some(0xff_0000));
        }
    });
}

fn console_picture() {
    designing("story-console-picture", |screen, cx| {
        screen.click(on(A), cx);
        screen.click("picture", cx);
        // It is for the widget that was selected when the question came.
        screen.click(on(B), cx);
        cx.simulate_path_prompt_response(|_| Some(vec!["/pictures/stage.png".into()]));
        let picture = |session: &Session, id| get(session, id).style.picture.clone();
        screen.wait(cx, |session| picture(session, A) == Some("/pictures/stage.png".into()));
        screen.session.read_with(cx, |session, _| assert_eq!(picture(session, B), None));

        // After "Save as", paths still begin at the folder that the show was opened from.
        let other = std::env::temp_dir().join(format!("qlcrs-picture-{}", std::process::id()));
        std::fs::create_dir_all(&other).unwrap();
        let first = screen.session.read_with(cx, |session, _| session.now().folder.clone());
        let first = first.unwrap();
        screen.click("save-as", cx);
        cx.run_until_parked();
        let path = other.join("Show.qxw");
        cx.simulate_new_path_selection(move |_| Some(path));
        until_saved(screen, cx);
        let far = other.join("far.png");
        let near = first.join("near.png");
        for (chosen, kept) in
            [(far.clone(), far.to_string_lossy().into_owned()), (near, "near.png".into())]
        {
            screen.click(on(A), cx);
            screen.click("picture", cx);
            cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
            screen.wait(cx, move |session| picture(session, A) == Some(kept.clone()));
        }
        // It is found again after the folder of the project with its picture has moved.
        let (folder, moved) = (other.join("before"), other.join("after"));
        std::fs::create_dir_all(&folder).unwrap();
        save_as(screen, &folder.join("Show.qxw"), cx);
        open_file(screen, &folder.join("Show.qxw"), cx);
        screen.click("Virtual Console", cx);
        let inside = folder.join("inside.png");
        screen.click(on(A), cx);
        screen.click("picture", cx);
        cx.simulate_path_prompt_response(move |_| Some(vec![inside]));
        screen.wait(cx, move |session| picture(session, A) == Some("inside.png".into()));
        save_as(screen, &folder.join("With picture.qxw"), cx);
        std::fs::rename(&folder, &moved).unwrap();
        open_file(screen, &moved.join("With picture.qxw"), cx);
        screen.session.read_with(cx, |session, _| {
            assert_eq!(picture(session, A), Some("inside.png".into()));
            assert_eq!(session.now().folder.as_deref(), Some(&*moved));
        });
        std::fs::remove_dir_all(other).unwrap();
    });
}

fn console_zoom() {
    designing("story-console-zoom", |screen, cx| {
        let width = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find(on(A)).bounds().size.width
            })
            .unwrap()
        };
        screen.click("zoom-original", cx);
        let original = width(cx);
        screen.click("zoom-in", cx);
        assert!(width(cx) > original);
        screen.click("zoom-out", cx);
        screen.click("zoom-out", cx);
        assert!(width(cx) < original);
        screen.click("zoom-original", cx);
        assert_eq!(width(cx), original);
    });
}

fn console_text_colour() {
    designing("story-console-text-colour", |screen, cx| {
        colour_both(screen, "text-colour", cx);
        for id in [A, B] {
            screen.wait(cx, move |session| get(session, id).style.foreground == Some(0xff_0000));
        }
    });
}

fn console_font() {
    designing("story-console-font", |screen, cx| {
        let free = in_frame(screen, 300.0, 250.0, cx);
        click_there(screen, free, cx);
        screen.click("font", cx);
        fill(screen, "Size", "20", cx);
        screen.click("Bold", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, FRAME).style.font.is_some());
        screen.session.read_with(cx, |session, _| {
            let font = get(session, FRAME).style.font.clone().unwrap();
            assert!(font.ends_with(",20,-1,5,75,0,0,0,0,0"), "{font}");
        });
    });
}

fn console_reset_looks() {
    designing("story-console-reset", |screen, cx| {
        let mut looks = toggle(10, WARM);
        looks.style = Style {
            background: Some(0xff_0000),
            foreground: Some(0x00_ff00),
            picture: None,
            font: Some("Arial,12,-1,5,50,0,0,0,0,0".into()),
            ..Style::default()
        };
        apply(screen, vec![Command::PutWidget(A, looks)], cx);
        screen.wait(cx, |session| get(session, A).style.font.is_some());
        screen.click(on(A), cx);
        for key in ["shift-alt-b", "shift-alt-f", "shift-alt-o"] {
            screen.press(&[key], cx);
            screen.settle(cx);
        }
        screen.wait(cx, |session| get(session, A).style == Style::default());
    });
}

fn draw(screen: &Screen, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| window.render_frame(cx)).unwrap();
    cx.run_until_parked();
}

/// Opens the menu of a widget, and goes down in it to an entry and then in what opens beside it.
fn use_menu(screen: &Screen, id: WidgetId, entry: usize, below: usize, cx: &mut TestAppContext) {
    cx.update_window(screen.window, |_, window, cx| {
        window.render_frame(cx);
        window.right_click(on(id), cx);
    })
    .unwrap();
    cx.run_until_parked();
    let keys = [vec!["down"; entry], vec!["right"], vec!["down"; below], vec!["enter"]].concat();
    for key in keys {
        screen.press(&[key], cx);
        // What opens beside it gets the keys only once it is drawn.
        draw(screen, cx);
    }
}

/// Where the menu has them, as it counts for the arrow keys.
const BORDER: usize = 9;
const ALIGN: usize = 11;
const DISTRIBUTE: usize = 12;
const ICON: usize = 13;

fn console_border() {
    designing("story-console-border", |screen, cx| {
        for (below, border) in [(1, Border::Raised), (0, Border::Sunken), (2, Border::None)] {
            use_menu(screen, A, BORDER, below, cx);
            screen.wait(cx, move |session| get(session, A).style.border == border);
        }
    });
}

fn button_icon() {
    designing("story-button-icon", |screen, cx| {
        let icon = |session: &Session| match &get(session, A).kind {
            WidgetKind::Button(button) => button.icon.clone(),
            other => panic!("{other:?}"),
        };
        use_menu(screen, A, ICON, 0, cx);
        cx.simulate_path_prompt_response(|_| Some(vec!["/pictures/curtain.png".into()]));
        screen.wait(cx, |session| icon(session) == Some("/pictures/curtain.png".into()));
        use_menu(screen, A, ICON, 1, cx);
        screen.wait(cx, |session| icon(session).is_none());
    });
}

fn in_settings(screen: &Screen, tab: usize, cx: &mut TestAppContext) {
    screen.click("settings", cx);
    turn_to(screen, "settings-tabs", tab, cx);
}

fn live_edit_console() {
    designing("story-live-edit", |screen, cx| {
        operate(screen, cx);
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
        let before = screen.session.read_with(cx, |session, _| area(session, A));
        let pull = |cx: &mut TestAppContext| {
            let middle = center(screen, on(A), cx);
            drag_by(screen, middle, (0.0, 60.0), cx);
            screen.settle(cx);
        };
        screen.click("live-edit", cx);
        pull(cx);
        screen.wait(cx, |session| area(session, A).1 > before.1);
        properties::open(screen, cx);
        fill(screen, "caption", "Curtain", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).caption == "Curtain");
        properties::settle(screen, cx);
        screen.session.read_with(cx, |session, _| {
            assert!(session.is_active(WARM) && session.now().live.operating);
            assert_eq!(state(session, A), ButtonState::On);
        });
        // The button works again afterwards.
        screen.click("live-edit", cx);
        screen.click(on(A), cx);
        screen.wait(cx, stopped(WARM));

        // Design mode ends it, and so it is off in the next show.
        screen.click("live-edit", cx);
        screen.click("mode", cx);
        screen.wait(cx, |session| !session.now().live.operating);
        operate(screen, cx);
        screen.click(on(A), cx);
        screen.wait(cx, running(WARM));
    });
}

fn console_size() {
    designing("story-console-size", |screen, cx| {
        in_settings(screen, 0, cx);
        fill(screen, "Width", "3000", cx);
        fill(screen, "Height", "2000", cx);
        screen.click("take", cx);
        let size = |session: &Session| session.now().show.console_size;
        screen.wait(cx, |session| size(session) == ConsoleSize { width: 3000, height: 2000 });
        properties::settle(screen, cx);
        let room = |cx: &mut TestAppContext| {
            cx.update_window(screen.window, |_, window, cx| {
                window.render_frame(cx);
                window.find("console-room").bounds().size
            })
            .unwrap()
        };
        let now = room(cx);
        if cx.update(|cx| skin(cx)) == Skin::Modern {
            assert!(
                now.width < px(3000.0) && now.height < px(2000.0),
                "it fits by itself: {now:?}"
            );
        } else {
            assert!(now.width >= px(3000.0) && now.height >= px(2000.0), "{now:?}");
        }
        undo(screen, cx);
        screen.wait(cx, |session| size(session) == ConsoleSize::default());
        assert!(room(cx).width < px(3000.0));

        // In a project of QLC+ 5, the page has the size.
        let folder = std::env::temp_dir().join(format!("qlcrs-size-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let newer = std::fs::read_to_string(project()).unwrap();
        let newer = newer.replace("<Version>4.14.3<", "<Version>5.4.0<");
        let area = "<WindowState Visible=\"True\" X=\"0\" Y=\"0\" Width=\"1920\" Height=\"1080\"/>";
        let page =
            format!("<Frame Caption=\"Page\" ID=\"90\">{area}<ShowHeader>False</ShowHeader>");
        let newer = newer.replacen("<Frame Caption=\"\">", &page, 1);
        std::fs::write(folder.join("Newer.qxw"), newer).unwrap();
        save_as(screen, &folder.join("Older.qxw"), cx);
        open_file(screen, &folder.join("Newer.qxw"), cx);
        properties::settle(screen, cx);
        in_settings(screen, 0, cx);
        fill(screen, "Width", "3000", cx);
        screen.click("take", cx);
        let is_wide = |session: &Session| {
            session
                .now()
                .show
                .console
                .values()
                .any(|it| it.parent.is_none() && it.area.width == 3000)
        };
        screen.wait(cx, is_wide);
        properties::settle(screen, cx);
        save_as(screen, &folder.join("Saved.qxw"), cx);
        open_file(screen, &folder.join("Saved.qxw"), cx);
        screen.wait(cx, is_wide);
        std::fs::remove_dir_all(folder).unwrap();
    });
}

fn console_default_sizes() {
    designing("story-default-sizes", |screen, cx| {
        in_settings(screen, 1, cx);
        fill(screen, "button-width", "80", cx);
        fill(screen, "button-height", "40", cx);
        fill(screen, "dial-time", "2s", cx);
        screen.click("take", cx);
        properties::settle(screen, cx);
        screen.click("new-button", cx);
        screen.wait(cx, has(NEW));
        screen.click("new-dial", cx);
        let dial = WidgetId(NEW.0 + 1);
        screen.wait(cx, has(dial));
        screen.session.read_with(cx, |session, _| {
            let (_, _, width, height) = area(session, NEW);
            assert_eq!((width, height), (80, 40));
            let WidgetKind::SpeedDial(made) = &get(session, dial).kind else { panic!() };
            assert_eq!(made.time, 2000);
        });
    });
}

fn console_button_status_style() {
    designing("story-status-style", |screen, cx| {
        assert!(!is_there(screen, part("led", A), cx));
        for has_led in [true, false] {
            in_settings(screen, 1, cx);
            screen.click(if has_led { "LED" } else { "Border" }, cx);
            screen.click("take", cx);
            properties::settle(screen, cx);
            assert_eq!(is_there(screen, part("led", A), cx), has_led);
            if has_led {
                let is_lit = |cx: &mut TestAppContext| {
                    cx.update_window(screen.window, |_, window, cx| {
                        window.render_frame(cx);
                        window.find(part("led", A)).checked()
                    })
                    .unwrap()
                };
                let off = is_lit(cx);
                act(screen, LiveAction::Start(WARM), cx);
                screen.wait(cx, |session| state(session, A) != ButtonState::Off);
                assert_ne!(is_lit(cx), off);
            }
        }
    });
}

fn console_context_menu() {
    designing("story-console-menu", |screen, cx| {
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click(on(A), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(is_there(screen, part("selected", A), cx));
        // Cut, Copy and then Delete, because there is nothing to paste.
        screen.press(&["down", "down", "down", "enter"], cx);
        screen.wait(cx, |session| !has(A)(session));
    });
}
