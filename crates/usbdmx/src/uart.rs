//! The serial ports that a computer has by itself, such as the pins of a Raspberry Pi. QLC+ only uses
//! them on Linux.

use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use qlcrs_core::Role;
use qlcrs_device::plugged::{self, Orders, Plugged};
use qlcrs_device::{Job, Worker};

use crate::cable::Cable;
use crate::worker::send_plain;

const PORTS: &str = "/sys/class/tty";
/// QLC+ sends 30 frames in a second.
const PERIOD: Duration = Duration::from_millis(33);

/// The adapter "UART". `find` returns the ports, or `None` if it cannot tell.
pub fn uart(find: impl FnMut() -> Option<Vec<Cable>> + Send + 'static) -> Plugged<Cable> {
    Plugged::new(find, |cable, orders, _| {
        let cable = cable.clone();
        Worker::start(orders, move |job| send(job, &cable))
    })
}

fn send(job: &Job<Orders>, cable: &Cable) -> io::Result<()> {
    let mut port = cable.open()?;
    job.connected();
    while let Some((frame, false)) =
        job.orders(|orders| (orders.outputs.values().flatten().next().cloned(), orders.is_over))
    {
        let next = Instant::now() + PERIOD;
        if let Some(frame) = frame {
            send_plain(&mut *port, &frame.values)?;
        }
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    Ok(())
}

impl plugged::Device for Cable {
    fn path(&self) -> &str {
        &self.path
    }

    fn place(&self) -> &str {
        &self.path
    }

    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or_default()
    }

    fn other_name(&self) -> &str {
        ""
    }

    fn can(&self, role: Role) -> bool {
        role == Role::Output
    }
}

/// The ports of this computer that have hardware behind them.
pub fn uarts() -> Option<Vec<Cable>> {
    match cfg!(target_os = "linux") {
        true => ports(Path::new(PORTS))
            .inspect_err(|error| eprintln!("cannot look for serial ports: {error}"))
            .ok(),
        false => Some(Vec::new()),
    }
}

fn ports(folder: &Path) -> io::Result<Vec<Cable>> {
    let mut ports = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // Without one, it is a terminal.
        let Ok(device) = entry.path().join("device").canonicalize() else { continue };
        let is_usb = device.iter().any(|part| part.to_string_lossy().starts_with("usb"));
        // Linux reserves names for ports that are not there, with this type.
        let kind = fs::read_to_string(entry.path().join("type"));
        let is_there = !kind.is_ok_and(|kind| kind.trim() == "0");
        if is_there && !is_usb {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = format!("/dev/{name}");
            ports.push(Cable {
                path,
                vendor: 0,
                product: 0,
                name: Some(name),
                serial: String::new(),
            });
        }
    }
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ports)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_ports_with_hardware_that_is_not_usb_are_used() {
        let root = std::env::temp_dir().join(format!("qlcrs-uart-{}", std::process::id()));
        let port = |name: &str, device: Option<&str>, kind: Option<&str>| {
            let folder = root.join("tty").join(name);
            fs::create_dir_all(&folder).unwrap();
            if let Some(device) = device {
                fs::create_dir_all(root.join(device)).unwrap();
                std::os::unix::fs::symlink(root.join(device), folder.join("device")).unwrap();
            }
            if let Some(kind) = kind {
                fs::write(folder.join("type"), kind).unwrap();
            }
        };
        port("ttyAMA0", Some("soc/serial"), Some("32\n"));
        port("ttyS1", Some("platform/serial8250"), Some("0\n"));
        port("ttyUSB0", Some("pci/usb1/1-1/ttyUSB0"), None);
        port("tty1", None, None);
        let found = ports(&root.join("tty")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        let names: Vec<_> = found.iter().map(|port| port.path.as_str()).collect();
        assert_eq!(names, ["/dev/ttyAMA0"]);
    }
}
