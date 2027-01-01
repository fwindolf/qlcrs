//! The page that browsers show, and what it has to know about the show to draw the console.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;

use qlcrs_api::Snapshot;
use qlcrs_core::{
    ButtonAction, ClockKind, FOREVER, FunctionId, FunctionKind, MATRIX_COLOURS, MatrixPart,
    MatrixSetting, PatternRef, Primary, QtFont, Show, SideFader, Speed, SpeedSource, Style, Tempo,
    Timing, Widget, WidgetId, WidgetKind, WidgetState, duration,
};
use qlcrs_language::{ENGLISH, Language, SAID};
use serde_json::{Value, json};

use crate::told;
use crate::users::Level;

const HTML: &str = "text/html; charset=utf-8";

/// The content type and the content of a file of the page.
pub fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        // QLC+ has a page for each of them, which people have as bookmarks.
        "/" | "/simpleDesk" | "/keypad" | "/config" => (HTML, include_bytes!("../page/index.html")),
        "/page.css" => ("text/css; charset=utf-8", include_bytes!("../page/page.css")),
        "/page.js" => ("text/javascript; charset=utf-8", include_bytes!("../page/page.js")),
        "/regular.ttf" => (
            "font/ttf",
            include_bytes!("../../../design/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
        ),
        "/semibold.ttf" => (
            "font/ttf",
            include_bytes!("../../../design/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
        ),
        _ => return None,
    })
}

/// What the page says, in the language of the browser, because everybody reads on a device of their own.
pub fn texts(accepted: &str) -> (&'static str, Vec<u8>) {
    let wanted = accepted.split([',', ';']).map(str::trim);
    let language = wanted.filter_map(Language::of_locale).next().unwrap_or(ENGLISH);
    let page = [include_str!("../page/index.html"), include_str!("../page/page.js")];
    let is_needed = |text: &str| SAID.contains(&text) || page.iter().any(|it| it.contains(text));
    let texts = language.texts().into_iter().flatten().filter(|(text, _)| is_needed(text));
    let texts: BTreeMap<_, _> = texts.collect();
    let code = format!(
        "\"use strict\";\nconst LANGUAGE = {};\nconst SAID = {};\nconst TEXTS = {};\n",
        json!(language.code),
        json!(SAID),
        json!(texts),
    );
    ("text/javascript; charset=utf-8", code.into())
}

/// What tells the kind of a picture.
const LONGEST_MARK: u64 = 12;
const LARGEST_PICTURE: u64 = 64 * 1024 * 1024;

/// A picture of a widget. Only what is a picture leaves the computer, because a project can name any file.
pub fn picture(folder: Option<&Path>, show: &Show, path: &str) -> Option<(&'static str, Vec<u8>)> {
    let (part, id) = path.strip_prefix('/')?.split_once('/')?;
    let widget = show.console.get(&WidgetId(id.parse().ok()?))?;
    let name = match (part, &widget.kind) {
        ("picture", _) => widget.style.picture.as_ref()?,
        ("icon", WidgetKind::Button(button)) => button.icon.as_ref()?,
        _ => return None,
    };
    let path = folder.unwrap_or(Path::new("")).join(name);
    // Reading a device may never end.
    if !fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut content = Vec::new();
    file.by_ref().take(LONGEST_MARK).read_to_end(&mut content).ok()?;
    let kind = match content.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'B', b'M', ..] => "image/bmp",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    };
    file.take(LARGEST_PICTURE).read_to_end(&mut content).ok()?;
    Some((kind, content))
}

/// Everything that the page draws. Later changes come in the words of QLC+.
pub fn show(now: &Snapshot, level: Level) -> String {
    let show = &now.show;
    let project = now.project.as_ref().and_then(|path| path.file_stem());
    let universes = show.universe_range().map(|id| show.universe_name(id));
    let widgets: Vec<_> = show.console.iter().map(|(id, widget)| face(now, *id, widget)).collect();
    let master = told::grand_master(show, now.live.grand_master);
    let value = json!({
        "project": project.map(|name| name.to_string_lossy()),
        "number": now.number,
        "mayDesk": level >= Level::Desk,
        "mayEdit": level == Level::Everything,
        "mayOpen": level == Level::Everything,
        "width": show.console_size.width,
        "height": show.console_size.height,
        "universes": universes.collect::<Vec<_>>(),
        "masterHidden": show.grand_master.hidden,
        "masterInverted": show.grand_master.inverted,
        "master": master,
        "patterns": patterns(show),
        "widgets": widgets,
    });
    format!("QLCRS|SHOW|{value}")
}

fn patterns(show: &Show) -> Vec<&str> {
    let fixed = ["Plain Color", "Text", "Image", "Audio Spectrum"];
    fixed.into_iter().chain(show.scripts.keys().map(String::as_str)).collect()
}

fn face(now: &Snapshot, id: WidgetId, widget: &Widget) -> Value {
    let Widget { parent, page, layer, caption, area, style, kind } = widget;
    let Style { background, foreground, picture, font, border: _ } = style;
    let state = now.desk.get(&id);
    // What the page already understands as a change also tells it how the widget is now.
    let mut said = Vec::new();
    if let Some(state) = state {
        told::widget(id, kind, None, state, &mut said);
    }
    json!({
        "id": id.0,
        "parent": parent.map(|parent| parent.0),
        "page": page,
        "layer": layer,
        "caption": caption,
        "area": [area.x, area.y, area.width as i64, area.height as i64],
        "background": background.map(told::colour),
        "foreground": foreground.map(told::colour),
        "picture": picture.is_some(),
        "font": font.as_deref().and_then(css_font),
        "isPage": widget.is_page(),
        "said": said,
        "kind": name(kind),
        "own": own(&now.show, kind, state),
    })
}

fn name(kind: &WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Frame(_) => "frame",
        WidgetKind::Button(_) => "button",
        WidgetKind::Slider(_) => "slider",
        WidgetKind::SpeedDial(_) => "dial",
        WidgetKind::CueList(_) => "cues",
        WidgetKind::XyPad(_) => "pad",
        WidgetKind::Clock(_) => "clock",
        WidgetKind::AudioTriggers(_) => "triggers",
        WidgetKind::Matrix(_) => "matrix",
        WidgetKind::Label => "label",
    }
}

fn own(show: &Show, kind: &WidgetKind, state: Option<&WidgetState>) -> Value {
    match kind {
        WidgetKind::Frame(frame) => {
            let pages = frame.pages.as_ref();
            let names = pages.map(|pages| pages.pages.iter().map(|page| page.name.as_str()));
            let (enabled, open) = match state {
                Some(WidgetState::Frame { enabled, open, .. }) => (*enabled, *open),
                _ => (true, true),
            };
            json!({
                "solo": frame.solo.is_some(),
                "header": frame.show_header,
                "enableButton": frame.show_enable_button,
                "collapsed": frame.collapsed,
                "pages": names.map(Iterator::collect::<Vec<_>>),
                "enabled": enabled,
                "open": open,
            })
        }
        WidgetKind::Button(button) => json!({
            "icon": button.icon.is_some(),
            "flash": matches!(button.action, ButtonAction::Flash { .. }),
        }),
        WidgetKind::Slider(slider) => {
            let (low, high) = slider.range();
            json!({ "low": low, "high": high, "knob": slider.knob, "inverted": slider.inverted })
        }
        WidgetKind::CueList(list) => json!({
            "cues": list.function.map_or_else(Vec::new, |function| cues(show, function)),
            "top": match list.side_fader {
                SideFader::None => None,
                fader => Some(fader.top()),
            },
        }),
        WidgetKind::Clock(clock) => json!({ "runs": clock.kind != ClockKind::TimeOfDay }),
        WidgetKind::Matrix(widget) => {
            let colours = (0..).take(MATRIX_COLOURS.into());
            let colours = colours.filter(|at| widget.parts.contains(&MatrixPart::Colour(*at)));
            let controls = widget.controls.iter().map(|control| match &control.sets {
                MatrixSetting::Colour(_, Some(colour)) => {
                    json!({ "colour": told::colour(*colour) })
                }
                MatrixSetting::Colour(_, None) => json!({ "text": "Reset" }),
                MatrixSetting::Knob(_, part) => json!({ "knob": match part {
                    Primary::Red => "R",
                    Primary::Green => "G",
                    Primary::Blue => "B",
                }}),
                MatrixSetting::Pattern(PatternRef::Text(text), _) => json!({ "text": text.text }),
                MatrixSetting::Pattern(pattern, _) => json!({ "text": told::pattern(pattern) }),
            });
            json!({
                "fader": widget.parts.contains(&MatrixPart::Fader),
                "named": widget.parts.contains(&MatrixPart::Caption),
                "patterns": widget.parts.contains(&MatrixPart::Patterns),
                "colours": colours.collect::<Vec<u8>>(),
                "controls": controls.collect::<Vec<_>>(),
            })
        }
        WidgetKind::SpeedDial(_)
        | WidgetKind::XyPad(_)
        | WidgetKind::AudioTriggers(_)
        | WidgetKind::Label => Value::Null,
    }
}

/// The table of a cue list: name, the three times and the note of each cue.
fn cues(show: &Show, id: FunctionId) -> Vec<Value> {
    let Some(function) = show.functions.get(&id) else { return Vec::new() };
    let row = |timing: &Timing, name: &str, own: Speed, note: &str| {
        let all = function.speed;
        let time = |source, all, own| match source {
            SpeedSource::Function => String::new(),
            SpeedSource::Common => time(all, function.tempo),
            SpeedSource::Step => time(own, function.tempo),
        };
        json!([
            name,
            time(timing.fade_in, all.fade_in, own.fade_in),
            time(timing.fade_out, all.fade_out, own.fade_out),
            time(timing.duration, all.duration, own.duration),
            note,
        ])
    };
    let name = |id| show.functions.get(&id).map_or("", |function| function.name.as_str());
    match &function.kind {
        FunctionKind::Chaser(chaser) => {
            let steps = chaser.steps.iter();
            steps
                .map(|step| row(&chaser.timing, name(step.function), step.speed, &step.note))
                .collect()
        }
        FunctionKind::Sequence(sequence) => {
            let (steps, name) = (sequence.steps.iter(), name(sequence.scene));
            steps.map(|step| row(&sequence.timing, name, step.speed, &step.note)).collect()
        }
        _ => Vec::new(),
    }
}

fn time(time: u32, tempo: Tempo) -> String {
    match tempo {
        Tempo::Beats if time != FOREVER => (f64::from(time) / 1000.0).to_string(),
        _ => duration::write(time),
    }
}

/// A font in the notation of Qt as style, weight, size and name.
fn css_font(font: &str) -> Option<String> {
    let font = QtFont::read(font)?;
    let family: String =
        font.family.chars().filter(|letter| !"\"\\;{}<>".contains(*letter)).collect();
    let style = if font.italic { "italic" } else { "normal" };
    Some(format!("{style} {} {}px \"{family}\", sans-serif", font.weight, font.size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_of_qt_become_fonts_of_the_page() {
        for (font, css) in [
            ("Arial,12,-1,5,75,1,0,0,0,0", Some("italic 700 16px \"Arial\", sans-serif")),
            ("No\"to,-1,20,5,50,0,0,0,0,0", Some("normal 400 20px \"Noto\", sans-serif")),
            ("Arial", None),
        ] {
            assert_eq!(css_font(font).as_deref(), css);
        }
    }

    #[test]
    fn times_are_readable() {
        assert_eq!(time(62_500, Tempo::Time), "1m02s500ms");
        assert_eq!(time(1500, Tempo::Beats), "1.5");
        assert_eq!(time(FOREVER, Tempo::Time), "∞");
    }
}
