//! Scripts in a program of their own.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use qlcrs_core::{FixtureId, RunningScript, ScriptAnswer, ScriptRequest};
use qlcrs_script::{Running, Scripts, check_in_program};

const PROGRAM: &str = env!("CARGO_BIN_EXE_qlcrs-script");
const TOO_MUCH: &str = "The script needs more than 256 MB of memory.";

fn started(source: &str) -> Running {
    Scripts::in_program(PROGRAM.into()).start(source, BTreeMap::new())
}

fn next(script: &mut Running) -> ScriptRequest {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        match script.next() {
            ScriptRequest::Nothing => assert!(Instant::now() < end, "the script is stuck"),
            request => return request,
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_script_gets_its_answers() {
    let source = "let text = 'ä\\n\u{2028}';\nfor (let i = 0; i < 3; i++) {\n\
                  Engine.setFixture(1, i, Engine.random(0, 9)); }\nnothing()";
    let mut script = started(source);
    for channel in 0..3 {
        assert_eq!(next(&mut script), ScriptRequest::Random(0, 9));
        script.answer(ScriptAnswer::Number(f64::from(channel) + 5.0));
        let value = channel as u8 + 5;
        let wanted =
            ScriptRequest::SetChannel { fixture: FixtureId(1), channel, value, fade_ms: 0 };
        assert_eq!(next(&mut script), wanted);
        script.answer(ScriptAnswer::Bool(true));
    }
    let problem = "Line 4: ReferenceError: nothing is not defined";
    assert_eq!(next(&mut script), ScriptRequest::End(Some(problem.into())));
    assert_eq!(check_in_program(PROGRAM.as_ref(), source).as_deref(), Some(problem));
    assert_eq!(check_in_program(PROGRAM.as_ref(), "Engine.waitTime(5)"), None);
}

#[test]
fn a_script_that_uses_all_memory_ends_with_a_reason() {
    for source in [
        "let all = []; while (true) { all.push('a'.repeat(10000000 + all.length)); }",
        "let text = 'a'; while (true) { text += text; }",
        "let all = []; [1].forEach(() => { while (true) { all.push('a'.repeat(10000000 + all.length)); } })",
        "new Array(4000000000).join('abc')",
        "'a'.repeat(1000000000)",
    ] {
        let end = next(&mut started(source));
        assert_eq!(end, ScriptRequest::End(Some(TOO_MUCH.into())), "{source}");
    }
    let source = "'a'.repeat(1000000000)";
    assert_eq!(check_in_program(PROGRAM.as_ref(), source).as_deref(), Some(TOO_MUCH));
}

#[test]
fn a_missing_program_is_told() {
    let mut script = Scripts::in_program("no-such-program".into()).start("", BTreeMap::new());
    let ScriptRequest::End(Some(problem)) = next(&mut script) else { panic!() };
    assert!(problem.starts_with("The script did not start: no-such-program: "), "{problem}");
}

#[test]
fn the_program_ends_with_the_engine() {
    let program = Command::new(PROGRAM).stdin(Stdio::piped()).stdout(Stdio::null()).spawn();
    let mut program = program.unwrap();
    // As if the engine had crashed, the input closes.
    program.stdin.take().unwrap().write_all(b"[\"while (true) {}\", {}]\n").unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while program.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "it still runs");
        std::thread::sleep(Duration::from_millis(5));
    }
}
