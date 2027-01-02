//! Shows of QLC+, which are timelines here: read, edited and written.

use std::num::NonZeroU8;
use std::path::Path;

use qlcrs_core::*;
use qlcrs_qlc::{Companion, Import, Library, Skipped, read_project, read_project_with};

const SHOW: FunctionId = FunctionId(3);

/// A project with a scene, a chaser and this show.
fn project(show: &str) -> String {
    format!(
        "<Workspace><Engine>\
         <Function ID=\"1\" Type=\"Scene\" Name=\"Red\"/>\
         <Function ID=\"2\" Type=\"Audio\" Name=\"Song\"><Speed FadeIn=\"100\" FadeOut=\"0\" Duration=\"0\"/>\
         <RunOrder>Loop</RunOrder><Source Volume=\"0.35\" Device=\"hw:1\">song.flac</Source></Function>\
         <Function ID=\"3\" Type=\"Show\" Name=\"Evening\">{show}</Function>\
         </Engine></Workspace>"
    )
}

const TRACKS: &str = "<TimeDivision Type=\"BPM_3_4\" BPM=\"97\"/>\
    <Track ID=\"1\" Name=\"Second\" isMute=\"1\"/>\
    <Track ID=\"0\" Name=\"First\" SceneID=\"1\" isMute=\"0\">\
    <ShowFunction ID=\"1\" StartTime=\"1500\" Duration=\"250\" Color=\"#55aa00\" Locked=\"1\"/>\
    <ShowFunction ID=\"2\" StartTime=\"20\"/></Track>";

fn read(file: &str) -> Import {
    read_project(file, &Library::default()).unwrap()
}

fn timeline(show: &Show) -> &Timeline {
    let FunctionKind::Timeline(timeline) = &show.functions[&SHOW].kind else {
        panic!("not a timeline");
    };
    timeline
}

fn edit(show: &Show, change: impl FnOnce(&mut Timeline)) -> Show {
    let mut function = show.functions[&SHOW].clone();
    let FunctionKind::Timeline(timeline) = &mut function.kind else { panic!("not a timeline") };
    change(timeline);
    let mut history = History::new(show.clone());
    history.apply("Test", "Edit", vec![Command::PutFunction(SHOW, function)]).unwrap();
    history.show().clone()
}

#[test]
fn reads_a_timeline() {
    let import = read(&project(TRACKS));
    let first = Track {
        name: "First".into(),
        is_muted: false,
        scene: Some(FunctionId(1)),
        items: vec![
            TimelineItem {
                function: FunctionId(1),
                start: 1500,
                duration: Some(250),
                colour: Some(0x55aa00),
                is_locked: true,
            },
            TimelineItem {
                function: FunctionId(2),
                start: 20,
                duration: None,
                colour: None,
                is_locked: false,
            },
        ],
    };
    let second = Track { name: "Second".into(), is_muted: true, ..Track::default() };
    let beat = Anchor {
        at_ms: 0,
        bpm: Bpm::whole(97).unwrap(),
        beats_per_bar: NonZeroU8::new(3).unwrap(),
    };
    let tempo = TempoMap { first: beat, later: Vec::new() };
    assert_eq!(
        *timeline(&import.show),
        Timeline { tracks: vec![first, second], is_in_bars: true, tempo, ..Timeline::default() }
    );
    let FunctionKind::Audio(audio) = &import.show.functions[&FunctionId(2)].kind else {
        panic!("not audio");
    };
    let song = Audio { file: "song.flac".into(), device: "hw:1".into(), volume: 35, loops: true };
    assert_eq!(*audio, song);
}

#[test]
fn strange_values_do_no_harm() {
    let import = read(&project(
        "<TimeDivision Type=\"Unknown\" BPM=\"0\"/><Track><ShowFunction/>\
         <ShowFunction ID=\"3\" StartTime=\"0\" Duration=\"9\"/>\
         <ShowFunction ID=\"99\" StartTime=\"-5\" Duration=\"x\"/></Track>",
    ));
    let timeline = timeline(&import.show);
    assert_eq!((timeline.is_in_bars, timeline.tempo.clone()), (false, TempoMap::default()));
    let mut playback = Playback::default();
    playback.set_plan(std::sync::Arc::new(Plan::new(&import.show)));
    playback.act(LiveAction::Start(SHOW));
    playback.tick(std::time::Duration::from_millis(20));
}

#[test]
fn an_edited_timeline_is_the_same_in_the_file() {
    let import = read(&project(TRACKS));
    let show = edit(&import.show, |timeline| {
        timeline.tracks.swap(0, 1);
        timeline.tracks[1].items[1].start = 3000;
        timeline.tracks[0].is_muted = false;
        timeline.is_in_bars = false;
    });
    let file = import.original.write(&show);
    // A show in seconds has no bars in QLC+.
    let companion = import.original.companion(&show);
    let back = read_project_with(&file, &Library::default(), &companion).unwrap();
    assert_eq!(back.show, show);
    let bars = edit(&show, |timeline| timeline.is_in_bars = true);
    assert_eq!(read(&import.original.write(&bars)).show, bars);
}

#[test]
fn notes_stay_with_the_file_of_qlc4() {
    let import = read(&project(TRACKS));
    assert!(import.original.companion(&import.show).is_empty());
    let show = edit(&import.show, |timeline| {
        let note = |text: &str, length, colour| Note { text: text.into(), length, colour };
        timeline.notes = vec![
            NoteTrack {
                sound: Some("song.flac".into()),
                notes: [(0, note("Verse 1", 0, None)), (30_000, note("Chorus", 9000, Some(0xff)))]
                    .into(),
                ..NoteTrack::default()
            },
            NoteTrack { name: "Lights".into(), ..NoteTrack::default() },
        ];
    });
    let file = import.original.write(&show);
    assert_eq!(read(&file).show, show);
    // As QLC+ leaves it when it saves.
    let file = file.split_inclusive("</Workspace>").next().unwrap();
    assert_eq!(read(file).show, import.show, "QLC+ sees what it saw before");
    let companion = Companion::read(&import.original.companion(&show).write()).unwrap();
    let back = read_project_with(file, &Library::default(), &companion).unwrap();
    assert_eq!((back.show, back.skipped), (show, Vec::new()));
    // Another function has the number by now.
    let other = file.replace("Name=\"Evening\"", "Name=\"Other\"");
    let back = read_project_with(&other, &Library::default(), &companion).unwrap();
    assert!(timeline(&back.show).notes.is_empty());
    let what = "notes of Evening".to_owned();
    assert_eq!(companion.unknown_to_qlc(false), [what.as_str()]);
    assert_eq!(back.skipped, [Skipped::ChangedInQlc { what }]);
}

#[test]
fn notes_stay_with_their_sound_in_another_folder() {
    let mut import = read(&project(TRACKS));
    let show = edit(&import.show, |timeline| {
        let sound = Some("song.flac".into());
        timeline.notes = vec![NoteTrack { sound, ..NoteTrack::default() }];
    });
    import.original.leave(Path::new("/shows/old"));
    let back = read(&import.original.write(&show)).show;
    let FunctionKind::Audio(audio) = &back.functions[&FunctionId(2)].kind else { panic!() };
    assert_eq!(audio.file, "/shows/old/song.flac");
    assert_eq!(timeline(&back).notes[0].sound.as_ref(), Some(&audio.file));
}

/// Version 11 had one track, and each text lasted until the next one.
#[test]
fn notes_of_an_older_version_come_back() {
    let file = r#"{"version": 11, "notes": [
        {"function": 3, "name": "Evening", "notes": {"0": "Verse", "9000": "Chorus"}}
    ]}"#;
    let companion = Companion::read(file).unwrap();
    let back = read_project_with(&project(TRACKS), &Library::default(), &companion).unwrap();
    let note = |text: &str| Note { text: text.into(), ..Note::default() };
    let notes = [(0, note("Verse")), (9000, note("Chorus"))].into();
    assert_eq!(timeline(&back.show).notes, [NoteTrack { notes, ..NoteTrack::default() }]);
}

#[test]
fn steps_keep_their_colours_unless_qlc_changed_how_many_there_are() {
    let sequence = |name: &str, steps: &str| {
        format!(
            "<Workspace><Engine><Function ID=\"1\" Type=\"Scene\" Name=\"Red\"/>\
             <Function ID=\"3\" Type=\"Sequence\" Name=\"{name}\" BoundScene=\"1\">{steps}</Function>\
             </Engine></Workspace>"
        )
    };
    let step = "<Step Number=\"0\" FadeIn=\"0\" Hold=\"500\" FadeOut=\"0\" Values=\"0\"/>";
    let import = read(&sequence("Beat", &step.repeat(2)));
    let mut function = import.show.functions[&SHOW].clone();
    let FunctionKind::Sequence(steps) = &mut function.kind else { panic!("not a sequence") };
    steps.steps[1].colour = Some(0xff_9000);
    let mut show = import.show.clone();
    show.functions.insert(SHOW, function);
    let file = import.original.write(&show);
    assert_eq!(read(&file).show, show);

    // As QLC+ leaves it when it saves.
    let file = file.split_inclusive("</Workspace>").next().unwrap();
    assert_eq!(read(file).show, import.show, "QLC+ sees what it saw before");
    let companion = import.original.companion(&show);
    let with = |file: &str| read_project_with(file, &Library::default(), &companion).unwrap();
    assert_eq!((with(file).show, with(file).skipped), (show, Vec::new()));
    let what = "colours of the steps of Beat".to_owned();
    assert_eq!(companion.unknown_to_qlc(false), [what.as_str()]);
    let changed = [sequence("Beat", &step.repeat(3)), sequence("Other", &step.repeat(2))];
    for file in changed {
        let back = with(&file);
        assert_eq!(back.show, read(&file).show);
        assert!(back.skipped.contains(&Skipped::ChangedInQlc { what: what.clone() }), "{file}");
    }
    let without = file.replace("ID=\"3\"", "ID=\"4\"");
    assert!(with(&without).skipped.is_empty(), "it was deleted");
}

fn tempo() -> TempoMap {
    let anchor = |at_ms, thousandths, beats| Anchor {
        at_ms,
        bpm: Bpm::from_thousandths(thousandths).unwrap(),
        beats_per_bar: NonZeroU8::new(beats).unwrap(),
    };
    TempoMap { first: anchor(180, 127_960, 4), later: vec![anchor(60_000, 64_000, 7)] }
}

/// The project with such a tempo as QLC+ sees it, and what is beside it.
fn saved_with_tempo() -> (Show, String, Companion) {
    let import = read(&project(TRACKS));
    let show = edit(&import.show, |timeline| timeline.tempo = tempo());
    let file = import.original.write(&show);
    // As QLC+ leaves it when it saves.
    let file = file.split_inclusive("</Workspace>").next().unwrap().to_owned();
    let companion = import.original.companion(&show);
    (show, file, companion)
}

#[test]
fn a_tempo_that_qlc_cannot_save_comes_back() {
    let (show, file, companion) = saved_with_tempo();
    assert!(file.contains(r#"Type="BPM_4_4" BPM="128""#), "{file}");
    let back = read_project_with(&file, &Library::default(), &companion).unwrap();
    assert_eq!(back.show, show);
    assert_eq!(back.original.companion(&back.show), companion);
    assert_ne!(timeline(&read(&file).show).tempo, tempo(), "it is only in the companion");
}

#[test]
fn a_tempo_changed_in_qlc_wins() {
    let (_, file, companion) = saved_with_tempo();
    let lost = Skipped::ChangedInQlc { what: "exact tempo of Evening".into() };
    let other_function = file.replace("Evening", "Morning");
    for file in [
        file.replace("BPM=\"128\"", "BPM=\"90\""),
        file.replace("BPM_4_4", "BPM_3_4"),
        other_function,
    ] {
        let back = read_project_with(&file, &Library::default(), &companion).unwrap();
        assert_eq!(timeline(&back.show).tempo, timeline(&read(&file).show).tempo);
        assert_eq!(back.skipped, std::slice::from_ref(&lost));
    }
    // The number belongs to another kind of function now.
    let scene = project("").replace("Type=\"Show\"", "Type=\"Scene\"");
    let back = read_project_with(&scene, &Library::default(), &companion).unwrap();
    assert!(back.skipped.contains(&lost), "{:?}", back.skipped);
    let without = project("").replace("ID=\"3\"", "ID=\"4\"");
    let back = read_project_with(&without, &Library::default(), &companion).unwrap();
    assert!(!back.skipped.contains(&lost), "it was deleted");
}

#[test]
fn the_beat_of_the_show_comes_back() {
    let import = read(&project(""));
    let set = |thousandths, source| {
        let mut show = import.show.clone();
        show.beats = Beats { source, bpm: Bpm::from_thousandths(thousandths).unwrap() };
        let companion = import.original.companion(&show);
        (show.beats, import.original.write(&show), companion)
    };
    for (beats, file, companion) in
        [set(99_500, BeatSource::Internal), set(140_000, BeatSource::Off)]
    {
        let back = read_project_with(&file, &Library::default(), &companion).unwrap();
        assert_eq!(back.show.beats, beats);
    }
    let (_, file, _) = set(80_000, BeatSource::Internal);
    let (_, _, companion) = set(99_500, BeatSource::Internal);
    let back = read_project_with(&file, &Library::default(), &companion).unwrap();
    assert_eq!(back.show.beats.bpm, Bpm::whole(80).unwrap(), "changed in QLC+");
    let what = "exact tempo of the show".to_owned();
    assert!(back.skipped.contains(&Skipped::ChangedInQlc { what: what.clone() }));
    assert_eq!(companion.unknown_to_qlc(false), [what]);
}

#[test]
fn reads_the_tracks_of_old_files() {
    let import = read(&project(
        "<Track ID=\"0\"><Functions>1, 2,</Functions><New/></Track><Track ID=\"1\" Name=\"B\"/><Other/>",
    ));
    let items = &timeline(&import.show).tracks[0].items;
    let found: Vec<_> = items.iter().map(|i| (i.function.0, i.start, i.duration)).collect();
    assert_eq!(found, [(1, 0, None), (2, 0, None)]);
    let skipped: Vec<_> = import.skipped.iter().map(ToString::to_string).collect();
    for part in ["Function/Show/Track/New", "Function/Show/Other"] {
        assert!(skipped.iter().any(|line| line.contains(part)), "{part} in {skipped:?}");
    }
    let show = edit(&import.show, |timeline| timeline.tracks[1].name = "New".into());
    assert_eq!(read(&import.original.write(&show)).show, show);
}

/// QLC+ writes how long every item is, and changes that together with a chaser or a sound.
#[test]
fn items_follow_the_length_of_their_function() {
    let steps = "<Function ID=\"5\" Type=\"Chaser\" Name=\"Steps\">\
        <Speed FadeIn=\"0\" FadeOut=\"0\" Duration=\"500\"/><SpeedModes Duration=\"Common\"/>\
        <Step Number=\"0\">1</Step><Step Number=\"1\">1</Step></Function></Engine>";
    let track = "<Track ID=\"0\" Name=\"A\">\
        <ShowFunction ID=\"5\" StartTime=\"0\" Duration=\"1000\"/>\
        <ShowFunction ID=\"5\" StartTime=\"2000\" Duration=\"700\"/>\
        <ShowFunction ID=\"1\" StartTime=\"3000\" Duration=\"0\"/></Track>";
    let import = read(&project(track).replace("</Engine>", steps));
    let durations = |show: &Show| -> Vec<_> {
        timeline(show).tracks[0].items.iter().map(|item| item.duration).collect()
    };
    assert_eq!(durations(&import.show), [None, Some(700), None]);

    let chaser = FunctionId(5);
    let mut slower = import.show.functions[&chaser].clone();
    slower.speed.duration = 800;
    let mut history = History::new(import.show);
    history.apply("Test", "Edit", vec![Command::PutFunction(chaser, slower)]).unwrap();
    let file = import.original.write(history.show());
    for duration in ["Duration=\"1600\"", "Duration=\"700\""] {
        assert!(file.contains(duration), "{file}");
    }
    assert_eq!(read(&file).show, *history.show());
    // One that says what it has anyway is no difference after saving.
    let same = edit(history.show(), |timeline| timeline.tracks[0].items[0].duration = Some(1600));
    let none = Companion::default();
    let back = import.original.read_back(&same, &file, &Library::default(), &none).unwrap();
    assert_eq!(back.changed, [""; 0]);
}
