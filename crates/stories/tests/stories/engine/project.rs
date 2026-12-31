use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        choose_startup_function,
        startup_function_runs,
        undo_redo,
        stop_all,
        stop_all_fading,
        blackout,
        grand_master,
        live_edit_function,
    ]
}

fn choose_startup_function() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::SetStartup(Some(TEN))]);
    assert_eq!(stage.engine.show().startup, Some(TEN));
    let missing = CommandError::UnknownFunction(IT);
    assert_eq!(stage.refuses(Command::SetStartup(Some(IT))), missing);

    stage.edit(vec![Command::RemoveFunction(TEN)]);
    assert_eq!(stage.engine.show().startup, None);
    assert!(stage.engine.undo());
    assert_eq!(stage.engine.show().startup, Some(TEN));
    stage.edit(vec![Command::SetStartup(None)]);
    assert_eq!(stage.engine.show().startup, None);
}

fn startup_function_runs() {
    let mut stage = Stage::new();
    stage.edit(vec![Command::SetStartup(Some(TEN))]);
    stage.start(TWENTY);
    assert_eq!(stage.running(), [TWENTY], "not while designing");
    stage.engine.act(LiveAction::Operate(true));
    assert_eq!(stage.play(0, 1), [20]);
    assert_eq!(stage.running(), [TWENTY, TEN]);

    // Somebody else switches there too.
    stage.engine.act(LiveAction::Stop(TEN));
    stage.engine.act(LiveAction::Operate(true));
    stage.play(0, 1);
    assert_eq!(stage.running(), [TWENTY]);

    stage.engine.act(LiveAction::Operate(false));
    assert_eq!(stage.play(0, 1), [0]);
    assert_eq!(stage.running(), []);
}

fn undo_redo() {
    let mut stage = Stage::new();
    let before = stage.engine.show().clone();
    stage.edit(vec![
        Command::PutFunction(IT, collection(&[TEN])),
        Command::RemoveFixture(PAR),
        Command::RemoveFixture(PAR_2),
    ]);
    let after = stage.engine.show().clone();
    assert!(stage.engine.undo());
    assert_eq!(*stage.engine.show(), before, "the whole edit is gone");
    assert!(stage.engine.redo());
    assert_eq!(*stage.engine.show(), after);
}

fn stop_all() {
    let mut stage = Stage::playing(chaser(&[TEN, TWENTY], RunOrder::Loop, false));
    stage.start(THIRTY);
    assert_eq!(stage.play(0, 1), [30]);
    stage.engine.act(LiveAction::StopAll { fade_out: 0 });
    assert_eq!(stage.play(0, 1), [0]);
    assert_eq!(stage.running(), []);
}

fn stop_all_fading() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 200)]));
    stage.play(1, 1);
    stage.engine.act(LiveAction::StopAll { fade_out: 1000 });
    let light = stage.play(1, 10);
    assert!(light.is_sorted_by(|a, b| a > b), "{light:?}");
    assert_eq!((light[4], light[9]), (100, 0));
    assert_eq!(stage.running(), []);
}

/// Red at 200, and the wheel, which is no light, at 70.
fn red_with_wheel() -> Stage {
    Stage::playing(scene(&[(PAR, 1, 200), (PAR, 4, 70)]))
}

fn blackout() {
    let mut stage = red_with_wheel();
    assert_eq!(stage.look(0), [0, 200, 0, 0, 70]);
    stage.engine.act(LiveAction::Blackout(true));
    assert_eq!(stage.look(0), [0, 0, 0, 0, 70]);
    stage.engine.act(LiveAction::Blackout(false));
    assert_eq!(stage.look(0), [0, 200, 0, 0, 70]);
}

fn grand_master() {
    let mut stage = red_with_wheel();
    // A fifth of 255.
    stage.engine.act(LiveAction::GrandMaster(51));
    assert_eq!(stage.look(0), [0, 40, 0, 0, 70]);
}

fn live_edit_function() {
    let mut stage = Stage::playing(scene(&[(PAR, 1, 100)]));
    stage.start(TEN);
    assert_eq!(stage.look(0), [10, 100]);
    stage.put(scene(&[(PAR, 1, 150)]));
    assert_eq!(stage.look(0), [10, 150], "everything else goes on");
}
