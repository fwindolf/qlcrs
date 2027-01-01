use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        script_write,
        script_check,
        script_functions,
        script_fixture,
        script_wait_random,
        script_blackout,
        script_system_command,
        script_stop_on_exit,
    ]
}

fn script(text: &str) -> Function {
    function(FunctionKind::Script(Script::new(text)))
}

/// What the dimmer shows while a script runs.
fn dimmer(text: &str, ticks: usize) -> Vec<u8> {
    Stage::playing(script(text)).play(0, ticks)
}

fn script_write() {
    let text = "// Up and down\nlabel:again\nsetfixture:1 ch:0 val:50 // a comment\nwait:100\n\
                setfixture:1 ch:0 val:0\nwait:100\njump:again";
    // A wait is over with the first tick after its time, and a jump takes the rest of the tick.
    assert_eq!(dimmer(text, 9), [50, 50, 0, 0, 0, 50, 50, 0, 0]);
}

fn script_check() {
    let script = Script::new("startfunction:1\nstartfunktion:1\n\nwait\njump:nowhere\nwait:1s");
    assert_eq!(script.wrong_lines(), [2, 4, 5]);
}

fn script_functions() {
    let text = "startfunction:1\nwait:0\nstopfunction:1\nwaitfunctionstop:1\nstartfunction:2\n\
                waitfunctionstop:2\nstartfunction:3\nwait:1s";
    let mut stage = Stage::playing(script(text));
    assert_eq!(stage.play(0, 4), [10, 0, 20, 20]);
    stage.stop(TWENTY);
    assert_eq!(stage.play(0, 2), [0, 30]);
}

fn script_fixture() {
    let mut stage = Stage::playing(script("setfixture:1 ch:0 val:80\nwait:100"));
    assert_eq!(stage.play(0, 5), [80, 80, 80, 0, 0]);
}

fn script_wait_random() {
    let text = "label:again\nwait:random(300ms,600ms)\nsetfixture:1 ch:0 val:80\nwait:0\n\
                setfixture:1 ch:0 val:0\njump:again";
    let values = dimmer(text, 500);
    let gaps = values.split(|&value| value > 0).map(<[u8]>::len);
    let mut gaps = Vec::from_iter(gaps.skip(1));
    // The end of the test cut it off.
    gaps.pop();
    // Each also has the tick in which the light goes out and the one after the jump.
    let (least, most) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
    assert!(*least >= 4 && *most <= 9 && most > least, "{gaps:?}");
}

fn script_blackout() {
    let mut stage = Stage::new();
    stage.start(TEN);
    stage.put(script("blackout:on\nwait:0\nblackout:off"));
    assert_eq!(stage.play(0, 1), [10]);
    stage.start(IT);
    assert_eq!(stage.play(0, 4), [0, 0, 10, 10]);
}

fn script_system_command() {
    let file = env::temp_dir().join(format!("qlcrs-story-{}", process::id()));
    let (program, path) = (env!("CARGO_BIN_EXE_program"), file.display());
    let text = format!("systemcommand:\"{program}\" arg:\"{path}\" arg:\"two words\" arg:three");
    let mut stage = Stage::playing(script(&text));
    let start = Instant::now();
    let until = |stage: &mut Stage, is_so: &dyn Fn(&Stage) -> bool| {
        while !is_so(stage) {
            assert!(start.elapsed() < Duration::from_secs(30));
            thread::sleep(Duration::from_millis(5));
            stage.play(0, 1);
        }
    };
    until(&mut stage, &|_| file.exists());
    assert_eq!(fs::read_to_string(&file).unwrap(), "two words\nthree");
    fs::remove_file(&file).unwrap();

    // What cannot start is told, whatever else the script starts.
    stage.put(script(&format!("systemcommand:/no/such/program\nwait:0\n{text}")));
    stage.start(IT);
    until(&mut stage, &|_| file.exists());
    fs::remove_file(&file).unwrap();
    let problems = |stage: &Stage| stage.engine.snapshot().devices.script_problems;
    until(&mut stage, &|stage| !problems(stage).is_empty());
    stage.play(0, 1);
    let missing = ("/no/such/program".into(), "There is no program /no/such/program.".into());
    assert_eq!(problems(&stage), [(IT, [missing].into())].into());
    stage.put(script(&text));
    assert!(problems(&stage).is_empty());
}

fn script_stop_on_exit() {
    for (line, expected) in [("", [10, 10, 0]), ("stoponexit:false\n", [10, 10, 10])] {
        assert_eq!(dimmer(&format!("{line}startfunction:1\nwait:0\nwait:0"), 3), expected);
    }
}
