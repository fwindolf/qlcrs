//! Building the virtual console in design mode.

pub mod frames;
mod picking;
pub mod properties;
pub mod sliders;

use qlcrs_ui::session::Session;

use super::*;

pub fn tests() -> Vec<Test> {
    let mut all = tests![
        console_add_widget but "no XY pad, cue list, animation, audio trigger or clock",
        console_add_by_key but "no XY pad, cue list, animation, audio trigger or clock",
        console_add_button_matrix,
        console_add_slider_matrix,
        console_select_several,
        console_move,
        console_resize,
        console_copy_paste,
        console_cut_paste,
        console_delete,
        console_stacking,
        console_rename,
        console_background,
        console_picture but "not checked after moving the project",
        console_text_colour,
        console_font,
        console_zoom,
        console_reset_looks,
        console_context_menu but "without border and without what belongs to one kind of widget",
    ];
    all.extend(picking::tests());
    all.extend(properties::tests());
    all.extend(frames::tests());
    all.extend(sliders::tests());
    all
}

const LABEL: WidgetId = WidgetId(104);
type IsKind = fn(&WidgetKind) -> bool;

/// What the first widget that is added gets.
const NEW: WidgetId = WidgetId(105);

fn label(x: i32, y: i32) -> Widget {
    widget(place(x, y, 50, 50), WidgetKind::Label)
}

/// Shows two buttons and a label in [`FRAME`], in design mode.
pub fn designing(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    in_window(name, |screen, cx| {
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

fn drag_by(screen: &Screen, from: Point<Pixels>, by: (f32, f32), cx: &mut TestAppContext) {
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
    let position = center(screen, on(id), cx);
    let button = MouseButton::Left;
    mouse(screen, MouseDownEvent { button, position, modifiers, ..Default::default() }, cx);
    mouse(screen, MouseUpEvent { button, position, modifiers, ..Default::default() }, cx);
}

fn undo(screen: &Screen, cx: &mut TestAppContext) {
    screen.settle(cx);
    screen.press(&["main-z"], cx);
    screen.settle(cx);
}

/// Writes into a field instead of what is there.
pub fn fill(screen: &Screen, field: &'static str, text: &str, cx: &mut TestAppContext) {
    screen.click(field, cx);
    screen.press(&["main-a"], cx);
    screen.write(text, cx);
}

fn console_add_widget() {
    designing("story-console-add", |screen, cx| {
        let wanted: [(&str, IsKind); 8] = [
            ("new-button", |kind| matches!(kind, WidgetKind::Button(_))),
            ("new-slider", |kind| matches!(kind, WidgetKind::Slider(slider) if !slider.knob)),
            ("new-knob", |kind| matches!(kind, WidgetKind::Slider(slider) if slider.knob)),
            ("new-dial", |kind| matches!(kind, WidgetKind::SpeedDial(_))),
            ("new-pad", |kind| matches!(kind, WidgetKind::XyPad(_))),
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
        for key in ["b", "s", "k", "d", "f", "o", "l"] {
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
        screen.wait(cx, |session| !session.has_unsaved());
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
