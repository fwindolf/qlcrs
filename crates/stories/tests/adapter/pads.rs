//! The MIDI adapter on a computer where each controller is a file beside this program, for as long as it is there.
//! A test appends what the controller sends, one message per line, as numbers. What the controller gets is in a file
//! beside it, in the same way. How much of it was heard is there, too, because a slow computer can make the engine
//! restart this.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use qlcrs_device::serve;
use qlcrs_midi::Midi;
use qlcrs_midi::ports::{Device, Listener, Ports};

struct Files(PathBuf);

fn listen(file: &Path, listener: &mut Listener) {
    let Ok(text) = fs::read_to_string(file) else { return };
    let counter = file.with_extension("heard");
    let heard = fs::read_to_string(&counter).map_or(0, |count| count.parse().unwrap_or(0));
    // The last line can still be on its way.
    for (number, line) in (1..).zip(text.split_inclusive('\n')).skip(heard) {
        let Some(line) = line.strip_suffix('\n') else { break };
        let message: Vec<u8> = line.split(' ').map(|byte| byte.parse().unwrap()).collect();
        listener(&message);
        let _ = fs::write(&counter, number.to_string());
    }
}

impl Ports for Files {
    /// It listens for as long as this is there.
    type Input = Arc<()>;
    type Output = PathBuf;

    fn inputs(&self) -> Vec<Device> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|file| file.path());
        let pads = files.filter(|file| file.extension().is_some_and(|kind| kind == "pad"));
        let names = pads.filter_map(|file| Some(file.file_stem()?.to_str()?.to_owned()));
        let mut devices: Vec<_> = names.map(|name| Device { id: name.clone(), name }).collect();
        devices.sort_by(|one, other| one.id.cmp(&other.id));
        devices
    }

    fn outputs(&self) -> Vec<Device> {
        self.inputs()
    }

    fn open_input(&self, id: &str, mut listener: Listener) -> Result<Arc<()>, String> {
        let file = self.0.join(id).with_extension("pad");
        let open = Arc::new(());
        let is_open = Arc::downgrade(&open);
        thread::spawn(move || {
            while is_open.strong_count() > 0 {
                listen(&file, &mut listener);
                thread::sleep(Duration::from_millis(5));
            }
        });
        Ok(open)
    }

    fn open_output(&self, id: &str) -> Result<PathBuf, String> {
        Ok(self.0.join(id).with_extension("got"))
    }

    fn send(file: &mut PathBuf, message: &[u8]) -> Result<(), String> {
        let line: Vec<_> = message.iter().map(u8::to_string).collect();
        let mut file = OpenOptions::new().create(true).append(true).open(file).unwrap();
        file.write_all(format!("{}\n", line.join(" ")).as_bytes())
            .map_err(|error| error.to_string())
    }
}

fn main() {
    let program = std::env::current_exe().unwrap();
    serve(Midi::new(Files(program.parent().unwrap().into())));
}
