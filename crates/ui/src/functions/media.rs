//! The editor of a sound or a video: its file, what is known about it, and how it plays.

mod modern;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::Select;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use qlcrs_api::lines::SOUND;
use qlcrs_api::{Answer, Request};
use qlcrs_core::{
    Audio, Function, FunctionId, FunctionKind, Role, SoundInfo, Video, VideoInfo, is_address,
};
use qlcrs_language::{count, heard, text, tr, translate};

use super::edits::{bring_notes, change_function, changed};
use super::form::{form_of_field, group, label, problems_of, text_field};
use super::inspector::watch_room;
use super::tester::Tester;
use crate::icons::QlcIcon;
use crate::session::Session;
use crate::settings::on_change;
use crate::shared::choice::{Choice, Choices, choices, show};
use crate::shared::dialog::{ask_when, tell};
use crate::shared::duration;
use crate::shared::file::{for_project, pick_file};
use crate::shared::form::Form;
use crate::shared::form::problem;
use crate::shared::name_field::{NameField, Named};
use crate::shared::number_field::{Chosen, NumberField};
use crate::shared::parts::{divider, test_switch, tool, toolbar};
use crate::shared::typed_field::TypedField;
use crate::shared::wave::Heard;
use crate::theme::colours;

const LABEL: Rems = rems(8.0);
const WIDTH: Rems = rems(40.0);
const DIALOG: Rems = rems(30.0);

#[derive(Clone, Copy, PartialEq)]
pub enum Medium {
    Sound,
    Video,
}

/// What the engine found out about a file.
#[derive(Clone)]
pub enum Found {
    Sound(SoundInfo),
    Video(VideoInfo),
}

impl Found {
    fn duration(&self) -> u32 {
        match self {
            Self::Sound(sound) => sound.duration_ms,
            Self::Video(video) => video.duration_ms,
        }
    }
}

/// The whole path of a file, or the address of a stream.
pub fn place_of(session: &Entity<Session>, source: &str, cx: &App) -> PathBuf {
    let folder = session.read(cx).now().folder.as_deref().filter(|_| !is_address(source));
    folder.map_or_else(|| source.into(), |folder| folder.join(source))
}

/// Looks at a file, or at a stream. The path is the one in the project.
pub fn look(
    session: &Entity<Session>,
    medium: Medium,
    source: &str,
    cx: &mut App,
) -> impl Future<Output = Result<Found, String>> + use<> {
    let place = place_of(session, source, cx);
    let request = match medium {
        Medium::Sound => Request::SoundInfo(place),
        Medium::Video => Request::VideoInfo(place.to_string_lossy().into_owned()),
    };
    let answer = session.update(cx, |session, cx| session.question_from_window(request, cx));
    async move {
        match answer.await? {
            Answer::SoundInfo(sound) => Ok(Found::Sound(sound)),
            Answer::VideoInfo(video) => Ok(Found::Video(video)),
            _ => Err(tr!("The engine gave another answer.").into()),
        }
    }
}

/// The function gets the name of its file, as in QLC+.
pub fn name_of_file(source: &str) -> String {
    let end = |name: &str| name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned();
    let name = match is_address(source) {
        true => end(source.split(['?', '#']).next().unwrap_or(source)),
        false => end(source),
    };
    if name.is_empty() { source.to_owned() } else { name }
}

/// The time a function takes for what was found. Without a length, it goes on until it is stopped.
pub fn duration_of(found: &Result<Found, String>) -> u32 {
    found.as_ref().map_or(0, Found::duration)
}

pub struct MediaEditor {
    session: Entity<Session>,
    id: FunctionId,
    medium: Medium,
    pub name: Entity<NameField>,
    tester: Entity<Tester>,
    /// What `found` is about.
    source: String,
    /// Nothing while the engine still looks.
    found: Option<Result<Found, String>>,
    /// Another file that was chosen, while the engine still looks at it.
    next: Option<String>,
    /// Grows with every file that is chosen. Only the last one counts, whichever is read first.
    choices: Rc<Cell<u32>>,
    /// Of a sound: fade in and fade out.
    fades: [TypedField; 2],
    volume: Entity<NumberField>,
    devices: Entity<Choices<String>>,
    screens: Entity<Choices<u32>>,
    /// What the two lists offer.
    offered_devices: Vec<(String, String)>,
    offered_screens: Vec<(u32, String)>,
    has_inspector: bool,
    /// Beside something else, it has no room for an inspector of its own.
    stands_beside: bool,
    /// How loud the sound is, in the modern look.
    wave: Option<Arc<Heard>>,
    /// Dropping it ends the question about that.
    listening: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MediaEditor {
    pub fn new(
        session: Entity<Session>,
        id: FunctionId,
        medium: Medium,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = match medium {
            Medium::Sound => tr!("Audio name"),
            Medium::Video => tr!("Video name"),
        };
        let name =
            cx.new(|cx| NameField::new(session.clone(), Named::Function(id), title, window, cx));
        let tester = cx.new(|cx| Tester::new(session.clone(), id, cx));
        let fades = [(); 2].map(|()| TypedField::new(cx.new(|cx| InputState::new(window, cx))));
        let volume = cx.new(|cx| {
            NumberField::new("volume", tr!("Volume (%)"), 100, 0..=100, window, cx)
                .aligned_to(LABEL)
        });
        let (devices, device_chosen) =
            choices(Vec::new(), window, cx, |this: &mut Self, device: String, _, cx| {
                this.change_sound(tr!("Change the audio device"), cx, |audio| {
                    audio.device = device
                });
            });
        let (screens, screen_chosen) =
            choices(Vec::new(), window, cx, |this: &mut Self, screen: u32, _, cx| {
                this.change_video(tr!("Change the screen"), cx, |video| video.view.screen = screen);
            });
        let mut subscriptions = vec![
            device_chosen,
            // What is drawn of a sound is one of them.
            on_change(cx, |_, cx| cx.notify()),
            screen_chosen,
            cx.observe_in(&session, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe(&volume, |this, _, &Chosen(volume), cx| {
                this.set_volume(volume, cx);
            }),
            // What was missing may be there when the user comes back from another program.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.look_again(cx);
                }
            }),
        ];
        subscriptions.extend(fades.iter().enumerate().map(|(at, field)| {
            cx.subscribe_in(&field.input, window, move |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.take_fade(at, cx);
                    this.follow(window, cx);
                }
            })
        }));

        subscriptions.extend(watch_room(window, cx, Self::arrange));

        let mut this = Self {
            session,
            id,
            medium,
            name,
            tester,
            source: String::new(),
            found: None,
            next: None,
            choices: Rc::default(),
            fades,
            volume,
            devices,
            screens,
            offered_devices: Vec::new(),
            offered_screens: Vec::new(),
            has_inspector: false,
            stands_beside: false,
            wave: None,
            listening: None,
            _subscriptions: subscriptions,
        };
        this.arrange(window, cx);
        this.follow(window, cx);
        this
    }

    fn function<'a>(&self, cx: &'a App) -> Option<&'a Function> {
        self.session.read(cx).draft(self.id)
    }

    /// Shows what is in the show now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(function) = self.function(cx).cloned() else { return };
        let source = match &function.kind {
            FunctionKind::Audio(audio) => {
                self.volume.update(cx, |field, cx| field.follow(audio.volume.into(), window, cx));
                self.offer_devices(&audio.device, window, cx);
                &audio.file
            }
            FunctionKind::Video(video) => {
                self.offer_screens(video.view.screen, window, cx);
                &video.source
            }
            _ => return,
        };
        for (field, time) in
            self.fades.iter_mut().zip([function.speed.fade_in, function.speed.fade_out])
        {
            field.show(duration::write(time), window, cx);
        }
        if *source != self.source {
            self.source.clone_from(source);
            (self.found, self.wave, self.listening) = Default::default();
            if !source.is_empty() {
                self.look(cx);
            }
        }
    }

    /// What could not be read may have been repaired.
    fn look_again(&self, cx: &mut Context<Self>) {
        if matches!(self.found, Some(Err(_))) {
            self.look(cx);
        }
    }

    fn look(&self, cx: &mut Context<Self>) {
        let source = self.source.clone();
        let found = look(&self.session, self.medium, &source, cx);
        cx.spawn(async move |this, cx| {
            let found = found.await;
            // The editor may be closed by now, or show another file.
            _ = this.update(cx, |this, cx| {
                if this.source == source {
                    this.found = Some(found);
                    this.listen(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn offer_devices(&mut self, now: &str, window: &mut Window, cx: &mut Context<Self>) {
        let known = self.session.read(cx).now().devices.known.get(SOUND);
        let known = known.into_iter().flatten().filter(|it| it.roles.contains_key(&Role::Output));
        let mut names: Vec<_> = known.map(|device| device.name.clone()).collect();
        names.dedup();
        let is_missing = !now.is_empty() && !names.iter().any(|name| name == now);
        let missing = is_missing.then(|| (now.to_owned(), tr!("Missing: {now}", now)));
        let all = [(String::new(), tr!("Default device").to_owned())].into_iter();
        let all = all.chain(names.into_iter().map(|name| (name.clone(), name))).chain(missing);
        let all: Vec<_> = all.collect();
        if self.offered_devices != all {
            let items = choices_of(&all);
            self.devices.update(cx, |field, cx| field.set_items(items, window, cx));
            self.offered_devices = all;
        }
        show(&self.devices, &now.to_owned(), window, cx);
    }

    fn offer_screens(&mut self, now: u32, window: &mut Window, cx: &mut Context<Self>) {
        let there = cx.displays().len() as u32;
        // The one of the video stays in the list while it is unplugged.
        let count = there.max(now.saturating_add(1)).min(MOST_SCREENS);
        let all = (0..count).map(|screen| {
            let now = tr!("Screen {number}", number = screen + 1);
            (screen, if screen < there.max(1) { now } else { tr!("Missing: {now}", now) })
        });
        let all: Vec<_> = all.collect();
        if self.offered_screens != all {
            let items = choices_of(&all);
            self.screens.update(cx, |field, cx| field.set_items(items, window, cx));
            self.offered_screens = all;
        }
        show(&self.screens, &now, window, cx);
    }

    fn change(&self, what: &str, cx: &mut App, set: impl FnOnce(&mut Function)) {
        let label = |name: &str| tr!("{what} of {name}", what, name);
        change_function(&self.session, self.id, cx, label, set);
    }

    fn set_volume(&self, volume: u32, cx: &mut Context<Self>) {
        let volume = u8::try_from(volume).unwrap_or(100);
        self.change_sound(tr!("Change the volume"), cx, |audio| audio.volume = volume);
    }

    fn change_sound(&self, what: &str, cx: &mut Context<Self>, set: impl FnOnce(&mut Audio)) {
        self.change(what, cx, |function| {
            if let FunctionKind::Audio(audio) = &mut function.kind {
                set(audio);
            }
        });
    }

    fn change_video(&self, what: &str, cx: &mut Context<Self>, set: impl FnOnce(&mut Video)) {
        self.change(what, cx, |function| {
            if let FunctionKind::Video(video) = &mut function.kind {
                set(video);
            }
        });
    }

    fn set_loops(&self, loops: bool, cx: &mut App) {
        self.change(tr!("Change the playback mode"), cx, |function| match &mut function.kind {
            FunctionKind::Audio(audio) => audio.loops = loops,
            FunctionKind::Video(video) => video.loops = loops,
            _ => {}
        });
    }

    fn set_full_screen(&self, full_screen: bool, cx: &mut Context<Self>) {
        self.change_video(tr!("Change the output"), cx, |video| {
            video.view.full_screen = full_screen;
        });
    }

    /// What is no time goes away again.
    fn take_fade(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(typed) = self.fades[at].take(cx) else { return };
        let Some(time) = duration::read(&typed) else { return };
        let what = if at == 0 { tr!("Change the fade in") } else { tr!("Change the fade out") };
        self.change(what, cx, |function| match at {
            0 => function.speed.fade_in = time,
            _ => function.speed.fade_out = time,
        });
    }

    pub fn finish_typing(&mut self, cx: &mut Context<Self>) {
        self.take_fade(0, cx);
        self.take_fade(1, cx);
        if let Some(volume) = self.volume.update(cx, |field, cx| field.take_typed(cx)) {
            self.set_volume(volume, cx);
        }
        self.name.update(cx, |name, cx| name.finish(cx));
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = match self.medium {
            Medium::Sound => tr!("Open audio file"),
            Medium::Video => tr!("Open video file"),
        };
        pick_file(title, window, cx, |this: &mut Self, path, window, cx| {
            let source = this.in_project(&path, cx);
            this.take_source(source, window, cx);
        });
    }

    fn in_project(&self, path: &Path, cx: &App) -> String {
        for_project(path, self.session.read(cx).now().folder.as_deref())
    }

    /// Takes another file once it is known how long it plays, also if the editor is closed by then.
    /// A sound that cannot be played is refused.
    fn take_source(&mut self, source: String, window: &mut Window, cx: &mut Context<Self>) {
        let (session, id, medium) = (self.session.clone(), self.id, self.medium);
        let opened = session.read(cx).opened;
        let choices = self.choices.clone();
        let choice = choices.get() + 1;
        choices.set(choice);
        let before = self.function(cx).and_then(source_of).cloned().unwrap_or_default();
        let found = look(&session, medium, &source, cx);
        self.next = Some(source.clone());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            // The window may be closed by now.
            _ = cx.update(|window, cx| {
                if choices.get() != choice {
                    return;
                }
                _ = this.update(cx, |this, cx| {
                    this.next = None;
                    cx.notify();
                });
                // The same number can be another function in another project, and others can have
                // chosen another file.
                let now = session.read(cx);
                let now = now.draft(id).filter(|_| now.opened == opened).and_then(source_of);
                if now != Some(&before) {
                    return;
                }
                if let (Medium::Sound, Err(error)) = (medium, &found) {
                    return tell(unplayable(1), vec![heard(error)], window, cx);
                }
                let what = tr!("Change the file");
                let label = |name: &str| tr!("{what} of {name}", what, name);
                let show = session.read(cx).ahead();
                let Some(old) = show.functions.get(&id) else { return };
                let notes = bring_notes(&show, id, &source);
                let edit = changed(id, old, label, |function| {
                    // A name that the user gave it stays.
                    if before.is_empty() || function.name == name_of_file(&before) {
                        function.name = name_of_file(&source);
                    }
                    function.speed.duration = duration_of(&found);
                    match &mut function.kind {
                        FunctionKind::Audio(audio) => audio.file = source,
                        FunctionKind::Video(video) => video.source = source,
                        _ => {}
                    }
                });
                if let Some((label, command)) = edit {
                    let commands = [command].into_iter().chain(notes).collect();
                    session.update(cx, |session, cx| session.edit(label, commands, cx));
                }
            });
        })
        .detach();
    }

    fn ask_for_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        let now = if is_address(&self.source) { self.source.clone() } else { "http://".into() };
        let field = text_field(now, window, cx);
        let (typed, ready) = (field.clone(), field.clone());
        let form = cx.new(|_| Form::new(form_of_field(tr!("URL"), field)));
        let this = cx.weak_entity();
        let width = DIALOG.to_pixels(window.rem_size());
        let ready = move |cx: &App| is_whole_address(ready.read(cx).value().trim());
        ask_when(
            tr!("Video source URL"),
            form,
            (tr!("OK"), ready),
            width,
            window,
            cx,
            move |window, cx| {
                let address = typed.read(cx).value().trim().to_owned();
                // The editor may be closed by now.
                _ = this.update(cx, |this, cx| this.take_source(address, window, cx));
                true
            },
        );
    }

    fn test(&mut self, runs: bool, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        self.look_again(cx);
        self.tester.update(cx, |tester, cx| if runs { tester.stop(cx) } else { tester.start(cx) });
    }

    fn file(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let source = SharedString::from(self.source.clone());
        let shown = match &self.next {
            Some(next) => tr!("Reading {file}", file = name_of_file(next)).into(),
            None if source.is_empty() => tr!("No file").into(),
            None => source.clone(),
        };
        let name = div().id("media-file").test_support().min_w_0().truncate().child(shown);
        let name = match source.is_empty() {
            true => name,
            false => name.tooltip(move |window, cx| Tooltip::new(source.clone()).build(window, cx)),
        };
        let open = tool("open-media", QlcIcon::Open, tr!("Open file"), true)
            .on_click(cx.listener(|this, _, window, cx| this.choose_file(window, cx)));
        let address = (self.medium == Medium::Video).then(|| {
            tool("open-address", QlcIcon::Global, tr!("Set a URL"), true)
                .on_click(cx.listener(|this, _, window, cx| this.ask_for_address(window, cx)))
        });
        h_flex()
            .gap_2()
            .text_sm()
            .children((!self.has_inspector).then(|| label(tr!("File name"), cx).w(LABEL)))
            .child(div().flex_1().min_w_0().child(name))
            .child(open)
            .children(address)
    }

    fn facts(&self, function: &Function, cx: &App) -> Vec<Div> {
        let none = || tr!("None").to_owned();
        let known = |text: &str| if text.is_empty() { none() } else { text.to_owned() };
        // Nothing while the engine still looks, so that no wrong word flashes up.
        let unread =
            || if self.found.is_some() { tr!("Unknown").to_owned() } else { String::new() };
        let of_sound = |fact: fn(&SoundInfo) -> String| match &self.found {
            Some(Ok(Found::Sound(sound))) => fact(sound),
            _ => unread(),
        };
        let of_video = |fact: fn(&VideoInfo) -> String| match &self.found {
            Some(Ok(Found::Video(video))) => known(&fact(video)),
            _ => unread(),
        };
        // QLC+ 4 does not save how long a video plays, so what was found goes first.
        let duration = match (&self.found, function.speed.duration) {
            (Some(Ok(found)), _) if found.duration() > 0 => duration::write(found.duration()),
            (Some(Ok(_)), _) => none(),
            (_, 0) => unread(),
            (_, time) => duration::write(time),
        };
        let mut facts = vec![(tr!("Duration"), duration)];
        facts.extend(match self.medium {
            Medium::Sound => [
                (tr!("Channels"), of_sound(|sound| sound.channels.to_string())),
                (tr!("Sample rate"), of_sound(|sound| tr!("{rate} Hz", rate = sound.sample_rate))),
                (tr!("Bitrate"), of_sound(|sound| tr!("{bitrate} kb/s", bitrate = sound.bitrate))),
            ],
            Medium::Video => [
                (tr!("Resolution"), of_video(|video| format!("{}x{}", video.width, video.height))),
                (tr!("Video codec"), of_video(|video| video.video_codec.clone())),
                (tr!("Audio codec"), of_video(|video| video.audio_codec.clone())),
            ],
        });
        let line = |(name, fact): (&'static str, String)| {
            let id = SharedString::from(format!("{name}: {fact}"));
            let fact = div().id(id).test_support().child(fact);
            line(name, fact, cx).text_sm()
        };
        facts.into_iter().map(line).collect()
    }

    fn of_sound(&self, cx: &App) -> Div {
        let fades =
            self.fades.iter().zip([("fade-in", tr!("Fade in")), ("fade-out", tr!("Fade out"))]);
        let fades = fades.map(|(field, (id, name))| {
            let field =
                div().id(id).test_support().w_24().child(Input::new(&field.input).aria_label(name));
            line(name, field, cx)
        });
        let devices = Select::new(&self.devices).accessibility_label(tr!("Audio device"));
        let devices = div().id("audio-device").test_support().flex_1().min_w_0().child(devices);
        v_flex().gap_2().children(fades.collect::<Vec<_>>()).child(self.volume.clone()).child(line(
            tr!("Audio device"),
            devices,
            cx,
        ))
    }

    fn of_video(&self, video: &Video, cx: &mut Context<Self>) -> Div {
        let screens = Select::new(&self.screens).accessibility_label(tr!("Output screen"));
        let screens = div().id("video-screen").test_support().w_48().child(screens);
        let output = RadioGroup::vertical("video-output")
            .children(
                [text!("Windowed"), text!("Fullscreen")]
                    .map(|name| Radio::new(name).label(translate(name))),
            )
            .selected_index(Some(usize::from(video.view.full_screen)))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.set_full_screen(*index == 1, cx);
            }));
        v_flex()
            .gap_4()
            .child(line(tr!("Output screen"), screens, cx))
            .child(group(tr!("Video output")).child(output))
    }

    fn mode(&self, loops: bool, cx: &mut Context<Self>) -> Div {
        let mode = RadioGroup::vertical("playback-mode")
            .children(
                [text!("Single shot"), text!("Loop")]
                    .map(|name| Radio::new(name).label(translate(name))),
            )
            .selected_index(Some(usize::from(loops)))
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.set_loops(*index == 1, cx);
            }));
        group(tr!("Playback mode")).child(mode)
    }
}

/// No computer has more, but a broken project can name any number.
const MOST_SCREENS: u32 = 64;

pub fn unplayable(files: usize) -> String {
    tr!(
        "{files} cannot be played",
        files = count!(files, "{count} audio file", "{count} audio files")
    )
}

fn is_whole_address(text: &str) -> bool {
    text.split_once("://").is_some_and(|(kind, place)| {
        !kind.is_empty() && !place.trim_matches('/').is_empty() && !place.contains("://")
    })
}

fn source_of(function: &Function) -> Option<&String> {
    match &function.kind {
        FunctionKind::Audio(audio) => Some(&audio.file),
        FunctionKind::Video(video) => Some(&video.source),
        _ => None,
    }
}

fn choices_of<T: Clone>(all: &[(T, String)]) -> Vec<Choice<T>> {
    let choice =
        |(value, title): &(T, String)| Choice { value: value.clone(), title: title.into() };
    all.iter().map(choice).collect()
}

fn line(name: &'static str, field: impl IntoElement, cx: &App) -> Div {
    h_flex().gap_2().child(label(name, cx).w(LABEL)).child(field)
}

impl Render for MediaEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(function) = self.function(cx).cloned() else { return div() };
        let runs = self.tester.read(cx).is_running(cx);
        let session = self.session.read(cx).now();
        let can_test = !session.live.operating;
        let mut problems = problems_of(&session.devices, self.id);
        // While it plays, the same is told from there.
        if let (true, Some(Err(error))) = (problems.is_empty(), &self.found) {
            problems.push(error.clone());
        }
        let problems: Vec<_> = problems
            .into_iter()
            .map(|text| div().id("problem").test_support().child(problem(text, cx)))
            .map(IntoElement::into_any_element)
            .collect();
        if self.has_inspector {
            let (video, loops) = match &function.kind {
                FunctionKind::Audio(audio) => (None, audio.loops),
                FunctionKind::Video(video) => (Some(video), video.loops),
                _ => return div(),
            };
            return self.modern(&function, problems, loops, video, cx);
        }
        let (settings, loops) = match &function.kind {
            FunctionKind::Audio(audio) => (self.of_sound(cx), audio.loops),
            FunctionKind::Video(video) => (self.of_video(video, cx), video.loops),
            _ => return div(),
        };
        let edge = colours(cx).line;
        v_flex()
            .size_full()
            .child(
                toolbar(cx)
                    .child(
                        test_switch(can_test, runs, cx)
                            .on_click(cx.listener(move |this, _, _, cx| this.test(runs, cx))),
                    )
                    .child(divider(cx))
                    .child(self.name.clone()),
            )
            .children(problems)
            .child(
                div().id("media").flex_1().min_h_0().overflow_y_scroll().child(
                    v_flex()
                        .max_w(WIDTH)
                        .p_3()
                        .gap_4()
                        .child(
                            v_flex()
                                .gap_2()
                                .child(self.file(cx))
                                .children(self.facts(&function, cx)),
                        )
                        .child(div().h(px(1.0)).bg(edge))
                        .child(settings)
                        .child(self.mode(loops, cx)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{is_whole_address, name_of_file};

    #[test]
    fn an_address_has_a_kind_and_a_place() {
        for whole in ["http://example.org/a.mp4", "rtsp://127.0.0.1/live?to=a/b"] {
            assert!(is_whole_address(whole), "{whole}");
        }
        for broken in ["", "clip.mp4", "http://", "file:///", "http://rtsp://127.0.0.1/live"] {
            assert!(!is_whole_address(broken), "{broken}");
        }
    }

    #[test]
    fn a_function_is_named_after_its_file() {
        assert_eq!(name_of_file("music/Intro 1.mp3"), "Intro 1.mp3");
        assert_eq!(name_of_file("C:\\Music\\a.wav"), "a.wav");
        assert_eq!(name_of_file("https://example.org/live/a.mp4?key=1/2"), "a.mp4");
        // Without a name of a file, the address is better than nothing.
        assert_eq!(name_of_file("rtsp://example.org/"), "rtsp://example.org/");
    }
}
