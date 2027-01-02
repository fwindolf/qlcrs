//! The rules of the timeline, without the window.

use std::collections::BTreeMap;
use std::sync::Arc;

use qlcrs_audacity::{Label, LabelTrack, Labels, MOST_LABELS};
use qlcrs_core::{
    Audio, Bpm, Chaser, ChaserStep, Command, Efx, Function, FunctionId, FunctionKind, Note, Scene,
    Show, Speed, SpeedSource, Tempo, Timeline, TimelineItem, Timing, Track,
};

use super::edits::{Board, Edit, OVERLAPS, Spot};
use super::notes::NoteSpot;
use crate::functions::edits::bring_notes;
use crate::shared::order::Towards;

const IT: FunctionId = FunctionId(0);
/// A chaser with steps of 1 and 3 seconds.
const STEPS: FunctionId = FunctionId(1);
/// An effect of 2 seconds.
const CIRCLE: FunctionId = FunctionId(2);
const WARM: FunctionId = FunctionId(3);
const FIRST: Spot = Spot { track: 0, item: 0 };

fn function(name: &str, duration: u32, kind: FunctionKind) -> Function {
    Function {
        name: name.into(),
        folder: String::new(),
        hidden: false,
        speed: Speed { duration, ..Speed::default() },
        tempo: Tempo::default(),
        blend: Default::default(),
        kind,
    }
}

fn item(function: FunctionId, start: u32, duration: Option<u32>) -> TimelineItem {
    TimelineItem { function, start, duration, colour: None, is_locked: false }
}

/// A show with these tracks.
fn board(tracks: &[&[TimelineItem]]) -> Board {
    let step = |duration| ChaserStep {
        function: WARM,
        speed: Speed { duration, ..Speed::default() },
        note: String::new(),
    };
    let timing = Timing { duration: SpeedSource::Step, ..Timing::default() };
    let chaser = Chaser { steps: vec![step(1000), step(3000)], timing };
    let track = |(at, items): (usize, &&[TimelineItem])| Track {
        name: format!("Track {}", at + 1),
        items: items.to_vec(),
        ..Track::default()
    };
    let tracks = tracks.iter().enumerate().map(track).collect();
    let timeline = Timeline { tracks, ..Timeline::default() };
    let functions = [
        (IT, function("Show", 0, FunctionKind::Timeline(timeline))),
        (STEPS, function("Steps", 0, FunctionKind::Chaser(chaser))),
        (CIRCLE, function("Circle", 2000, FunctionKind::Efx(Efx::default()))),
        (WARM, function("Warm", 0, FunctionKind::Scene(Scene::default()))),
    ];
    let show = Show { functions: functions.into(), ..Show::default() };
    Board { show: Arc::new(show), id: IT, lengths: BTreeMap::new() }
}

impl Board {
    /// The same after an edit.
    fn after(&self, edit: &Edit) -> Self {
        let mut show = Show::clone(&self.show);
        show.apply(&edit.commands).expect("it is allowed");
        Self { show: Arc::new(show), ..self.clone() }
    }

    fn places(&self) -> Vec<Vec<(u32, u32)>> {
        let tracks = &self.timeline().unwrap().tracks;
        tracks.iter().map(|it| it.items.iter().map(|item| self.span(item)).collect()).collect()
    }
}

#[test]
fn a_step_without_a_note_shows_what_it_plays() {
    let mut board = board(&[&[item(STEPS, 0, None)]]);
    let mut show = Show::clone(&board.show);
    let steps = show.functions.get_mut(&STEPS).unwrap();
    let FunctionKind::Chaser(chaser) = &mut steps.kind else { unreachable!() };
    chaser.steps[1].note = "chorus".into();
    board.show = Arc::new(show);
    let look = board.look(&item(STEPS, 0, None));
    let labels: Vec<_> = look.steps.iter().map(|step| step.label.as_str()).collect();
    assert_eq!(labels, ["Warm", "chorus"]);
}

#[test]
fn items_touch_but_never_overlap() {
    let board = board(&[&[item(STEPS, 1000, None), item(CIRCLE, 10_000, Some(2000))]]);
    assert_eq!(board.places(), [[(1000, 5000), (10_000, 12_000)]]);
    assert_eq!(board.move_item(FIRST, 6001).err(), Some(OVERLAPS));
    let moved = board.move_item(FIRST, 6000).unwrap().unwrap();
    assert_eq!(board.after(&moved).places(), [[(6000, 10_000), (10_000, 12_000)]]);
    assert!(board.move_item(FIRST, 1000).unwrap().is_none(), "nothing changes");
    assert_eq!(board.add(CIRCLE, Some(0), 4999).err(), Some(OVERLAPS));
}

#[test]
fn a_locked_item_stays() {
    let board = board(&[&[item(STEPS, 1000, None)]]);
    let locked = board.after(&board.lock(FIRST, true).unwrap());
    assert!(locked.move_item(FIRST, 6000).unwrap().is_none());
    let longer = locked.set_times(FIRST, 6000, 8000, false).unwrap().unwrap();
    assert_eq!(locked.after(&longer).places(), [[(1000, 9000)]], "only its duration changes");
}

#[test]
fn functions_go_to_the_track_or_a_new_one() {
    let board = board(&[&[item(STEPS, 1000, None)]]);
    let edit = board.add(CIRCLE, Some(0), 5000).unwrap().unwrap();
    assert_eq!(edit.item, Some(Spot { track: 0, item: 1 }));
    assert_eq!(board.after(&edit).places(), [[(1000, 5000), (5000, 7000)]]);
    let edit = board.add(CIRCLE, None, 0).unwrap().unwrap();
    assert_eq!(edit.item, Some(Spot { track: 1, item: 0 }));
}

#[test]
fn a_scene_becomes_a_sequence_on_its_own_track() {
    let board = board(&[&[]]);
    let after = board.after(&board.add(WARM, Some(0), 2000).unwrap().unwrap());
    assert_eq!(after.places(), [vec![], vec![(2000, 12_000)]]);
    let track = &after.timeline().unwrap().tracks[1];
    assert_eq!(track.name, "Warm");
    let FunctionKind::Sequence(sequence) = &after.show.functions[&track.items[0].function].kind
    else {
        panic!("it is a sequence")
    };
    assert_eq!(track.scene, Some(sequence.scene));
    assert_ne!(sequence.scene, WARM, "the scene of the user stays visible");
    assert!(after.show.functions[&sequence.scene].hidden);
    assert_eq!(after.show.functions[&WARM], board.show.functions[&WARM]);
}

#[test]
fn a_copy_keeps_the_length_of_its_item() {
    let board = board(&[&[item(CIRCLE, 0, Some(6000))]]);
    let circle = &board.show.functions[&CIRCLE];
    let copy = board.put_copy("Paste", (circle, Some(6000)), Some(0), 6000).unwrap().unwrap();
    assert_eq!(copy.label, "Paste Circle");
    let after = board.after(&copy);
    assert_eq!(after.places(), [[(0, 6000), (6000, 12_000)]]);
    let name = &after.show.functions[&after.item(copy.item.unwrap()).unwrap().function].name;
    assert_eq!(name, "Circle (Copy)");
}

#[test]
fn a_chaser_is_stretched_and_an_effect_as_chosen() {
    let board = board(&[&[item(STEPS, 0, None)], &[item(CIRCLE, 0, Some(2000))]]);
    let after = board.after(&board.set_times(FIRST, 500, 8000, false).unwrap().unwrap());
    assert_eq!(after.places()[0], [(500, 8500)]);
    assert_eq!(after.item(FIRST).unwrap().duration, None, "it still follows the chaser");
    let effect = Spot { track: 1, item: 0 };
    for (stretches, duration) in [(false, 2000), (true, 7000)] {
        let edit = board.set_times(effect, 0, 7000, stretches).unwrap().unwrap();
        let after = board.after(&edit);
        assert_eq!(after.places()[1], [(0, 7000)]);
        assert_eq!(after.show.functions[&CIRCLE].speed.duration, duration);
    }
}

#[test]
fn times_are_refused_if_the_next_item_is_there() {
    let board = board(&[&[item(CIRCLE, 0, Some(2000)), item(STEPS, 3000, None)]]);
    assert_eq!(board.set_times(FIRST, 0, 3001, false).err(), Some(OVERLAPS));
    assert!(board.set_times(FIRST, 0, 3000, false).unwrap().is_some());
}

#[test]
fn tracks_are_moved_muted_and_played_alone() {
    let board = board(&[&[item(STEPS, 0, None)], &[], &[]]);
    let edit = board.move_track(0, Towards::End).unwrap();
    assert_eq!(edit.track, Some(1));
    assert_eq!(board.after(&edit).places(), [vec![], vec![(0, 4000)], vec![]]);
    assert!(board.move_track(0, Towards::Start).is_none());
    let muted = |board: &Board| {
        board.timeline().unwrap().tracks.iter().map(|it| it.is_muted).collect::<Vec<_>>()
    };
    let solo = board.after(&board.solo_track(1).unwrap());
    assert_eq!((muted(&solo), solo.is_solo(1)), (vec![true, false, true], true));
    assert_eq!(muted(&solo.after(&solo.solo_track(1).unwrap())), [false; 3]);
}

#[test]
fn a_deleted_track_leaves_its_functions() {
    let board = board(&[&[item(STEPS, 0, None)]]);
    let edit = board.delete_track(0).unwrap();
    assert_eq!(edit.track, None);
    let after = board.after(&edit);
    assert!(after.places().is_empty());
    assert_eq!(after.show.functions.len(), board.show.functions.len());
}

#[test]
fn an_item_is_found_after_others_changed_the_show() {
    let board = board(&[&[item(STEPS, 0, None), item(CIRCLE, 9000, Some(2000))]]);
    let spot = Spot { track: 0, item: 1 };
    let wanted = board.item(spot).unwrap().clone();
    let gone = board.after(&board.delete_item(FIRST).unwrap());
    assert_eq!(gone.find(spot, &wanted, 2), Some(FIRST));
    let moved = board.after(&board.move_item(spot, 20_000).unwrap().unwrap());
    assert_eq!(moved.find(spot, &wanted, 2), Some(spot));
    let deleted = board.after(&board.delete_item(spot).unwrap());
    assert_eq!(deleted.find(spot, &wanted, 2), None);
}

#[test]
fn another_item_of_the_same_function_is_not_taken_for_a_deleted_one() {
    let items = [0, 10_000, 20_000].map(|start| item(STEPS, start, None));
    let board = board(&[&items]);
    let spot = Spot { track: 0, item: 1 };
    let deleted = board.after(&board.delete_item(spot).unwrap());
    assert_eq!(deleted.find(spot, &items[1], 3), None);
}

/// QLC+ 4 deletes a sequence whose scene is not that of its track when it opens the show.
#[test]
fn all_sequences_of_a_track_belong_to_its_scene() {
    let mut board = board(&[&[]]);
    let add = |board: &Board, track, at| board.new_sequence(track, at).unwrap().unwrap();
    board = board.after(&add(&board, 0, 0));
    board = board.after(&add(&board, 0, 5000));
    board = board.after(&board.add(WARM, Some(0), 20_000).unwrap().unwrap());
    let warm = board.timeline().unwrap().tracks[1].items[0].function;
    let warm = board.show.functions[&warm].clone();
    // The first track belongs to another scene, so the copies go to the one of theirs.
    board = board.after(&board.put_copy("Paste", (&warm, None), Some(0), 40_000).unwrap().unwrap());
    board = board.after(&board.add_track().unwrap());
    board = board.after(&board.put_copy("Paste", (&warm, None), Some(2), 0).unwrap().unwrap());
    let tracks = &board.timeline().unwrap().tracks;
    assert_eq!(tracks.iter().map(|track| track.items.len()).collect::<Vec<_>>(), [2, 2, 1]);
    for track in tracks {
        for item in &track.items {
            let FunctionKind::Sequence(sequence) = &board.show.functions[&item.function].kind
            else {
                panic!("it is a sequence")
            };
            assert_eq!(track.scene, Some(sequence.scene));
        }
    }
}

#[test]
fn a_function_without_a_length_gets_no_empty_item() {
    let mut board = board(&[&[]]);
    Arc::make_mut(&mut board.show).functions.get_mut(&CIRCLE).unwrap().speed.duration = 0;
    let after = board.after(&board.add(CIRCLE, Some(0), 0).unwrap().unwrap());
    assert_eq!(after.item(FIRST).unwrap().duration, None);
}

#[test]
fn steps_are_where_they_play() {
    let board = board(&[&[item(STEPS, 500, None)]]);
    let look = board.look(board.item(FIRST).unwrap());
    let steps: Vec<_> = look.steps.iter().map(|step| (step.start, step.end)).collect();
    assert_eq!(steps, [(0, 1000), (1000, 4000)]);
    assert_eq!(
        [499, 500, 1500, 4499, 4500].map(|ms| look.step_at(ms)),
        [None, Some(0), Some(1), Some(1), None]
    );
}

#[test]
fn times_in_beats_follow_the_tempo() {
    let mut board = board(&[&[item(CIRCLE, 4000, None)]]);
    let show = Arc::make_mut(&mut board.show);
    show.functions.get_mut(&CIRCLE).unwrap().tempo = Tempo::Beats;
    // Two beats from the fourth one on, at 120 beats per minute.
    assert_eq!(board.places(), [[(2000, 3000)]]);
    let moved = board.after(&board.move_item(FIRST, 3000).unwrap().unwrap());
    assert_eq!(moved.item(FIRST).unwrap().start, 6000);

    // What is new is placed by its own tempo, too.
    let added = board.add(CIRCLE, Some(0), 30_000).unwrap().unwrap();
    let circle = &board.show.functions[&CIRCLE];
    let pasted = board.put_copy("Paste", (circle, None), Some(0), 30_000).unwrap().unwrap();
    for edit in [added, pasted] {
        let after = board.after(&edit);
        assert_eq!(after.places()[0][1], (30_000, 31_000));
        assert_eq!(after.item(Spot { track: 0, item: 1 }).unwrap().start, 60_000);
    }
}

/// A moment after a beat, an item would start with the next one.
#[test]
fn whole_beats_stay_whole_at_every_tempo() {
    for bpm in 20..=300 {
        let mut board = board(&[&[item(CIRCLE, 0, Some(1000))]]);
        let show = Arc::make_mut(&mut board.show);
        show.functions.get_mut(&CIRCLE).unwrap().tempo = Tempo::Beats;
        show.beats.bpm = Bpm::whole(bpm).unwrap();
        for beat in [1, 4, 7, 250] {
            let at = (f64::from(beat) * show_beat(&board)).round() as u32;
            let edit = board.set_times(FIRST, at, at, false).unwrap().unwrap();
            let after = board.after(&edit);
            let item = after.item(FIRST).unwrap();
            let wanted = (beat * 1000, Some(beat * 1000));
            assert_eq!((item.start, item.duration), wanted, "{bpm}");
        }
    }
}

fn show_beat(board: &Board) -> f64 {
    board.show.beats.bpm.beat_ms()
}

#[test]
fn an_edit_has_a_command_for_everything_new() {
    let board = board(&[&[]]);
    let edit = board.new_sequence(0, 0).unwrap().unwrap();
    let put = |command: &Command| match command {
        Command::PutFunction(id, _) => *id,
        other => panic!("{other:?}"),
    };
    let ids: Vec<_> = edit.commands.iter().map(put).collect();
    assert_eq!(ids.len(), 3, "the scene, the sequence and the show");
    assert_eq!(ids.last(), Some(&IT));
}

fn text(text: &str, length: u32) -> Note {
    Note { text: text.into(), length, colour: None }
}

fn at(row: usize, start: u32) -> NoteSpot {
    NoteSpot { row, start }
}

fn write(board: &Board, spot: NoteSpot, note: Note) -> Board {
    board.after(&board.write_note(None, spot, note).unwrap().unwrap())
}

fn texts(board: &Board, row: usize) -> Vec<(u32, &str)> {
    let notes = &board.timeline().unwrap().notes[row].notes;
    notes.iter().map(|(start, note)| (*start, note.text.as_str())).collect()
}

#[test]
fn texts_are_moved_but_never_lost() {
    let board = board(&[&[item(STEPS, 1000, None)]]);
    let board = write(&board, at(0, 0), text("Verse", 0));
    let board = write(&board, at(0, 9000), text("Chorus", 2500));
    let same = board.write_note(Some(at(0, 0)), at(0, 0), text("Verse", 0));
    assert!(same.unwrap().is_none(), "nothing changes");
    assert!(board.move_note(at(0, 0), at(0, 9000)).is_err(), "another one is there");
    assert!(board.write_note(None, at(0, 0), text("New", 0)).is_err());
    let moved = board.after(&board.move_note(at(0, 0), at(0, 4000)).unwrap().unwrap());
    assert_eq!(texts(&moved, 0), [(4000, "Verse"), (9000, "Chorus")]);
    let mut edges = moved.edges(None);
    edges.sort_unstable();
    assert_eq!(edges, [1000, 4000, 5000, 9000, 11_500]);
    let left = moved.after(&moved.delete_note(at(0, 4000)).unwrap());
    assert_eq!(texts(&left, 0), [(9000, "Chorus")]);
    assert_eq!(left.timeline().unwrap().tracks, board.timeline().unwrap().tracks);
}

#[test]
fn a_text_goes_to_another_text_track() {
    let board = write(&board(&[&[]]), at(0, 500), text("Verse", 300));
    let board = board.after(&board.add_note_row().unwrap());
    assert_eq!(board.note_rows(), 2);
    let edit = board.move_note(at(0, 500), at(1, 500)).unwrap().unwrap();
    let moved = board.after(&edit);
    assert_eq!((texts(&moved, 0), texts(&moved, 1)), (vec![], vec![(500, "Verse")]));
    assert_eq!(moved.note(at(1, 500)).unwrap().length, 300);
    let left = moved.after(&moved.delete_note_row(0).unwrap());
    assert_eq!((left.note_rows(), texts(&left, 0)), (1, vec![(500, "Verse")]));
}

/// A show with a sound from second 2, and another one.
fn with_music() -> Board {
    let sound = |file: &str| {
        let (file, device) = (file.into(), String::new());
        FunctionKind::Audio(Audio { file, device, volume: 100, loops: false })
    };
    let mut board = board(&[&[item(STEPS, 2000, Some(1000)), item(CIRCLE, 8000, Some(1000))]]);
    let show = Arc::make_mut(&mut board.show);
    for (id, file) in [(STEPS, "/music/Song.wav"), (CIRCLE, "/music/Other.mp3")] {
        show.functions.get_mut(&id).unwrap().kind = sound(file);
    }
    board
}

fn labels(sound: &str) -> Labels {
    let label = |start, length, text: &str| Label { start, length, text: text.into() };
    let track = |name: &str, labels| LabelTrack { name: name.into(), labels };
    Labels {
        tracks: vec![
            track("Parts", vec![label(0, 0, "Intro"), label(500, 250, "Verse")]),
            track("Empty", vec![]),
            track("", vec![label(100, 0, "Flash")]),
        ],
        sounds: vec![sound.into()],
    }
}

#[test]
fn imported_labels_start_with_their_music_and_move_with_it() {
    let board = with_music();
    let (edit, first) = board.import_labels(labels("song"), "Project.aup3", None).unwrap();
    assert_eq!(first, at(0, 2000));
    let board = board.after(&edit);
    assert_eq!(texts(&board, 0), [(2000, "Intro"), (2500, "Verse")]);
    assert_eq!(texts(&board, 1), [(2100, "Flash")]);
    assert_eq!((board.note_row_name(0), board.note_row_name(1)), ("Parts", "Project"));
    assert_eq!(board.note_sound(0), Some("/music/Song.wav"));

    let moved = board.move_item(FIRST, 3000).unwrap().unwrap();
    let moved = board.after(&moved);
    assert_eq!(texts(&moved, 0), [(3000, "Intro"), (3500, "Verse")]);

    let (edit, first) = board.import_labels(labels("Other"), "x.txt", None).unwrap();
    assert_eq!(first, at(2, 8000), "below those that are there");
    assert_eq!(texts(&board.after(&edit), 0), texts(&board, 0));
}

#[test]
fn labels_of_unknown_music_keep_their_times() {
    let board = with_music();
    let (edit, _) = board.import_labels(labels("Something"), "Project.aup3", None).unwrap();
    let after = board.after(&edit);
    assert_eq!((texts(&after, 0)[0], after.note_sound(0)), ((0, "Intro"), None));
    let (_, first) = board.import_labels(labels("Something"), "Project.aup3", Some(FIRST)).unwrap();
    assert_eq!(first.start, 2000, "they are about the selected music");
    assert!(board.import_labels(Labels::default(), "Project.aup3", None).is_none());
}

#[test]
fn music_does_not_snap_to_texts_that_go_with_it() {
    let board = with_music();
    let (edit, _) = board.import_labels(labels("song"), "Project.aup3", None).unwrap();
    let board = write(&board.after(&edit), at(2, 6000), text("Elsewhere", 0));
    assert_eq!(board.edges(Some(FIRST)), [8000, 9000, 6000]);
}

#[test]
fn texts_stay_with_a_sound_that_gets_another_file() {
    let board = with_music();
    let (edit, _) = board.import_labels(labels("song"), "Project.aup3", None).unwrap();
    let board = board.after(&edit);
    let commands = bring_notes(&board.show, STEPS, "/music/New.wav");
    let after = board.after(&Edit { label: String::new(), commands, item: None, track: None });
    assert_eq!(after.note_sound(0), Some("/music/New.wav"));
    assert!(bring_notes(&board.show, CIRCLE, "/music/New.wav").is_empty(), "no text is about it");
}

#[test]
fn many_labels_at_one_time_follow_each_other() {
    let label = |_| Label { start: 100, length: 0, text: "Beat".into() };
    let track = LabelTrack { name: "Beats".into(), labels: (0..MOST_LABELS).map(label).collect() };
    let labels = Labels { tracks: vec![track], sounds: Vec::new() };
    let (edit, _) = board(&[&[]]).import_labels(labels, "x.txt", None).unwrap();
    let after = board(&[&[]]).after(&edit);
    let starts: Vec<_> = texts(&after, 0).into_iter().map(|(start, _)| start).collect();
    assert!(starts.into_iter().eq(100..100 + MOST_LABELS as u32));
}

#[test]
fn the_row_that_is_always_there_cannot_be_deleted() {
    let empty = board(&[&[]]);
    assert!(!empty.has_note_row(0));
    assert!(write(&empty, at(0, 0), text("Verse", 0)).has_note_row(0));
    assert!(empty.after(&empty.add_note_row().unwrap()).has_note_row(0));
}
