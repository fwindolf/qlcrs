mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qlcrs_core::LiveAction::*;
use qlcrs_core::*;

const A: FunctionId = FunctionId(1);
const B: FunctionId = FunctionId(2);
const STEPS: FunctionId = FunctionId(3);
const TIMELINE: FunctionId = FunctionId(10);
const TICK: Duration = Duration::from_millis(100);

fn item(function: FunctionId, start: u32, duration: u32) -> TimelineItem {
    let duration = (duration > 0).then_some(duration);
    TimelineItem { function, start, duration, colour: None, is_locked: false }
}

fn timeline<const N: usize>(tracks: [Vec<TimelineItem>; N]) -> Timeline {
    let tracks = tracks.map(|items| Track { items, ..Track::default() });
    Timeline { tracks: tracks.into(), ..Timeline::default() }
}

fn put(timeline: Timeline) -> Command {
    Command::PutFunction(TIMELINE, function(FunctionKind::Timeline(timeline)))
}

/// Sets the dimmer to 1, 2, 3 and 4 for 200 ms each.
fn steps(order: RunOrder) -> Function {
    let scenes = (1..5).map(|value| SequenceStep {
        values: values(&[(PAR, 0, value)]),
        speed: Speed { duration: 200, ..Speed::default() },
        ..SequenceStep::default()
    });
    let timing = Timing { order, duration: SpeedSource::Step, ..Timing::default() };
    function(FunctionKind::Sequence(Sequence { scene: A, steps: scenes.collect(), timing }))
}

struct Rig {
    history: History,
    playback: Playback,
}

impl Rig {
    /// `A` sets the first dimmer to 100 and `B` the second one to 200.
    fn new(timeline: Timeline) -> Self {
        let mut rig = Self { history: rig(), playback: Playback::default() };
        rig.edit(vec![
            Command::PutFunction(A, scene(&[(PAR, 0, 100)])),
            Command::PutFunction(B, scene(&[(PAR_2, 0, 200)])),
            Command::PutFunction(STEPS, steps(RunOrder::Loop)),
            put(timeline),
        ]);
        rig
    }

    fn edit(&mut self, commands: Vec<Command>) {
        self.history.apply("test", "Edit", commands).unwrap();
        self.playback.set_plan(Arc::new(Plan::new(self.history.show())));
    }

    /// Both dimmers after each tick.
    fn play(&mut self, ticks: usize) -> Vec<(u8, u8)> {
        let frame = |frames: &[[u8; UNIVERSE_SIZE]]| (frames[0][0], frames[0][10]);
        (0..ticks).map(|_| frame(self.playback.tick(TICK))).collect()
    }

    fn dimmer(&mut self, ticks: usize) -> Vec<u8> {
        self.play(ticks).into_iter().map(|(dimmer, _)| dimmer).collect()
    }
}

#[test]
fn functions_start_and_end_at_their_times() {
    let mut rig = Rig::new(timeline([vec![item(A, 100, 200)], vec![item(B, 200, 200)]]));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(5), [(0, 0), (100, 0), (100, 200), (0, 200), (0, 0)]);
    assert_eq!(rig.playback.position_ms(TIMELINE), None);
    assert!(rig.playback.state().active.is_empty());
}

#[test]
fn a_function_goes_on_while_another_item_needs_it() {
    let overlap = timeline([vec![item(A, 0, 200)], vec![item(A, 100, 300)]]);
    let mut rig = Rig::new(overlap);
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.dimmer(5), [100, 100, 100, 100, 0]);
}

#[test]
fn an_item_right_after_another_one_starts_its_function_again() {
    let mut rig = Rig::new(timeline([vec![item(STEPS, 0, 300), item(STEPS, 300, 300)]]));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.dimmer(7), [1, 1, 2, 1, 1, 2, 0]);
}

#[test]
fn an_item_without_a_duration_lasts_as_long_as_its_function() {
    let mut rig = Rig::new(timeline([vec![item(STEPS, 0, 0)], vec![item(B, 0, 1000)]]));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.dimmer(9), [1, 1, 2, 2, 3, 3, 4, 4, 0]);
}

#[test]
fn stopping_a_timeline_stops_its_functions() {
    let mut rig = Rig::new(timeline([vec![item(A, 0, 1000)]]));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.dimmer(2), [100, 100]);
    rig.playback.act(Stop(TIMELINE));
    assert_eq!(rig.dimmer(1), [0]);
}

#[test]
fn the_level_of_a_timeline_dims_all_tracks() {
    let mut rig = Rig::new(timeline([vec![item(A, 0, 1000)], vec![item(B, 100, 1000)]]));
    rig.playback.act(Level(TIMELINE, 0.5));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(2), [(50, 0), (50, 100)]);
    rig.playback.act(Level(TIMELINE, 1.0));
    assert_eq!(rig.play(1), [(100, 200)]);
}

#[test]
fn muting_a_track_ends_its_items() {
    let mut timeline = timeline([vec![item(A, 0, 1000)], vec![item(B, 0, 1000)]]);
    let mut rig = Rig::new(timeline.clone());
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(1), [(100, 200)]);
    timeline.tracks[0].is_muted = true;
    rig.edit(vec![put(timeline)]);
    assert_eq!(rig.play(1), [(0, 200)]);
}

#[test]
fn it_starts_in_the_middle_as_if_it_had_played_from_the_beginning() {
    let items = timeline([vec![item(STEPS, 100, 1500)], vec![item(B, 0, 300)]]);
    let mut whole = Rig::new(items.clone());
    whole.playback.act(Start(TIMELINE));
    let whole = whole.play(17);
    // The steps repeat after 800 ms.
    for ticks in 1..15 {
        let mut rig = Rig::new(items.clone());
        rig.playback.act(StartFrom(TIMELINE, ticks as u32 * 100));
        assert_eq!(rig.play(17 - ticks), whole[ticks..], "from {ticks}");
    }
}

#[test]
fn a_running_timeline_goes_to_another_position() {
    let mut rig = Rig::new(timeline([vec![item(A, 0, 200)], vec![item(B, 500, 400)]]));
    rig.playback.act(Level(TIMELINE, 0.5));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(1), [(50, 0)]);
    rig.playback.act(StartFrom(TIMELINE, 600));
    // What ran before ends with the next tick.
    assert_eq!(rig.play(2), [(50, 100), (0, 100)]);
    assert_eq!(rig.playback.position_ms(TIMELINE), Some(800));
    rig.playback.act(StartFrom(TIMELINE, 0));
    assert_eq!(rig.play(2), [(50, 100), (50, 0)]);
}

#[test]
fn an_edit_takes_effect_while_it_plays() {
    let mut rig = Rig::new(timeline([vec![item(STEPS, 0, 2000)], vec![item(B, 900, 100)]]));
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(3), [(1, 0), (1, 0), (2, 0)]);
    // The steps go on, and the scene is now where the timeline is.
    rig.edit(vec![put(timeline([vec![item(STEPS, 0, 500)], vec![item(B, 200, 200)]]))]);
    assert_eq!(rig.play(3), [(2, 200), (3, 0), (0, 0)]);
}

fn internal(bpm: Bpm) -> Command {
    Command::SetBeats(Beats { source: BeatSource::Internal, bpm })
}

#[test]
fn functions_that_count_beats_wait_for_the_first_one() {
    let mut rig = Rig::new(timeline([vec![item(A, 1000, 1000)], vec![item(B, 0, 100)]]));
    let in_beats = Function { tempo: Tempo::Beats, ..scene(&[(PAR, 0, 100)]) };
    // A beat takes 3 ticks.
    rig.edit(vec![internal(Bpm::whole(200).unwrap()), Command::PutFunction(A, in_beats)]);
    rig.playback.act(Start(TIMELINE));
    // A scene in beats is there with the next beat.
    assert_eq!(rig.dimmer(9), [0, 0, 0, 0, 0, 33, 66, 100, 0]);
    assert!(rig.playback.state().active.is_empty());
}

#[test]
fn a_tempo_between_whole_ones_does_not_drift() {
    // 660.5 beats in 5 minutes, which is 132.1 per minute and 454.2 ms for a beat.
    let mut rig = Rig::new(timeline([vec![item(A, 0, 1000)], vec![item(B, 660_000, 1000)]]));
    let in_beats = |scene| Function { tempo: Tempo::Beats, ..scene };
    rig.edit(vec![
        internal(Bpm::from_thousandths(132_100).unwrap()),
        Command::PutFunction(A, in_beats(scene(&[(PAR, 0, 100)]))),
        Command::PutFunction(B, in_beats(scene(&[(PAR_2, 0, 200)]))),
    ]);
    rig.playback.act(Start(TIMELINE));
    let first = rig.play(10).iter().position(|(dimmer, _)| *dimmer > 0).unwrap() as f64;
    let last = 10 + rig.play(3010).iter().position(|(_, dimmer)| *dimmer > 0).unwrap();
    let expected = 660.0 * 60_000.0 / 132.1 / 100.0;
    let found = last as f64 - first;
    assert!((found - expected).abs() <= 1.0, "{found} ticks instead of {expected}");
}

fn anchor(at_ms: u32, thousandths: u32, beats_per_bar: u8) -> Anchor {
    let bpm = Bpm::from_thousandths(thousandths).unwrap();
    Anchor { at_ms, bpm, beats_per_bar: beats_per_bar.try_into().unwrap() }
}

fn lines(tempo: &TempoMap, from_ms: u32, to_ms: u32) -> Vec<(u32, i64, u8)> {
    tempo.beats(from_ms, to_ms).map(|line| (line.at_ms, line.bar, line.beat)).collect()
}

#[test]
fn bars_start_at_the_anchors() {
    let tempo = TempoMap { first: anchor(700, 120_000, 4), later: vec![anchor(3400, 90_500, 3)] };
    let expected = [
        (200, 0, 4),
        (700, 1, 1),
        (1200, 1, 2),
        (1700, 1, 3),
        (2200, 1, 4),
        (2700, 2, 1),
        (3200, 2, 2),
        // The bar before is shorter.
        (3400, 3, 1),
        (4063, 3, 2),
        (4726, 3, 3),
        (5389, 4, 1),
    ];
    assert_eq!(lines(&tempo, 0, 5400), expected);
    for from in [0, 201, 3200, 3400, 3401] {
        let after: Vec<_> = expected.into_iter().filter(|line| line.0 >= from).collect();
        assert_eq!(lines(&tempo, from, 5400), after, "from {from}");
    }
    assert_eq!(lines(&TempoMap::default(), 500, 500), []);
}

#[test]
fn a_timeline_needs_valid_parts() {
    let mut rig = Rig::new(Timeline::default());
    let mut refused =
        |timeline| rig.history.apply("test", "Edit", vec![put(timeline)]).unwrap_err();
    let tempo = TempoMap { first: anchor(700, 1000, 4), later: vec![anchor(700, 1000, 4)] };
    let error = refused(Timeline { tempo, ..Timeline::default() });
    assert_eq!(error, CommandError::InvalidTempo(TIMELINE));
    let error = refused(timeline([vec![item(TIMELINE, 0, 1)]]));
    assert_eq!(error, CommandError::StartsItself(TIMELINE));
    let error = refused(timeline([vec![item(FunctionId(99), 0, 1)]]));
    assert_eq!(error, CommandError::UnknownFunction(FunctionId(99)));
    let track = Track { scene: Some(STEPS), ..Track::default() };
    let error = refused(Timeline { tracks: vec![track], ..Timeline::default() });
    assert_eq!(error, CommandError::NotAScene(STEPS));
}

#[test]
fn a_track_forgets_its_scene_when_that_is_deleted() {
    let track = Track { scene: Some(B), ..Track::default() };
    let mut rig = Rig::new(Timeline { tracks: vec![track], ..Timeline::default() });
    let before = rig.history.show().clone();
    rig.edit(vec![Command::RemoveFunction(B)]);
    let FunctionKind::Timeline(timeline) = &rig.history.show().functions[&TIMELINE].kind else {
        panic!("no timeline");
    };
    assert_eq!(timeline.tracks[0].scene, None);
    rig.history.undo().unwrap();
    assert_eq!(*rig.history.show(), before);
}

#[test]
fn it_goes_on_after_a_restart() {
    let items = timeline([vec![item(STEPS, 0, 700)], vec![item(B, 300, 300)]]);
    let mut whole = Rig::new(items.clone());
    whole.playback.act(Start(TIMELINE));
    let whole = whole.play(8);
    let mut rig = Rig::new(items);
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(4), whole[..4]);
    let saved = serde_json::to_string(&rig.playback.saved()).unwrap();
    let mut again = Playback::default();
    let plan = Arc::new(Plan::new(rig.history.show()));
    assert!(again.restore(plan, serde_json::from_str(&saved).unwrap(), Duration::ZERO));
    rig.playback = again;
    assert_eq!(rig.play(4), whole[4..]);
}

#[test]
fn a_collection_lasts_as_long_as_its_longest_member() {
    let mut rig = Rig::new(Timeline::default());
    let lasting =
        |duration, scene| Function { speed: Speed { duration, ..Speed::default() }, ..scene };
    let both = FunctionId(4);
    rig.edit(vec![
        Command::PutFunction(A, lasting(300, scene(&[(PAR, 0, 100)]))),
        Command::PutFunction(B, lasting(200, scene(&[(PAR_2, 0, 200)]))),
        Command::PutFunction(both, function(FunctionKind::Collection(vec![A, B]))),
        put(timeline([vec![item(both, 0, 0)], vec![item(STEPS, 300, 100)]])),
    ]);
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.play(5), [(100, 200), (100, 200), (100, 200), (1, 0), (0, 0)]);
}

#[test]
fn it_can_go_back_at_any_time() {
    for ticks in 1..6 {
        let mut rig = Rig::new(timeline([vec![item(A, 0, 300)], vec![item(B, 500, 100)]]));
        rig.playback.act(Start(TIMELINE));
        rig.play(ticks);
        rig.playback.act(StartFrom(TIMELINE, 0));
        rig.play(1);
        let expected = [(100, 0), (100, 0), (0, 0), (0, 0), (0, 200), (0, 0)];
        assert_eq!(rig.play(6), expected, "after {ticks}");
    }
}

#[test]
fn a_timeline_and_a_sound_play_again_right_after_they_ended() {
    let (inner, sound) = (FunctionId(5), FunctionId(6));
    let audio = Audio { file: String::new(), device: String::new(), volume: 100, loops: false };
    let mut rig = Rig::new(Timeline::default());
    let speed = Speed { duration: 300, ..Speed::default() };
    rig.edit(vec![
        Command::PutFunction(sound, Function { speed, ..function(FunctionKind::Audio(audio)) }),
        Command::PutFunction(
            inner,
            function(FunctionKind::Timeline(timeline([vec![item(A, 0, 300)]]))),
        ),
        put(timeline([
            vec![item(inner, 0, 300), item(inner, 300, 300)],
            vec![item(sound, 0, 300), item(sound, 300, 300)],
        ])),
    ]);
    rig.playback.act(Start(TIMELINE));
    for tick in 0..6 {
        assert_eq!(rig.dimmer(1), [100], "tick {tick}");
        // In the last tick of its duration it is over already.
        let is_active = rig.playback.state().active.contains(&sound);
        assert_eq!(is_active, tick % 3 < 2, "tick {tick}");
    }
    assert_eq!(rig.dimmer(1), [0]);
    assert_eq!(rig.playback.state().active, []);
}

#[test]
fn a_sound_ends_after_its_duration_unless_it_loops() {
    let mut rig = Rig::new(Timeline::default());
    for (loops, lasts) in [(false, 3), (true, 9)] {
        let audio = Audio { file: String::new(), device: String::new(), volume: 100, loops };
        let speed = Speed { duration: 300, ..Speed::default() };
        let audio = Function { speed, ..function(FunctionKind::Audio(audio)) };
        rig.edit(vec![Command::PutFunction(TIMELINE, audio)]);
        rig.playback.act(Start(TIMELINE));
        let ticks = (0..9).take_while(|_| {
            rig.play(1);
            !rig.playback.state().active.is_empty()
        });
        assert!((lasts - 1..=lasts).contains(&ticks.count()), "loops: {loops}");
        rig.playback.act(Stop(TIMELINE));
        rig.play(1);
    }
}

#[test]
fn a_video_ends_after_its_duration_but_a_picture_stays() {
    let mut rig = Rig::new(Timeline::default());
    let cases = [("a.mp4", false, 3), ("a.mp4", true, 9), ("a.PNG", false, 9), ("png", false, 3)];
    for (source, loops, lasts) in cases {
        let video = Video { source: source.into(), loops, view: VideoView::default() };
        let speed = Speed { duration: 300, ..Speed::default() };
        let video = Function { speed, ..function(FunctionKind::Video(video)) };
        rig.edit(vec![Command::PutFunction(TIMELINE, video)]);
        rig.playback.act(Start(TIMELINE));
        let ticks = (0..9).take_while(|_| {
            rig.play(1);
            !rig.playback.state().active.is_empty()
        });
        assert!((lasts - 1..=lasts).contains(&ticks.count()), "{source}, loops: {loops}");
        rig.playback.act(Stop(TIMELINE));
        rig.play(1);
    }
}

#[test]
fn very_late_and_endless_items_do_no_harm() {
    let mut rig = Rig::new(timeline([vec![item(A, 100, u32::MAX - 1)], vec![item(B, 0, 100)]]));
    let in_beats = Function { tempo: Tempo::Beats, ..scene(&[(PAR_2, 0, 200)]) };
    rig.edit(vec![internal(Bpm::whole(200).unwrap()), Command::PutFunction(B, in_beats)]);
    rig.playback.act(Start(TIMELINE));
    assert_eq!(rig.dimmer(4), [0, 100, 100, 100]);
    for start in [3_000_000_000, u32::MAX] {
        rig.playback.act(StartFrom(TIMELINE, start));
        rig.play(5);
    }
}

#[test]
fn deep_nesting_does_no_harm() {
    let mut rig = Rig::new(Timeline::default());
    let id = |level: u32| FunctionId(1000 + level);
    let mut commands: Vec<_> = (1..20_000)
        .map(|level| {
            let inner = timeline([vec![item(id(level - 1), 1000, 0)]]);
            Command::PutFunction(id(level), function(FunctionKind::Timeline(inner)))
        })
        .collect();
    commands.insert(0, Command::PutFunction(id(0), steps(RunOrder::Once)));
    let mut show = rig.history.show().clone();
    for command in commands {
        let Command::PutFunction(id, function) = command else { unreachable!() };
        show.functions.insert(id, function);
    }
    rig.playback.set_plan(Arc::new(Plan::new(&show)));
    rig.playback.act(Start(id(19_999)));
    rig.play(2);
    assert_eq!(rig.playback.position_ms(id(19_999)), Some(200));
}

const SONG: FunctionId = FunctionId(7);

fn sound(loops: bool) -> Function {
    let audio = Audio { file: "song.ogg".into(), device: String::new(), volume: 50, loops };
    let speed = Speed { fade_in: 10, fade_out: 700, duration: 1000 };
    Function { speed, ..function(FunctionKind::Audio(audio)) }
}

/// Plays the sound in [`SONG`] from 200 ms on.
fn with_sound() -> Rig {
    let mut rig = Rig::new(Timeline::default());
    let items = timeline([vec![item(SONG, 200, 1000)], vec![item(B, 700, 100)]]);
    rig.edit(vec![Command::PutFunction(SONG, sound(false)), put(items)]);
    rig
}

#[test]
fn tells_which_sounds_play() {
    let mut rig = with_sound();
    rig.playback.act(Level(TIMELINE, 0.5));
    rig.playback.act(Start(TIMELINE));
    rig.play(2);
    assert_eq!(rig.playback.sounds(), []);
    rig.play(1);
    let id = rig.playback.sounds()[0].id;
    let expected = Sound {
        id,
        function: SONG,
        file: "song.ogg".into(),
        device: String::new(),
        loops: false,
        position_ms: 0,
        volume: 0.25,
        fade_in_ms: 10,
        fade_out_ms: 700,
        is_paused: false,
        view: None,
    };
    assert_eq!(rig.playback.sounds(), std::slice::from_ref(&expected));

    rig.playback.act(Pause(TIMELINE, true));
    rig.play(3);
    assert_eq!(rig.playback.sounds(), [Sound { is_paused: true, ..expected.clone() }]);
    assert_eq!(
        rig.playback.positions()[0],
        Position { function: TIMELINE, position_ms: 300, is_paused: true }
    );
    rig.playback.act(Pause(TIMELINE, false));
    rig.play(1);
    assert_eq!(rig.playback.sounds(), [Sound { position_ms: 100, ..expected }]);

    // Again from the start of the item, while the sound from before fades out.
    rig.playback.act(StartFrom(TIMELINE, 200));
    rig.play(1);
    assert_ne!(rig.playback.sounds()[0].id, id);
    assert_eq!(rig.playback.ended_sounds(), [(id, 700)]);
    rig.playback.act(Stop(TIMELINE));
    rig.play(1);
    assert_eq!(rig.playback.sounds(), []);
}

#[test]
fn a_timeline_follows_its_sound() {
    // The sound comes 100 ms late, or it is 150 ms ahead.
    for (offset, scene_comes) in [(-100_i32, 5), (150, 3)] {
        let mut rig = with_sound();
        rig.playback.act(Start(TIMELINE));
        rig.play(3);
        let id = rig.playback.sounds()[0].id;
        let mut heard = 100 + offset;
        let came = (0..12).find(|_| {
            rig.playback.report_sound(id, heard as u32);
            heard += 100;
            rig.play(1)[0].1 > 0
        });
        assert_eq!(came, Some(scene_comes), "{offset} ms");
        let timeline = rig.playback.position_ms(TIMELINE).unwrap();
        assert_eq!(timeline as i32, 200 + heard, "{offset} ms");
    }
}

#[test]
fn a_timeline_only_follows_what_it_started() {
    // Somebody else started the sound, and it is far ahead.
    let mut rig = with_sound();
    rig.playback.act(Start(SONG));
    rig.play(1);
    let id = rig.playback.sounds()[0].id;
    rig.playback.act(Start(TIMELINE));
    for heard in (600..1200).step_by(100) {
        rig.playback.report_sound(id, heard);
        rig.play(1);
    }
    assert_eq!(rig.playback.position_ms(TIMELINE), Some(600));

    // Its own sound is held.
    let mut rig = with_sound();
    rig.playback.act(Start(TIMELINE));
    rig.play(3);
    rig.playback.report_sound(rig.playback.sounds()[0].id, 100);
    rig.playback.act(Pause(SONG, true));
    rig.play(5);
    assert_eq!(rig.playback.position_ms(TIMELINE), Some(800));
}

#[test]
fn a_sound_starts_again_although_the_one_before_is_over() {
    let mut rig = Rig::new(Timeline::default());
    rig.edit(vec![Command::PutFunction(SONG, sound(false))]);
    rig.playback.act(Start(SONG));
    rig.play(1);
    let id = rig.playback.sounds()[0].id;
    rig.playback.act(StartFrom(SONG, 300));
    rig.playback.end_sound(id);
    rig.play(1);
    let sound = &rig.playback.sounds()[0];
    assert_ne!(sound.id, id);
    assert_eq!(sound.position_ms, 300);
}

#[test]
fn a_timeline_goes_on_when_its_sound_is_lost() {
    let mut rig = with_sound();
    rig.playback.act(Start(TIMELINE));
    rig.play(3);
    let id = rig.playback.sounds()[0].id;
    rig.playback.report_sound(id, 100);
    let whole = rig.play(20);
    assert_eq!(whole[4], (0, 200));
    assert!(rig.playback.state().active.is_empty(), "it ends");
}

#[test]
fn the_end_of_the_file_ends_a_sound() {
    let mut rig = Rig::new(Timeline::default());
    rig.edit(vec![Command::PutFunction(SONG, sound(false))]);
    rig.playback.act(Start(SONG));
    rig.play(1);
    let id = rig.playback.sounds()[0].id;
    // The file is longer than the show knows.
    for ms in (0..2000).step_by(100) {
        rig.playback.report_sound(id, ms);
        rig.play(1);
    }
    assert_eq!(rig.playback.state().active, [SONG]);
    rig.playback.end_sound(SoundId(99));
    rig.playback.end_sound(id);
    rig.play(1);
    assert_eq!(rig.playback.sounds(), []);
}

#[test]
fn stopping_everything_fades_sounds_out() {
    let mut rig = Rig::new(Timeline::default());
    let mut sound = sound(true);
    sound.speed.fade_out = 0;
    rig.edit(vec![Command::PutFunction(SONG, sound)]);
    rig.playback.act(Start(SONG));
    rig.play(1);
    let id = rig.playback.sounds()[0].id;
    rig.playback.act(StopAll { fade_out: 400 });
    rig.play(1);
    assert_eq!(rig.playback.ended_sounds(), [(id, 400)]);
}
