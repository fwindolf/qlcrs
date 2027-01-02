use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qlcrs_core::{Pattern, Pixels};
use qlcrs_script::{Description, JavaScript, Property, PropertyKind};

/// Draws a column of the second colour. It counts its steps itself.
const COLUMN: &str = r#"
(function () {
    var algo = {
        apiVersion: 3, name: "Column", acceptColors: 3, size: 1, colours: [], drawn: 0,
        properties: ["name:size|type:range|display:Size|values:1,9|write:setSize|read:getSize"],
    };
    algo.setSize = function (size) { algo.size = parseInt(size); };
    algo.getSize = function () { return algo.size; };
    algo.rgbMapSetColors = function (colours) { algo.colours = colours; };
    algo.rgbMapGetColors = function () { return algo.colours; };
    algo.rgbMapStepCount = function (width, height) { return width * algo.size; };
    algo.rgbMap = function (width, height, rgb, step) {
        if (step === 99) { throw new Error("no such step"); }
        if (step === 98) { while (true) {} }
        algo.drawn++;
        var map = [];
        for (var y = 0; y < height; y++) {
            map[y] = [];
            for (var x = 0; x < width; x++) { map[y][x] = x === step ? algo.colours[1] : 0; }
        }
        map[0][1] = algo.drawn + 0.5;
        map[height - 1][1] = -1;
        return map;
    };
    return algo;
})()"#;

/// On a thread and in the program.
fn places() -> [JavaScript; 2] {
    [JavaScript::new(), JavaScript::in_program(env!("CARGO_BIN_EXE_qlcrs-script").into())]
}

#[test]
fn runs_a_script_that_keeps_its_state() {
    places().iter().for_each(keeps_its_state);
}

fn keeps_its_state(engine: &JavaScript) {
    let mut script = engine.load(COLUMN).unwrap();
    assert_eq!(script.colour_count(), 3);
    script.set_colours(&[1, 0xff00_ff00, 0]);
    assert_eq!(script.colours(), [1, 0x00_ff00, 0]);
    assert_eq!(script.property("size").as_deref(), Some("1"));
    assert!(script.set_property("size", "4"));
    assert_eq!(script.property("size").as_deref(), Some("4"));
    assert!(!script.set_property("unknown", "4"));
    assert_eq!(script.property("unknown"), None);
    assert_eq!(script.step_count(3, 2), 12);
    let first = script.draw(3, 2, 0, 0).unwrap();
    assert_eq!(first, [[0xff00_ff00, 2, 0], [0xff00_ff00, u32::MAX, 0]], "1.5 is rounded");
    let second = script.draw(3, 2, 0, 2).unwrap();
    assert_eq!(second, [[0, 3, 0xff00_ff00], [0, u32::MAX, 0xff00_ff00]]);
}

#[test]
fn survives_scripts_that_fail_or_hang() {
    for engine in places() {
        let mut script = engine.load(COLUMN).unwrap();
        assert_eq!(script.draw(2, 2, 0, 99), None);
        assert_eq!(script.draw(2, 2, 0, 98), None, "an endless loop is stopped");
        assert!(script.draw(2, 2, 0, 0).is_some());
        assert_eq!(script.problem(), None);
    }
}

/// How often the script has drawn, which it tells in its second column.
fn drawn(script: &mut dyn Pattern, step: i32) -> u32 {
    script.draw(3, 2, 0, step).unwrap()[0][1] - 1
}

#[test]
fn draws_what_was_begun_while_others_ask() {
    for engine in places() {
        // More than there are programs, so some of them share one.
        let mut scripts: Vec<_> = (0..10).map(|_| engine.load(COLUMN).unwrap()).collect();
        for (script, colour) in scripts.iter_mut().zip(1..) {
            script.set_colours(&[0, colour, 0]);
            script.begin(3, 2, 0, 2);
            // This only counts for the next picture.
            script.set_colours(&[0, 70, 0]);
        }
        assert_eq!(scripts[9].step_count(4, 2), 4);
        for (script, colour) in scripts.iter_mut().rev().zip((1..=10).rev()) {
            let picture = script.draw(3, 2, 0, 2).unwrap();
            assert_eq!(picture, [[0, 2, colour], [0, u32::MAX, colour]]);
            assert_eq!(script.draw(3, 2, 0, 2).unwrap()[1], [0, u32::MAX, 70]);
            assert_eq!(drawn(script.as_mut(), 0), 3, "nothing is drawn twice");
        }
        let (script, others) = scripts.split_first_mut().unwrap();
        script.begin(3, 2, 0, 2);
        assert_eq!(script.draw(3, 2, 0, 0).unwrap()[1], [70, u32::MAX, 0], "not what was begun");
        script.begin(2, 2, 0, 99);
        assert_eq!(script.draw(2, 2, 0, 99), None);
        // Nobody finishes these.
        others.iter_mut().for_each(|script| script.begin(3, 2, 0, 0));
        scripts.truncate(1);
        assert_eq!(drawn(scripts[0].as_mut(), 0), 6, "one of them has failed");
    }
}

const HOG: &str = r#"
(function () {
    var algo = { apiVersion: 1, name: "Hog" };
    algo.rgbMapStepCount = function (width, height) { return 2; };
    algo.rgbMap = function (width, height, rgb, step) {
        if (step === 1) { var text = "a"; while (true) { text += text; } }
        return [[rgb]];
    };
    return algo;
})()"#;

#[test]
fn a_script_that_uses_all_memory_only_ends_itself() {
    let [_, engine] = places();
    // At least one of them shares the program.
    let mut all: Vec<_> = (0..4).map(|_| engine.load(COLUMN).unwrap()).collect();
    for good in &mut all {
        good.set_colours(&[0, 7, 0]);
        assert!(good.set_property("size", "2"));
    }
    let problem = Some("The script needs more than 256 MB of memory.".to_owned());
    for ahead in [false, true] {
        // Each text is only tried twice.
        let mut hog = engine.load(&format!("{HOG}// {ahead}")).unwrap();
        assert_eq!(hog.draw(1, 1, 5, 0), Some(vec![vec![5]]));
        if ahead {
            hog.begin(1, 1, 5, 1);
            // Others may find out first.
            all.iter_mut().for_each(|good| good.begin(3, 2, 0, 2));
        }
        assert_eq!(hog.draw(1, 1, 5, 1), None);
        assert_eq!(hog.problem(), problem);
        assert_eq!(hog.draw(1, 1, 5, 0), None, "it is not started again");
        let start = Instant::now();
        for good in &mut all {
            // It goes on with its colours and settings, and doesn't wait for a picture that is lost.
            assert_eq!(good.step_count(3, 2), 6);
            assert_eq!(good.draw(3, 2, 0, 2).unwrap()[1], [0, u32::MAX, 7]);
            assert_eq!(good.problem(), None);
        }
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }
    let problem_of = |source: &str| engine.load(source).unwrap().problem();
    assert_eq!(problem_of("'a'.repeat(1000000000)"), problem);
    assert_eq!(engine.describe("'a'.repeat(1000000000)", &BTreeMap::new()), None);
    assert!(engine.describe(COLUMN, &BTreeMap::new()).is_some());
}

#[test]
fn a_missing_program_is_told() {
    let engine = JavaScript::in_program("no-such-program".into());
    let problem = engine.load(COLUMN).unwrap().problem().unwrap();
    assert!(problem.starts_with("The script program did not start: "), "{problem}");
}

#[test]
fn rejects_what_is_not_a_matrix_script() {
    for engine in places() {
        for source in ["", "1", "syntax error", "({ apiVersion: 1 })", "throw 1"] {
            assert!(engine.load(source).is_none(), "{source}");
        }
    }
}

#[test]
fn tells_what_can_be_set() {
    places().iter().for_each(tells_its_settings);
}

fn tells_its_settings(engine: &JavaScript) {
    let size = Property {
        name: "size".into(),
        label: "Size".into(),
        kind: PropertyKind::Range(1, 9),
        value: "1".into(),
    };
    let expected = Description { colours: 3, properties: vec![size] };
    assert_eq!(engine.describe(COLUMN, &BTreeMap::new()), Some(expected));
    assert_eq!(engine.describe("syntax error", &BTreeMap::new()), None);
    let list = "name:way|type:list|values:Up,Down|write:setWay|read:getWay";
    let more =
        COLUMN.replace("properties: [", &format!("way: 'Up', properties: ['{list}', 'broken', "));
    let more = more.replace(
        "return algo;\n",
        "algo.setWay = function (way) { algo.way = way; }; algo.getWay = function () { return algo.way; }; return algo;\n",
    );
    let properties = engine
        .describe(&more, &BTreeMap::from([("way".into(), "Down".into())]))
        .unwrap()
        .properties;
    let way = properties.iter().find(|property| property.name == "way").unwrap();
    assert_eq!(way.kind, PropertyKind::List(vec!["Up".into(), "Down".into()]));
    assert_eq!((way.label.as_str(), way.value.as_str()), ("way", "Down"));
    assert_eq!(properties.len(), 2);
}

#[test]
fn a_script_keeps_its_own_colours() {
    let own = COLUMN.replace("colours: []", "colours: [5, 6]");
    for engine in places() {
        let mut script = engine.load(&own).unwrap();
        assert_eq!(script.colours(), [5, 6]);
    }
}

/// Takes long to draw step 1, and remembers how often it drew. Each loop on its own is short enough.
fn slow_script(rounds: u32) -> String {
    let long = format!(
        "function inner() {{ for (var j = 0; j < 900000; j++) {{}} }}
        for (var i = 0; i < {rounds}; i++) {{ inner(); }}"
    );
    let source = HOG.replace("var text = \"a\"; while (true) { text += text; }", &long);
    assert!(source.contains(&long));
    source
}

/// What comes of a picture that nobody waited for.
fn wait_for(script: &mut Box<dyn Pattern>) -> Option<Pixels> {
    let start = Instant::now();
    while script.problem().is_none() && start.elapsed() < Duration::from_secs(60) {
        if let Some(pixels) = script.late() {
            return Some(pixels);
        }
        sleep(Duration::from_millis(5));
    }
    None
}

/// For the playback, in the program.
fn playback() -> JavaScript {
    let [_, engine] = places();
    engine.for_playback()
}

fn load(engine: &JavaScript, count: usize, source: &str) -> Vec<Box<dyn Pattern>> {
    (0..count).map(|_| engine.load(source).unwrap()).collect()
}

/// Draws like the playback in a tick. Returns how many pictures came at once, and how long it took.
fn tick(
    engine: &JavaScript,
    scripts: &mut [&mut Vec<Box<dyn Pattern>>],
    step: i32,
) -> (usize, Duration) {
    let start = Instant::now();
    engine.begin_tick();
    for script in scripts.iter_mut().flat_map(|scripts| scripts.iter_mut()) {
        script.begin(3, 2, 5, step);
    }
    let scripts = scripts.iter_mut().flat_map(|scripts| scripts.iter_mut());
    let drawn = scripts.filter_map(|script| script.draw(3, 2, 5, step)).count();
    engine.end_tick();
    (drawn, start.elapsed())
}

const LONGEST: Duration = Duration::from_secs(1);

/// The playback waits for 10 ms in a tick. The rest is for computers that are busy.
const LONGEST_TICK: Duration = Duration::from_millis(300);

#[test]
fn a_script_that_is_stuck_only_holds_itself() {
    let engine = playback();
    let mut all = load(&engine, 4, COLUMN);
    // In every program.
    let mut stuck = load(&engine, 4, &slow_script(900_000));
    let (_, time) = tick(&engine, &mut [&mut stuck, &mut all], 1);
    assert!(time < LONGEST_TICK, "{time:?}");
    // Nobody waits for it again, also not in another matrix.
    let mut another = load(&engine, 1, &slow_script(900_000));
    let (_, time) = tick(&engine, &mut [&mut another, &mut stuck, &mut all], 1);
    assert!(time < LONGEST_TICK, "{time:?}");
    for script in &mut all {
        assert_eq!(script.problem(), None);
    }
    for script in &mut stuck {
        assert_eq!(wait_for(script), None);
        assert_eq!(script.problem().unwrap(), "The script calculates for too long.");
    }
}

#[test]
fn a_script_that_uses_all_memory_holds_nobody_up() {
    let engine = playback();
    let mut all = load(&engine, 4, COLUMN);
    let mut hogs = load(&engine, 8, HOG);
    let (_, time) = tick(&engine, &mut [&mut hogs, &mut all], 1);
    assert!(time < LONGEST_TICK, "{time:?}");
    for hog in &mut hogs {
        assert_eq!(wait_for(hog), None);
        assert_eq!(hog.problem().unwrap(), "The script needs more than 256 MB of memory.");
    }
    assert!(all.iter().all(|script| script.problem().is_none()));
}

/// A script that takes this long for step 1, also on a slow computer.
fn script_of(time: Duration) -> String {
    let time = time.as_millis();
    let wait = format!("var end = Date.now() + {time}; while (Date.now() < end) {{ inner(); }}");
    let script = slow_script(1).replace("return [[rgb]]", "return [[rgb + step]]");
    let long = "for (var i = 0; i < 1; i++) { inner(); }";
    assert!(script.contains(long));
    script.replace(long, &wait)
}

#[test]
fn many_slow_scripts_share_the_time_of_a_tick() {
    let engine = playback();
    let mut scripts = load(&engine, 16, &script_of(Duration::from_millis(250)));
    // Without that, each program would be busy for more than a second.
    let (drawn, time) = tick(&engine, &mut [&mut scripts], 1);
    assert!(time < LONGEST_TICK, "{time:?}");
    assert!(drawn < 16);
    // The last one in the queue comes, too.
    assert!(wait_for(scripts.last_mut().unwrap()).is_some());
    assert!(scripts.iter().all(|script| script.problem().is_none()));
}

#[test]
fn a_slow_script_draws_late() {
    let engine = playback();
    let mut script = engine.load(&script_of(Duration::from_millis(900))).unwrap();
    assert_eq!(script.draw(1, 1, 5, 1), None);
    assert_eq!(wait_for(&mut script), Some(vec![vec![6]]));
    // Only the newest picture counts.
    for step in [1, 0, 2] {
        assert_eq!(script.draw(1, 1, 5, step), None);
    }
    assert_eq!(wait_for(&mut script), Some(vec![vec![6]]));
    assert_eq!(wait_for(&mut script), Some(vec![vec![7]]));
    // A picture from before the matrix starts again is not shown.
    script.draw(1, 1, 5, 1);
    script.rewind();
    script.draw(1, 1, 5, 2);
    assert_eq!(wait_for(&mut script), Some(vec![vec![7]]));
}

#[test]
fn who_needs_all_pictures_waits_for_them() {
    let [_, engine] = places();
    let mut script = engine.load(&script_of(Duration::from_millis(900))).unwrap();
    for step in [0, 1, 2, 1] {
        assert_eq!(script.draw(1, 1, 5, step), Some(vec![vec![5 + step as u32]]));
    }
    // Also in ticks that do not follow the clock.
    engine.begin_tick();
    assert_eq!(script.draw(1, 1, 5, 1), Some(vec![vec![6]]));
    engine.end_tick();
}

/// Ticks for a while. Returns the longest time that one of these had no new picture, and the longest tick.
fn watch(
    engine: &JavaScript,
    good: &mut [Box<dyn Pattern>],
    bad: &mut [Box<dyn Pattern>],
) -> [Duration; 2] {
    let start = Instant::now();
    let mut seen = vec![start; good.len()];
    let mut longest = [Duration::ZERO; 2];
    let mut step = 0;
    while start.elapsed() < Duration::from_secs(5) {
        let tick = Instant::now();
        step = (step + 1) % 3;
        engine.begin_tick();
        let come = Vec::from_iter(good.iter_mut().map(|script| script.late().is_some()));
        bad.iter_mut().for_each(|script| _ = script.late());
        good.iter_mut().for_each(|script| script.begin(3, 2, 5, step));
        bad.iter_mut().for_each(|script| script.begin(1, 1, 5, 1));
        bad.iter_mut().for_each(|script| _ = script.draw(1, 1, 5, 1));
        for ((script, seen), has_come) in good.iter_mut().zip(&mut seen).zip(come) {
            if script.draw(3, 2, 5, step).is_some() || has_come {
                longest[0] = longest[0].max(seen.elapsed());
                *seen = Instant::now();
            }
        }
        engine.end_tick();
        longest[1] = longest[1].max(tick.elapsed());
        sleep(Duration::from_millis(20).saturating_sub(tick.elapsed()));
    }
    let end = seen.iter().map(Instant::elapsed).max().unwrap();
    [longest[0].max(end), longest[1]]
}

#[test]
fn stuck_scripts_do_not_stop_the_others() {
    for count in [1, 4] {
        for differ in [false, true] {
            let engine = playback();
            engine.start_early();
            let mut good = load(&engine, 8, COLUMN);
            let source = |number| {
                let number = if differ { number } else { 0 };
                format!("{}// {number}", slow_script(900_000))
            };
            let bad = (0..count).map(|number| engine.load(&source(number)).unwrap());
            let mut bad = Vec::from_iter(bad);
            let [dark, tick] = watch(&engine, &mut good, &mut bad);
            assert!(tick < LONGEST_TICK, "{count} {differ}: {tick:?}");
            // Different ones are found out one after the other.
            let most = if differ { count } else { 1 };
            assert!(dark < LONGEST * most, "{count} {differ}: {dark:?}");
            assert!(good.iter().all(|script| script.problem().is_none()));
        }
    }
}

#[test]
fn pictures_are_the_right_ones_after_a_stall() {
    // Only one picture takes long, and only the first time.
    let source = script_of(Duration::from_millis(550))
        .replace("return [[rgb + step]]", "return [[step]]")
        .replace("if (step === 1) {", "if (step === 1 && !algo.was) { algo.was = true;");
    let engine = playback();
    let mut scripts = load(&engine, 6, &source);
    let start = Instant::now();
    let mut right = 0;
    // They are all drawn in time again at some point, and then stay right.
    for step in 0.. {
        engine.begin_tick();
        scripts.iter_mut().for_each(|script| _ = script.late());
        scripts.iter_mut().for_each(|script| script.begin(1, 1, 5, step));
        let drawn = Vec::from_iter(scripts.iter_mut().map(|script| script.draw(1, 1, 5, step)));
        engine.end_tick();
        let is_right = |drawn: &Option<Pixels>| *drawn == Some(vec![vec![step as u32]]);
        right = if drawn.iter().all(is_right) { right + 1 } else { 0 };
        if step > 1 && right == 50 {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "{step}: {drawn:?}");
        sleep(Duration::from_millis(5));
    }
}

/// A step below 0 takes that many milliseconds, as if the computer was busy.
fn stalling_script() -> String {
    script_of(Duration::ZERO)
        .replace("if (step === 1) {", "if (step < 0) {")
        .replace("Date.now() + 0", "Date.now() - step")
        // In short pieces, so that it ends in time.
        .replace("900000", "9000")
}

#[test]
fn a_quick_script_is_drawn_in_time_again_after_every_stall() {
    for stall in [&[-100; 4][..], &[-550]] {
        let engine = playback();
        let mut scripts = load(&engine, 2, &stalling_script());
        for time in 0..4 {
            for &step in stall {
                scripts.iter_mut().for_each(|script| _ = script.late());
                tick(&engine, &mut [&mut scripts], step);
                sleep(Duration::from_millis(150));
            }
            let start = Instant::now();
            let mut in_time = 0;
            while in_time < 50 {
                assert!(start.elapsed() < Duration::from_secs(20), "{stall:?} {time}: {in_time}");
                scripts.iter_mut().for_each(|script| _ = script.late());
                let is_in_time = tick(&engine, &mut [&mut scripts], 0).0 == 2;
                in_time = if is_in_time { in_time + 1 } else { 0 };
                sleep(Duration::from_millis(5));
            }
        }
    }
}

#[test]
fn one_slow_picture_says_nothing_about_a_script() {
    let source = stalling_script().replace(
        "return [[rgb + step]]",
        "algo.count = (algo.count || 0) + 1; return [[algo.count]]",
    );
    let stays = || {
        let engine = playback();
        let mut script = engine.load(&source).unwrap();
        // It counts from the start again if it is drawn somewhere else.
        (1..).zip([0, -100, 0, 0, -100, 0, 0]).all(|(count, step)| {
            engine.begin_tick();
            let drawn = script.draw(1, 1, 5, step);
            engine.end_tick();
            drawn.or_else(|| wait_for(&mut script)) == Some(vec![vec![count]])
        })
    };
    // The computer can really be busy for so long that the program has to start again.
    assert!((0..10).any(|_| stays()));
}

#[test]
fn a_setting_that_takes_long_does_not_hold_up_the_tick() {
    let long = "function inner() { for (var j = 0; j < 900000; j++) {} } \
        for (var i = 0; i < 900000; i++) { inner(); }";
    let engine = playback();
    let mut all = load(&engine, 4, COLUMN);
    let mut stuck = Vec::from_iter((0..3).map(|number| {
        let source = COLUMN.replace("algo.size = parseInt(size);", long);
        engine.load(&format!("{source}// {number}")).unwrap()
    }));
    let start = Instant::now();
    engine.begin_tick();
    for script in &mut stuck {
        script.set_property("size", "2");
    }
    engine.end_tick();
    assert!(start.elapsed() < LONGEST_TICK, "{:?}", start.elapsed());
    // A setting that had no time is not lost.
    assert!(all[0].set_property("size", "3"));
    assert_eq!(all[0].step_count(3, 2), 9);
    drop(stuck);
    let [dark, tick] = watch(&engine, &mut all, &mut []);
    assert!(dark < LONGEST && tick < LONGEST_TICK, "{dark:?} {tick:?}");
}

#[test]
fn a_stuck_setting_does_not_put_the_blame_on_pictures() {
    let long = "function inner() { for (var j = 0; j < 900000; j++) {} } \
        for (var i = 0; i < 900000; i++) { inner(); }";
    let source = COLUMN.replace("algo.size = parseInt(size);", long);
    let engine = playback();
    engine.start_early();
    let mut all = load(&engine, 6, COLUMN);
    for number in 0..3 {
        let mut stuck = engine.load(&format!("{source}// {number}")).unwrap();
        engine.begin_tick();
        all.iter_mut().for_each(|script| script.begin(3, 2, 5, 1));
        all.iter_mut().for_each(|script| _ = script.draw(3, 2, 5, 1));
        stuck.set_property("size", "2");
        stuck.set_property("size", "3");
        engine.end_tick();
    }
    // None of them is drawn apart from the playback, where the next stuck one would hold them up.
    let mut stuck = [engine.load(&slow_script(900_000)).unwrap()];
    let [dark, _] = watch(&engine, &mut all, &mut stuck);
    assert!(dark < LONGEST, "{dark:?}");
}

#[test]
fn a_slow_start_is_no_mistake_of_a_script() {
    let engine = JavaScript::in_program(env!("CARGO_BIN_EXE_slow").into());
    let mut script = engine.load(COLUMN).unwrap();
    assert_eq!(script.problem(), None);
    assert!(script.draw(3, 2, 0, 0).is_some());
}

#[test]
fn nobody_waits_until_a_program_starts_again() {
    let engine = JavaScript::in_program(env!("CARGO_BIN_EXE_slow").into()).for_playback();
    engine.start_early();
    let mut all = load(&engine, 4, COLUMN);
    let mut stuck = load(&engine, 4, &slow_script(900_000));
    let (_, time) = tick(&engine, &mut [&mut stuck, &mut all], 1);
    assert!(time < LONGEST_TICK, "{time:?}");
    drop(stuck);
    // All draw on, late at first, and then in time again.
    let start = Instant::now();
    while tick(&engine, &mut [&mut all], 2).0 < 4 {
        assert!(start.elapsed() < Duration::from_secs(60));
        sleep(Duration::from_millis(20));
        all.iter_mut().for_each(|script| _ = script.late());
    }
    assert!(tick(&engine, &mut [&mut all], 2).1 < LONGEST_TICK);
}

#[test]
fn a_script_that_is_stuck_with_its_colours_gets_the_blame() {
    let long = "function inner() { for (var j = 0; j < 900000; j++) {} } \
        for (var i = 0; i < 900000; i++) { inner(); }";
    let source = COLUMN.replace("algo.colours = colours;", long);
    let engine = playback();
    let waiting = load(&engine, 4, COLUMN);
    let mut stuck = engine.load(&source).unwrap();
    stuck.set_colours(&[1, 2, 3]);
    assert_eq!(stuck.problem().unwrap(), "The script calculates for too long.");
    assert!(waiting.iter().all(|script| script.problem().is_none()));
    // The playback still waits for the others.
    let mut all = load(&engine, 4, COLUMN);
    assert!((0..20).any(|_| tick(&engine, &mut [&mut all], 1).0 == 4));
}

#[test]
fn a_program_that_never_gets_ready_is_waited_for_once() {
    let engine = JavaScript::in_program(env!("CARGO_BIN_EXE_silent").into());
    let start = Instant::now();
    for _ in 0..8 {
        assert!(engine.load(COLUMN).unwrap().problem().unwrap().contains("did not start"));
    }
    assert!(start.elapsed() < Duration::from_secs(18), "{:?}", start.elapsed());
}
