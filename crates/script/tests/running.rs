//! Scripts of QLC+ 5, played with the real engine for JavaScript.

use std::time::{Duration, Instant};

use qlcrs_core::{FixtureId, FunctionAttribute, FunctionId, Program};
use qlcrs_core::{RunningScript, ScriptAnswer, ScriptRequest};
use qlcrs_script::{Patience, Running, check};

fn patience() -> Patience {
    let patience = Patience::default();
    patience.renew();
    patience
}

/// The next request, however long it takes.
fn next(script: &mut Running) -> ScriptRequest {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match script.next() {
            ScriptRequest::Nothing => assert!(Instant::now() < end, "the script is stuck"),
            request => return request,
        }
    }
}

/// Everything that a script asks for, which always works.
fn requests(source: &str) -> Vec<ScriptRequest> {
    let mut script = Running::start(source, patience());
    let mut requests = Vec::new();
    loop {
        let request = next(&mut script);
        let is_over = matches!(request, ScriptRequest::End(_));
        requests.push(request);
        if is_over {
            return requests;
        }
        script.answer(ScriptAnswer::Bool(true));
    }
}

#[test]
fn every_method_asks_for_what_it_does() {
    let (id, fixture) = (FunctionId(3), FixtureId(4));
    let program = |name: &str, arguments: &[&str]| {
        let arguments = arguments.iter().map(|&it| it.into()).collect();
        ScriptRequest::Run(Program { name: name.into(), arguments })
    };
    let set = |fade_ms| ScriptRequest::SetChannel { fixture, channel: 1, value: 44, fade_ms };
    let cases = [
        ("Engine.startFunction(3);", ScriptRequest::Start(id)),
        ("Engine.stopFunction(3)", ScriptRequest::Stop(id)),
        ("Engine.isFunctionRunning(3)", ScriptRequest::IsRunning(id)),
        ("Engine.waitFunctionStart(3)", ScriptRequest::WaitForStart(id)),
        ("Engine.waitFunctionStop(3)", ScriptRequest::WaitForStop(id)),
        ("Engine.setFixture(4, 1, 300)", set(0)),
        ("Engine.setFixture(4, 1, 44, 500)", set(500)),
        ("Engine.stopOnExit(false)", ScriptRequest::StopOnExit(false)),
        ("Engine.setBlackout(true)", ScriptRequest::Blackout(true)),
        ("Engine.setBPM(90)", ScriptRequest::Bpm(90)),
        ("Engine.waitTime(1500)", ScriptRequest::Wait { ms: 1500 }),
        ("Engine.waitTime(\"1s500ms\")", ScriptRequest::Wait { ms: 1500 }),
        ("Engine.random(-5, 5)", ScriptRequest::Random(-5, 5)),
        ("Engine.random(\"1s\", \"2s\")", ScriptRequest::Random(1000, 2000)),
        ("Engine.getChannelValue(1, 2)", ScriptRequest::Channel { universe: 1, channel: 2 }),
        (
            "Engine.getFunctionAttribute(3, 0)",
            ScriptRequest::Attribute(id, FunctionAttribute::Level),
        ),
        (
            "Engine.getFunctionAttribute(3, 1)",
            ScriptRequest::Attribute(id, FunctionAttribute::Other),
        ),
        (
            "Engine.setFunctionAttribute(3, \"Intensity\", 0.5)",
            ScriptRequest::SetAttribute(id, FunctionAttribute::Level, 0.5),
        ),
        (r#"Engine.systemCommand("play 'a song' loud")"#, program("play", &["a song", "loud"])),
        (r#"Engine.systemCommand("'C:\new\\two\\' it\"s")"#, program(r"C:\new\two\", &["it\"s"])),
    ];
    for (source, expected) in cases {
        assert_eq!(requests(source), [expected, ScriptRequest::End(None)], "{source}");
    }
}

#[test]
fn a_script_goes_on_with_the_answer() {
    let script = "for (let i = 0; i < 2; i++) {\n\
           let value = Engine.getChannelValue(0, i);\n\
           Engine.setFixture(1, 0, value + 1);\n\
         }\nreturn; // done";
    let mut script = Running::start(script, patience());
    for value in [7, 9] {
        assert!(matches!(next(&mut script), ScriptRequest::Channel { .. }));
        script.answer(ScriptAnswer::Number(value.into()));
        let set = next(&mut script);
        assert!(
            matches!(set, ScriptRequest::SetChannel { value: new, .. } if new == value + 1),
            "{set:?}"
        );
        script.answer(ScriptAnswer::Bool(true));
    }
    assert_eq!(next(&mut script), ScriptRequest::End(None));
}

#[test]
fn a_mistake_ends_the_script_with_a_reason() {
    for (source, expected) in [
        ("let a = 1;\nlet b = ;", "Line 2: SyntaxError: unexpected token ';', primary expression"),
        ("\nEngine.setFixture(1)", "Line 2: Error: Engine.setFixture needs 3 arguments or more"),
        ("\n\nnothing()", "Line 3: ReferenceError: nothing is not defined"),
        (
            "function f() {\n  null.x;\n}\nf()",
            "Line 2: TypeError: cannot convert 'null' or 'undefined' to object",
        ),
        ("throw 'no lamp'", "Line 1: \"no lamp\""),
        ("while (true) {\n Engine.waitTime(200)", "Something is missing at the end, such as a }."),
        ("let a =\n", "Something is missing at the end, such as a }."),
        (
            "// levle\n/*\n*/ let level = 'levle';\nlevle++",
            "Line 4: ReferenceError: levle is not defined",
        ),
    ] {
        let requests = requests(source);
        let [ScriptRequest::End(Some(problem))] = &requests[..] else {
            panic!("{source}: {requests:?}")
        };
        assert_eq!(problem, expected, "{source}");
        assert_eq!(check(source).as_ref(), Some(problem));
    }
}

#[test]
fn a_check_does_nothing_and_ends() {
    for endless in [
        "while (true) { Engine.waitTime(1000); }",
        "[1].forEach(() => { while (true) {} })",
        "[2, 1].sort(() => { for (;;) {} })",
    ] {
        assert_eq!(check(endless), None, "{endless}");
    }
    assert_eq!(check("Engine.systemCommand(\"rm x\"); Engine.startFunction(3);"), None);
}

#[test]
fn a_deep_script_does_not_end_the_program() {
    let nested = |open: &str, close: &str, count: usize| {
        format!("{}1{}", open.repeat(count), close.repeat(count))
    };
    let chain = format!("if (false) {{}}{}", " else if (false) {}".repeat(5000));
    let deepest = [
        nested("(", ")", 499),
        nested("[", "]", 499),
        nested("if (true) { ", " }", 499),
        nested("(() => ", ")()", 499),
        format!("{}1", "!".repeat(5000)),
        format!("1{}", " + 1".repeat(5000)),
        chain,
    ];
    for source in deepest {
        assert_eq!(check(&source), None, "{}", &source[..20]);
    }
    let problem = "More than 500 brackets are inside each other.";
    assert_eq!(check(&nested("(", ")", 100_000)).as_deref(), Some(problem));
}
