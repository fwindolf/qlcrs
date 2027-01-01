//! The window where a function is chosen, here for a button.

use super::properties::{open, take};
use super::*;
use qlcrs_ui::settings;

pub fn tests() -> Vec<Test> {
    tests![
        pick_function,
        pick_several_functions,
        pick_filter_types,
        pick_remembers_types,
        pick_remembers,
        pick_running_only,
        pick_no_function,
    ]
}

/// With the list open that chooses the function of `A`.
fn picking(name: &str, story: impl Fn(&Screen, &mut TestAppContext) + RefUnwindSafe) {
    designing(name, |screen, cx| {
        open(screen, cx);
        screen.click("attach", cx);
        story(screen, cx);
    });
}

fn is_listed(screen: &Screen, function: FunctionId, cx: &mut TestAppContext) -> bool {
    is_there(screen, row(function), cx)
}

fn pick_function() {
    designing("story-pick", |screen, cx| {
        let function = screen.session.read_with(cx, |session, _| Function {
            folder: "Stage".into(),
            ..session.now().show.functions[&LOOP].clone()
        });
        apply(screen, vec![Command::PutFunction(LOOP, function)], cx);
        screen.wait(cx, |session| session.now().show.functions[&LOOP].folder == "Stage");
        open(screen, cx);
        screen.click("attach", cx);
        assert!(!is_listed(screen, LOOP, cx), "folders of the show start closed");
        screen.click("Chaser/Stage", cx);
        screen.click(row(LOOP), cx);
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).function() == Some(LOOP));
    });
}

fn pick_several_functions() {
    designing("story-pick-several", |screen, cx| {
        screen.click("new-buttons", cx);
        screen.click("add-functions", cx);
        // Against the order of the list.
        screen.click(row(LOOP), cx);
        cx.update_window(screen.window, |_, window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(row(PALETTES), CTRL, cx);
        })
        .unwrap();
        screen.press(&["enter"], cx);
        screen.click("take", cx);
        screen.wait(cx, has(NEW));
        screen.session.read_with(cx, |session, _| {
            let buttons = session.now().show.widgets_inside(NEW).into_iter();
            let functions: Vec<_> =
                buttons.filter_map(|button| get(session, button).function()).collect();
            assert_eq!(functions, [LOOP, PALETTES]);
        });
    });
}

fn pick_no_function() {
    designing("story-pick-none", |screen, cx| {
        open(screen, cx);
        screen.click("detach", cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).function().is_none());
    });
}

fn pick_filter_types() {
    picking("story-pick-types", |screen, cx| {
        screen.click(row(LOOP), cx);
        screen.click("types-Scene", cx);
        assert!(!is_listed(screen, PALETTES, cx));
        assert!(is_listed(screen, LOOP, cx));
        take(screen, cx);
        screen.click("take", cx);
        screen.wait(cx, |session| get(session, A).function() == Some(LOOP));
    });
}

fn pick_remembers_types() {
    picking("story-pick-types-again", |screen, cx| {
        let file = std::env::temp_dir().join(format!("qlcrs-types-{}.json", std::process::id()));
        cx.update(|cx| settings::load(Some(file.clone()), cx));
        screen.click("types-Scene", cx);
        screen.click(row(LOOP), cx);
        take(screen, cx);
        screen.click("attach", cx);
        assert!(!is_listed(screen, PALETTES, cx));
        screen.press(&["escape"], cx);

        // The next start reads what this one has kept.
        let kept = cx.update(settings::finish);
        cx.executor().allow_parking();
        cx.foreground_executor().block_test(kept);
        cx.update(|cx| settings::load(None, cx));
        screen.click("attach", cx);
        assert!(is_listed(screen, PALETTES, cx));
        screen.press(&["escape"], cx);
        cx.update(|cx| settings::load(Some(file.clone()), cx));
        screen.click("attach", cx);
        assert!(!is_listed(screen, PALETTES, cx));
        screen.click("types-Scene", cx);
        assert!(is_listed(screen, PALETTES, cx));
        let kept = cx.update(settings::finish);
        cx.foreground_executor().block_test(kept);
        std::fs::remove_file(file).unwrap();
    });
}

fn pick_remembers() {
    picking("story-pick-folder-again", |screen, cx| {
        // It was closed, and the function was found with the search.
        screen.click("Chaser", cx);
        assert!(!is_listed(screen, LOOP, cx));
        fill(screen, "search", "loop", cx);
        screen.settle(cx);
        screen.click(row(LOOP), cx);
        take(screen, cx);
        screen.click("attach", cx);
        assert!(is_listed(screen, LOOP, cx));
    });
}

fn pick_running_only() {
    picking("story-pick-running", |screen, cx| {
        screen.click("running-only", cx);
        assert!(!is_listed(screen, LOOP, cx) && !is_listed(screen, PALETTES, cx));
        act(screen, LiveAction::Start(LOOP), cx);
        screen.wait(cx, running(LOOP));
        assert!(is_listed(screen, LOOP, cx) && !is_listed(screen, PALETTES, cx));
    });
}
