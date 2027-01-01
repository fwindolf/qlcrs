//! Effects and matrices.

use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::*;

use super::stage::*;
use crate::{Test, tests};

pub fn tests() -> Vec<Test> {
    tests![
        effect_add_heads,
        effect_remove_heads,
        effect_mode_per_head,
        effect_reverse_head,
        effect_offset_per_head,
        effect_size_place,
        effect_relative,
        effect_fixture_order,
        effect_run_order,
        effect_speed,
        effect_dimmer_control,
        matrix_group,
        matrix_pattern,
        matrix_text,
        matrix_image,
        matrix_offset,
        matrix_colours,
        matrix_pattern_options,
        matrix_blend_mode,
        matrix_control_mode,
        matrix_run_order,
        matrix_speed,
        matrix_in_beats,
    ]
}

fn moved(fixture: FixtureId) -> EfxFixture {
    EfxFixture { fixture, head: 0, drives: Drives::Position, backward: false, start_offset: 0 }
}

/// A line on which both heads go from 227 down to 27 and back, in 8 ticks. A line is a cosine, so
/// pan and tilt are the middle, then lowest after half of it.
fn line(heads: Vec<EfxFixture>) -> Efx {
    Efx { shape: Shape::Line, width: 100, height: 100, fixtures: heads, ..Efx::default() }
}

fn effect(efx: Efx) -> Function {
    timed(0, 0, 8 * TICK_MS, function(FunctionKind::Efx(efx)))
}

/// Where a head points on the line after each tick, by calculation.
fn on_line(eighths: impl IntoIterator<Item = i32>) -> Vec<u8> {
    on_line_ahead(eighths, 0.0)
}

/// The same for a head that is ahead by a part of the round.
fn on_line_ahead(eighths: impl IntoIterator<Item = i32>, ahead: f64) -> Vec<u8> {
    let round = std::f64::consts::TAU;
    let point = |eighth: i32| 127.0 + 100.0 * ((f64::from(eighth) / 8.0 + ahead) * round).cos();
    eighths.into_iter().map(|eighth| point(eighth).round() as u8).collect()
}

/// Rounding differs by one, because QLC+ cuts off what its formula leaves.
#[track_caller]
fn assert_near(values: &[u8], expected: &[u8]) {
    let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 1;
    let same = values.len() == expected.len() && values.iter().zip(expected).all(near);
    assert!(same, "{values:?} is not {expected:?}");
}

const TILT: usize = 22;
const TILT_2: usize = 32;

fn effect_add_heads() {
    let mut stage = Stage::playing(effect(line(vec![moved(HEAD), moved(HEAD_2)])));
    for _ in 0..8 {
        stage.play(0, 1);
        let frame = stage.engine.frames()[0];
        assert_eq!(frame[TILT], frame[TILT_2]);
    }
    assert_ne!(stage.play(TILT_2, 3)[2], 0);
}

fn effect_remove_heads() {
    let mut stage = Stage::new();
    stage.put(effect(line(vec![moved(HEAD), moved(HEAD_2)])));
    stage.put(effect(line(vec![moved(HEAD)])));
    stage.start(IT);
    assert_near(&stage.play(TILT, 8), &on_line(1..=8));
    assert_eq!(stage.play(TILT_2, 8), [0; 8]);
}

fn effect_mode_per_head() {
    let dimmer = EfxFixture { drives: Drives::Dimmer, ..moved(HEAD) };
    let mut stage = Stage::playing(effect(line(vec![dimmer])));
    let light = stage.play(23, 8);
    assert!(light.iter().max() > light.iter().min(), "{light:?}");
    assert_eq!(stage.play(TILT, 8), [0; 8]);

    let colour = EfxFixture { drives: Drives::Colour, ..moved(PAR) };
    let mut stage = Stage::playing(effect(line(vec![colour])));
    let first: [u8; 3] = stage.look(1);
    stage.play(0, 2);
    assert_ne!(stage.look(1), first);
}

fn effect_reverse_head() {
    // On an open shape one can see the direction.
    let circle = |backward| {
        let head = EfxFixture { backward, ..moved(HEAD) };
        let efx = Efx { shape: Shape::Circle, ..line(vec![head]) };
        Stage::playing(effect(efx)).play(TILT, 8)
    };
    let (mut forward, backward) = (circle(false), circle(true));
    // Tick 8 is the start of the round, which both share.
    forward[..7].reverse();
    assert_near(&backward, &forward);
}

fn effect_offset_per_head() {
    let quarter = EfxFixture { start_offset: 90, ..moved(HEAD) };
    let mut stage = Stage::playing(effect(line(vec![quarter])));
    assert_near(&stage.play(TILT, 8), &on_line(3..=10));
}

fn effect_size_place() {
    let efx = |efx| Stage::playing(effect(efx)).play(TILT, 8);
    let range = |values: Vec<u8>| (*values.iter().min().unwrap(), *values.iter().max().unwrap());
    let heads = || line(vec![moved(HEAD)]);
    assert_eq!(range(efx(heads())), (27, 227));
    assert_eq!(range(efx(Efx { height: 50, ..heads() })), (77, 177));
    let higher = Axis { offset: 150, ..heads().y };
    assert_eq!(range(efx(Efx { height: 50, y: higher, ..heads() })), (100, 200));
    assert_near(&efx(Efx { start_offset: 90, ..heads() }), &on_line(3..=10));
    // The diagonal line, turned by 45 degrees, only moves on one axis.
    let turned = |channel| {
        let turned = Efx { rotation: 45, ..heads() };
        range(Stage::playing(effect(turned)).play(channel, 8))
    };
    let still = |(low, high): (u8, u8)| high - low <= 1;
    assert!(still(turned(20)) != still(turned(TILT)));
}

fn effect_relative() {
    let place = FunctionId(11);
    let mut stage = Stage::new();
    stage.edit(vec![Command::PutFunction(place, scene(&[(HEAD, 0, 100), (HEAD, 2, 110)]))]);
    stage.put(effect(Efx { relative: true, ..line(vec![moved(HEAD)]) }));
    stage.start(place);
    stage.start(IT);
    let around: Vec<_> =
        on_line(1..=8).iter().map(|&value| (i16::from(value) - 127 + 110) as u8).collect();
    assert_near(&stage.play(TILT, 8), &around);
}

fn effect_fixture_order() {
    let play = |spread| {
        let efx = Efx { spread, ..line(vec![moved(HEAD), moved(HEAD_2)]) };
        let mut stage = Stage::playing(effect(efx));
        let tick = |_| {
            stage.play(0, 1);
            let frame = stage.engine.frames()[0];
            (frame[TILT], frame[TILT_2])
        };
        (0..8).map(tick).unzip::<u8, u8, Vec<_>, Vec<_>>()
    };
    let (first, second) = play(Spread::Parallel);
    assert_eq!(first, second);
    // QLC+ divides the round by one more than there are heads.
    let (first, second) = play(Spread::Asymmetric);
    assert_near(&first, &on_line(1..=8));
    assert_near(&second, &on_line_ahead(1..=8, 1.0 / 3.0));
    let (first, second) = play(Spread::Serial);
    assert_near(&first, &on_line(1..=8));
    // A third of the round is 267 ms.
    assert_eq!(second[..2], [0; 2], "it waits for its turn");
    assert_ne!(second[7], 0);
}

fn effect_run_order() {
    let play = |order, backward| {
        let efx = Efx { order, backward, shape: Shape::Circle, ..line(vec![moved(HEAD)]) };
        let mut stage = Stage::playing(effect(efx));
        (stage.play(TILT, 17), stage.running())
    };
    let (looped, running) = play(RunOrder::Loop, false);
    assert_eq!(running, [IT]);
    // In QLC+ a round after the first starts one tick later.
    assert_near(&looped[..8], &looped[9..]);
    let (_, running) = play(RunOrder::Once, false);
    assert_eq!(running, []);
    let (there_and_back, running) = play(RunOrder::PingPong, false);
    assert_eq!(running, [IT]);
    assert!(there_and_back[..8] != there_and_back[9..], "{there_and_back:?}");
    let (backward, _) = play(RunOrder::Loop, true);
    let mut reversed = looped[..7].to_vec();
    reversed.reverse();
    assert_near(&backward[..7], &reversed);
}

fn effect_speed() {
    let slow = timed(0, 0, 16 * TICK_MS, effect(line(vec![moved(HEAD)])));
    let tilt = Stage::playing(slow).play(TILT, 16);
    let every_second: Vec<_> = tilt.iter().skip(1).step_by(2).copied().collect();
    assert_near(&every_second, &on_line(1..=8));

    // The shape grows during the fade in, and what is left of the duration is a round. QLC+ takes
    // the size from the time before the tick and the place from the time after it.
    let growing = timed(8 * TICK_MS, 0, 16 * TICK_MS, effect(line(vec![moved(HEAD)])));
    let grown = |eighth: i32| {
        let full = f64::from(on_line([eighth])[0]) - 127.0;
        (127.0 + full * f64::from(eighth - 1) / 8.0).round() as u8
    };
    let expected: Vec<_> = (1..=8).map(grown).collect();
    assert_near(&Stage::playing(growing).play(TILT, 8), &expected);

    // QLC+ lets the user set a fade out, but an effect stops at once.
    let dimmer = EfxFixture { drives: Drives::Dimmer, ..moved(HEAD) };
    let mut stage = Stage::playing(timed(0, 400, 800, effect(line(vec![dimmer]))));
    assert_ne!(stage.play(23, 1), [0]);
    stage.stop(IT);
    assert_eq!(stage.play(23, 1), [0]);
}

fn effect_dimmer_control() {
    let efx = Efx { dimmer_follows: true, ..line(vec![moved(HEAD)]) };
    let mut stage = Stage::playing(effect(efx));
    assert!(stage.play(23, 8).iter().any(|&light| light > 0));
}

/// Red, green and blue of both pars after each tick.
fn pars(it: Function, ticks: usize) -> Vec<[[u8; 3]; 2]> {
    let mut stage = Stage::playing(it);
    let tick = |_| {
        stage.play(0, 1);
        lit(&stage)
    };
    (0..ticks).map(tick).collect()
}

fn lit(stage: &Stage) -> [[u8; 3]; 2] {
    let frame = stage.engine.frames()[0];
    [1, 11].map(|red| [frame[red], frame[red + 1], frame[red + 2]])
}

/// Like [`pars`], from when the text or picture is loaded. Until then, the matrix looks as before.
fn loaded_pars(stage: &mut Stage, it: Function, ticks: usize) -> Vec<[[u8; 3]; 2]> {
    stage.put(plain_matrix(0x01_0203));
    stage.start(IT);
    stage.play(0, 1);
    let before = lit(stage);
    stage.put(it);
    let start = Instant::now();
    while lit(stage) == before {
        assert!(start.elapsed() < Duration::from_secs(30), "the pattern never comes");
        thread::sleep(Duration::from_millis(1));
        stage.play(0, 1);
    }
    let mut all = vec![lit(stage)];
    while all.len() < ticks {
        stage.play(0, 1);
        all.push(lit(stage));
    }
    all
}

const DARK: [u8; 3] = [0; 3];
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

fn change(it: Function, change: impl FnOnce(&mut Matrix)) -> Function {
    let FunctionKind::Matrix(mut matrix) = it.kind else { panic!("{it:?}") };
    change(&mut matrix);
    Function { kind: FunctionKind::Matrix(matrix), ..it }
}

fn matrix_group() {
    let without = change(plain_matrix(0xff_0000), |matrix| matrix.group = None);
    assert_eq!(pars(without, 1), [[DARK, DARK]]);
    assert_eq!(pars(plain_matrix(0xff_0000), 1), [[RED, RED]]);
}

fn matrix_pattern() {
    assert_eq!(pars(plain_matrix(0xff_0000), 2), [[RED, RED], [RED, RED]]);
    assert_eq!(pars(columns_matrix(RunOrder::Loop, false), 2), [[RED, DARK], [DARK, RED]]);
}

fn matrix_colours() {
    let two = change(columns_matrix(RunOrder::Loop, false), |matrix| {
        matrix.colours = vec![Some(0xff_0000), Some(0x00_00ff)];
    });
    assert_eq!(pars(two, 2), [[RED, DARK], [DARK, BLUE]], "from the first to the second");
}

/// Whether the first par is lit in each step of a text. It is in the middle of a grid that is narrower than a letter.
/// Each system has other fonts, but in all of them the middle of an I is lit.
fn texts(text: MatrixText, ticks: usize) -> Vec<bool> {
    let x = if text.motion == TextMotion::Vertical { 2 } else { 0 };
    let it = change(plain_matrix(0xff_0000), |matrix| matrix.pattern = PatternRef::Text(text));
    let mut stage = Stage::new();
    let mut group = stage.engine.show().groups[&PARS].clone();
    group.height = 20;
    group.width = 2 * x + 1;
    group.heads = vec![GroupHead { y: 10, ..cell(x, PAR) }];
    stage.edit(vec![Command::PutGroup(PARS, group)]);
    loaded_pars(&mut stage, it, ticks).iter().map(|[[red, ..], _]| *red > 0).collect()
}

fn matrix_text() {
    let font = "Sans Serif,-1,16,5,75,0,0,0,0,0".to_owned();
    let text = MatrixText {
        text: "I I".into(),
        font,
        motion: TextMotion::Letters,
        ..MatrixText::default()
    };
    // Both letters are in the middle of a grid that is too narrow for them.
    assert_eq!(texts(text.clone(), 3), [true, false, true]);
    let across = texts(MatrixText { motion: TextMotion::Horizontal, ..text.clone() }, 30);
    let starts = across.windows(2).filter(|pair| pair == &[false, true]).count();
    assert!(starts >= 2, "both letters pass by: {across:?}");
    let down = texts(MatrixText { motion: TextMotion::Vertical, ..text }, 60);
    let ends = down.windows(2).filter(|pair| pair == &[true, false]).count();
    assert!(ends >= 2, "both letters pass by: {down:?}");
}

/// Red, green, blue and dark next to each other.
fn picture(motion: PictureMotion, shift: (i32, i32)) -> Function {
    static FILE: LazyLock<String> = LazyLock::new(|| {
        let name = format!("qlcrs-story-{}.ppm", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, "P3 4 1 255  255 0 0  0 255 0  0 0 255  0 0 0").unwrap();
        path.display().to_string()
    });
    let picture = MatrixPicture { file: FILE.clone(), motion, shift };
    change(plain_matrix(0), |matrix| matrix.pattern = PatternRef::Picture(picture))
}

fn matrix_image() {
    assert_eq!(
        loaded_pars(&mut Stage::new(), picture(PictureMotion::Still, (0, 0)), 2),
        [[RED, GREEN]; 2]
    );
    let across = loaded_pars(&mut Stage::new(), picture(PictureMotion::Horizontal, (0, 0)), 4);
    assert_eq!(across, [[RED, GREEN], [GREEN, BLUE], [BLUE, DARK], [DARK, RED]]);
    let pages = loaded_pars(&mut Stage::new(), picture(PictureMotion::Pages, (0, 0)), 3);
    assert_eq!(pages, [[RED, GREEN], [BLUE, DARK], [RED, GREEN]]);
}

fn matrix_offset() {
    assert_eq!(
        loaded_pars(&mut Stage::new(), picture(PictureMotion::Still, (1, 0)), 1),
        [[GREEN, BLUE]]
    );
    let text = MatrixText {
        text: "I".into(),
        motion: TextMotion::Letters,
        shift: (0, 20),
        ..MatrixText::default()
    };
    assert_eq!(texts(MatrixText { shift: (0, 0), ..text.clone() }, 1), [true]);
    assert_eq!(texts(text, 1), [false], "it is below the grid");
}

fn matrix_pattern_options() {
    let turned = change(columns_matrix(RunOrder::Loop, false), |matrix| {
        matrix.properties.insert("side".into(), "Right".into());
    });
    assert_eq!(pars(turned, 2), [[DARK, RED], [RED, DARK]]);
}

fn matrix_blend_mode() {
    // Red is 128 in the matrix, which is half, and 200 below it.
    let blends =
        [(Blend::Normal, 200), (Blend::Mask, 100), (Blend::Add, 255), (Blend::Subtract, 200 - 128)];
    let below = FunctionId(11);
    for (blend, expected) in blends {
        let mut stage = Stage::new();
        stage.edit(vec![Command::PutFunction(below, scene(&[(PAR, 1, 200)]))]);
        stage.put(Function { blend, ..plain_matrix(0x80_0000) });
        stage.start(below);
        stage.start(IT);
        assert_near(&stage.play(1, 1), &[expected]);
    }
}

fn matrix_control_mode() {
    let dimmer = change(plain_matrix(0xff_ffff), |matrix| matrix.drives = MatrixDrives::Dimmer);
    assert_eq!(Stage::playing(dimmer).look(0), [255, 0, 0, 0]);
    assert_eq!(Stage::playing(plain_matrix(0xff_ffff)).look(0), [0, 255, 255, 255]);

    let lamp = FixtureId(9);
    let drives =
        [MatrixDrives::White, MatrixDrives::Amber, MatrixDrives::Uv, MatrixDrives::Shutter];
    for (channel, drives) in drives.into_iter().enumerate() {
        let mut stage = Stage::new();
        let group =
            FixtureGroup { name: "Lamp".into(), width: 1, height: 1, heads: vec![cell(0, lamp)] };
        stage.edit(vec![
            Command::PutDefinition(Arc::new(strobe())),
            Command::PutFixture(lamp, fixture(&strobe(), 100)),
            Command::PutGroup(PARS, group),
        ]);
        stage.put(change(plain_matrix(0xff_ffff), |matrix| matrix.drives = drives));
        stage.start(IT);
        let mut expected = [0; 4];
        expected[channel] = 255;
        assert_eq!(stage.look(100), expected, "{drives:?}");
    }
}

fn matrix_run_order() {
    let left = |order, backward, ticks| -> Vec<bool> {
        let frames = pars(columns_matrix(order, backward), ticks);
        frames.iter().map(|[left, _]| *left == RED).collect()
    };
    assert_eq!(left(RunOrder::Loop, false, 4), [true, false, true, false]);
    assert_eq!(left(RunOrder::Loop, true, 4), [false, true, false, true]);
    let once = pars(columns_matrix(RunOrder::Once, false), 3);
    assert_eq!(once, [[RED, DARK], [DARK, RED], [DARK, DARK]]);
    // With only two columns the way back looks like a loop, so it takes three.
    let mut stage = Stage::new();
    let mut group = stage.engine.show().groups[&PARS].clone();
    group.width = 3;
    stage.edit(vec![Command::PutGroup(PARS, group)]);
    stage.put(columns_matrix(RunOrder::PingPong, false));
    stage.start(IT);
    let left: Vec<_> = stage.play(1, 6).iter().map(|&red| red > 0).collect();
    assert_eq!(left, [true, false, false, false, true, false]);
}

fn matrix_speed() {
    let slow = timed(200, 0, 300, columns_matrix(RunOrder::Loop, false));
    let mut stage = Stage::playing(slow);
    let right = stage.play(11, 6);
    assert_near(&right, &[0, 0, 0, 127, 255, 255]);

    let mut stage = Stage::playing(timed(0, 200, 300, plain_matrix(0xff_0000)));
    stage.play(1, 1);
    stage.stop(IT);
    assert_near(&stage.play(1, 2), &[127, 0]);
}

fn matrix_in_beats() {
    let mut stage = Stage::new();
    // 120 beats a minute, so a beat takes 5 ticks. The speed counts thousandths of a beat.
    let beats = Beats { source: BeatSource::Internal, bpm: Bpm::whole(120).unwrap() };
    stage.edit(vec![Command::SetBeats(beats)]);
    let every_beat = timed(0, 0, 1000, columns_matrix(RunOrder::Loop, false));
    stage.put(Function { tempo: Tempo::Beats, ..every_beat });
    stage.start(IT);
    let red = stage.play(1, 21);
    let changes: Vec<_> = (1..21).filter(|&tick| red[tick] != red[tick - 1]).collect();
    assert_eq!(changes.len(), 4, "{red:?}");
    assert!(changes.windows(2).all(|pair| pair[1] - pair[0] == 5), "{red:?}");
}
