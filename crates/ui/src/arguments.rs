//! The command line. It has the options of QLC+ 4, so its shortcuts work with QLCrs, too.

use std::ffi::OsString;
use std::path::{Path, PathBuf, absolute};

use gpui_kit::{Bounds, Pixels, bounds, point, px, size};

use qlcrs_language::{Language, tr};

use crate::launch::{Launch, WebPage, has_fixtures, installed_resources, open_log};
use crate::session::Operate;

pub const USAGE: &str = "\
usage: qlcrs [options] [<project.qxw>]

  -o, --open <project.qxw>     open this project
  -p, --operate                start in operate mode
  -f, --fullscreen             fill the whole screen
  -k, --kiosk                  only show the virtual console, which cannot be edited
  -c, --closebutton <x,y,w,h>  with --kiosk: a button that closes the program
  -n, --nogui                  play without a window, until Ctrl+C
  -w, --web                    let browsers operate the show
  -wp, --web-port <port>       the port for browsers instead of 9999
  -wa, --web-auth              like --web, but browsers have to log in
  -a, --web-auth-file <file>   where the users of the web page are kept
  -l, --locale <language>      speak another language than the computer, such as de
  -g, --log                    write messages of the engine to QLCrs.log in your home folder
  -v, --version                show the version
  -h, --help                   show this text
      --resources <folder>     where QLC+ is installed
      --socket <name>          join or start the engine with this name";

#[derive(Debug)]
pub struct Options {
    pub launch: Launch,
    pub project: Option<PathBuf>,
    pub operate: Operate,
    pub is_full_screen: bool,
    pub close_button: Option<Bounds<Pixels>>,
    pub without_window: bool,
    pub web: Option<WebPage>,
    pub language: Option<Language>,
    /// What the user has to know about the options, in the window.
    pub notice: Option<String>,
}

impl Options {
    fn tell(&mut self, text: String) {
        match &mut self.notice {
            Some(notice) => *notice += &format!(" {text}"),
            None => self.notice = Some(text),
        }
    }

    /// The show goes on without a log that cannot be written.
    pub fn check_log(&mut self) {
        if let Some(log) = self.launch.log.take() {
            match open_log(&log) {
                Ok(_) => self.launch.log = Some(log),
                Err(error) => {
                    self.tell(tr!("{file} is not written: {error}.", file = log.display(), error))
                }
            }
        }
    }
}

/// Why there is no window.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// The user only wanted to read this.
    Told(String),
    Failed(String),
}

fn wrong(text: impl std::fmt::Display) -> Ended {
    Ended::Failed(format!("{text}\n\n{USAGE}"))
}

pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Options, Ended> {
    let mut arguments = arguments.into_iter().peekable();
    let mut options = Options {
        launch: Launch {
            socket: qlcrs_api::DEFAULT_SOCKET.into(),
            resources: None,
            log: None,
            only_joins: false,
        },
        project: None,
        operate: Operate::AsItIs,
        is_full_screen: false,
        close_button: None,
        without_window: false,
        web: None,
        language: None,
        notice: None,
    };
    let (mut is_web, mut page) = (false, WebPage::default());
    // The engine may run in another folder.
    let path = |path: &Path| absolute(path).map_err(|error| Ended::Failed(error.to_string()));
    while let Some(argument) = arguments.next() {
        let text = argument.to_string_lossy().into_owned();
        let mut value = || arguments.next().ok_or_else(|| wrong(format!("{text} needs a value.")));
        let project = match text.as_str() {
            "-o" | "--open" => value()?,
            "-p" | "--operate" => {
                // A kiosk does it anyway.
                if options.operate == Operate::AsItIs {
                    options.operate = Operate::AtStart;
                }
                continue;
            }
            "-k" | "--kiosk" => {
                options.operate = Operate::Always;
                continue;
            }
            "-c" | "--closebutton" => {
                let place = value()?.to_string_lossy().into_owned();
                let place = rectangle(&place);
                let expected = || wrong("--closebutton needs four numbers, such as 10,10,80,40.");
                options.close_button = Some(place.ok_or_else(expected)?);
                continue;
            }
            "-f" | "--fullscreen" => {
                options.is_full_screen = true;
                // The two ways of QLC+ to do it.
                arguments.next_if(|method| method == "normal" || method == "resize");
                continue;
            }
            "-g" | "--log" => {
                let home = std::env::home_dir();
                let home = home.ok_or_else(|| wrong("There is no home folder for --log."))?;
                options.launch.log = Some(home.join("QLCrs.log"));
                continue;
            }
            "-v" | "--version" => {
                return Err(Ended::Told(format!("QLCrs {}", env!("CARGO_PKG_VERSION"))));
            }
            "-h" | "--help" => return Err(Ended::Told(USAGE.into())),
            "--socket" => {
                let name = value()?.into_string();
                options.launch.socket = name.map_err(|_| wrong("This is no name of an engine."))?;
                continue;
            }
            "--resources" => {
                let folder = PathBuf::from(value()?);
                if !has_fixtures(&folder) {
                    let text = format!("{} has no folder with fixtures", folder.display());
                    return Err(Ended::Failed(text));
                }
                options.launch.resources = Some(path(&folder)?);
                continue;
            }
            "-n" | "--nogui" => {
                options.without_window = true;
                continue;
            }
            "-w" | "--web" => {
                is_web = true;
                continue;
            }
            "-wa" | "--web-auth" => {
                (is_web, page.has_users) = (true, true);
                continue;
            }
            "-wp" | "--web-port" => {
                let port = value()?.to_str().and_then(|port| port.parse().ok());
                let port = port.filter(|port| *port > 0);
                page.port =
                    Some(port.ok_or_else(|| wrong("--web-port needs a port, such as 9999."))?);
                continue;
            }
            "-a" | "--web-auth-file" => {
                page.users = Some(path(Path::new(&value()?))?);
                continue;
            }
            // For screens that QLCrs fills anyway, and the 3D view, which it does not have.
            "-m" | "--nowm" | "-r" | "--overscan" | "-3" | "--no3d" => continue,
            // A shortcut of QLC+ still has to bring up the show.
            "-9" | "--openlast" | "-s" | "--server" | "-sa" | "--server-allow-all" => {
                options.tell(tr!("QLCrs has no {text} yet.", text));
                continue;
            }
            "-l" | "--locale" => {
                let locale = value()?.to_string_lossy().into_owned();
                options.language = Language::of_locale(&locale);
                if options.language.is_none() {
                    options.tell(tr!("QLCrs does not speak {locale}.", locale));
                }
                continue;
            }
            "-platform" => {
                value()?;
                options.tell(tr!("QLCrs has no {text} yet.", text));
                continue;
            }
            "-d" | "--debug" => {
                // The level of QLC+ 4. The log of QLCrs always has everything.
                arguments
                    .next_if(|level| level.to_str().is_some_and(|it| it.parse::<u8>().is_ok()));
                continue;
            }
            _ if text.starts_with('-') => return Err(wrong(format!("QLCrs has no {text}."))),
            _ => argument,
        };
        if options.project.is_some() {
            return Err(wrong("QLCrs opens one project at a time."));
        }
        options.project = Some(path(Path::new(&project))?);
    }
    if options.close_button.is_some() && options.operate != Operate::Always {
        return Err(wrong("--closebutton only works with --kiosk."));
    }
    if !is_web && (page.port.is_some() || page.users.is_some()) {
        return Err(wrong("--web-port and --web-auth-file only work with --web or --web-auth."));
    }
    // A file of users that nobody is asked for would be a false sense of safety.
    page.has_users |= page.users.is_some();
    options.web = is_web.then_some(page);
    if options.without_window && (options.operate == Operate::Always || options.is_full_screen) {
        return Err(wrong(
            "--kiosk and --fullscreen need a window, so they do not work with --nogui.",
        ));
    }
    options.launch.resources = options.launch.resources.or_else(installed_resources);
    Ok(options)
}

fn rectangle(text: &str) -> Option<Bounds<Pixels>> {
    let numbers = text.split(',').map(|number| number.trim().parse::<u16>().ok());
    let numbers = numbers.collect::<Option<Vec<_>>>()?;
    let [x, y, width, height] = numbers[..] else { return None };
    let pixels = |number: u16| px(number.into());
    let size = size(pixels(width), pixels(height));
    (width > 0 && height > 0).then(|| bounds(point(pixels(x), pixels(y)), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Options, Ended> {
        parse(line.split_whitespace().map(Into::into))
    }

    fn fails(line: &str) -> String {
        match read(line) {
            Err(Ended::Failed(text)) => text,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn knows_the_options_of_qlc() {
        let options = read("-k -p -f resize -c 10,20,80,40 -o show.qxw").unwrap();
        assert_eq!(options.operate, Operate::Always, "a kiosk stays one");
        assert!(options.is_full_screen);
        let button = bounds(point(px(10.0), px(20.0)), size(px(80.0), px(40.0)));
        assert_eq!(options.close_button, Some(button));
        assert_eq!(options.project, Some(absolute("show.qxw").unwrap()));

        let options = read("--operate --fullscreen show.qxw --log").unwrap();
        assert_eq!(options.operate, Operate::AtStart);
        assert!(options.is_full_screen);
        assert_eq!(options.project, Some(absolute("show.qxw").unwrap()));
        assert!(options.launch.log.unwrap().ends_with("QLCrs.log"));

        let options = read("").unwrap();
        assert_eq!((options.operate, options.is_full_screen), (Operate::AsItIs, false));
        assert_eq!((options.project, options.launch.log), (None, None));
    }

    #[test]
    fn the_web_page_has_the_options_of_qlc() {
        let options = read("-n -p -w -wp 8080 show.qxw").unwrap();
        assert!(options.without_window);
        let page = WebPage { port: Some(8080), ..WebPage::default() };
        assert_eq!(options.web, Some(page));
        assert!(read("--web-auth").unwrap().web.unwrap().has_users);
        let page = read("--web --web-auth-file users").unwrap().web.unwrap();
        assert_eq!((page.users, page.has_users), (Some(absolute("users").unwrap()), true));
        assert_eq!(read("").unwrap().web, None);
        assert!(fails("--web-port 8080").contains("only work with --web"));
        assert!(fails("--web --web-port much").contains("needs a port"));
        assert!(fails("--nogui --kiosk").contains("need a window"));
    }

    #[test]
    fn a_shortcut_of_qlc_starts_with_what_there_is() {
        let options = read("--nowm --overscan --server -l de -d 1 -o show.qxw").unwrap();
        assert_eq!(options.project, Some(absolute("show.qxw").unwrap()));
        assert_eq!(options.notice.as_deref(), Some("QLCrs has no --server yet."));
        assert_eq!(options.language.map(|language| language.code), Some("de"));
        // QLC+ stays English then.
        let options = read("--locale xx_XX").unwrap();
        assert_eq!(options.notice.as_deref(), Some("QLCrs does not speak xx_XX."));
        assert_eq!(options.language, None);
        assert_eq!(read("--nowm --overscan").unwrap().notice, None);
    }

    #[test]
    fn starts_without_a_log_that_cannot_be_written() {
        let mut options = read("").unwrap();
        let log = std::env::temp_dir().join(format!("qlcrs-log-{}", std::process::id()));
        options.launch.log = Some(log.clone());
        options.check_log();
        std::fs::remove_file(log).unwrap();
        assert!(options.launch.log.is_some() && options.notice.is_none());

        // A folder is in its place.
        options.launch.log = Some(std::env::temp_dir());
        options.check_log();
        assert_eq!(options.launch.log, None);
        assert!(options.notice.unwrap().contains("is not written"));
    }

    #[test]
    fn says_what_is_wrong() {
        for (line, reason) in [
            ("--nonsense", "QLCrs has no --nonsense."),
            ("--open", "--open needs a value."),
            ("one.qxw two.qxw", "QLCrs opens one project at a time."),
            ("-c 1,2,3,4", "--closebutton only works with --kiosk."),
            ("-k -c 1,2,3", "--closebutton needs four numbers"),
            ("-k -c 1,2,0,4", "--closebutton needs four numbers"),
            ("-k -c 1,2,-3,4", "--closebutton needs four numbers"),
            ("--resources /nowhere", "has no folder with fixtures"),
        ] {
            assert!(fails(line).contains(reason), "{line}: {}", fails(line));
        }
        assert_eq!(read("--help").unwrap_err(), Ended::Told(USAGE.into()));
        assert!(matches!(read("-v"), Err(Ended::Told(text)) if text.starts_with("QLCrs ")));
    }
}
