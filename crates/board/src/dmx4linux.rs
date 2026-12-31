use std::fs::File;
use std::io::{self, Seek, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

use qlcrs_core::Role;
use qlcrs_device::plugged::{self, Orders, Plugged};
use qlcrs_device::{Job, Worker};

/// The drivers make one file for the first universe.
pub const DMX4LINUX: &str = "/dev/dmx";
const PERIOD: Duration = Duration::from_millis(20);

/// The adapter "DMX4Linux", which writes to the file at `path`.
pub fn dmx4linux(path: &str) -> Plugged<Driver> {
    let driver = Driver(path.to_owned());
    let find =
        move || Some(Path::new(&driver.0).exists().then(|| driver.clone()).into_iter().collect());
    Plugged::new(find, |driver, orders, _| {
        let path = driver.0.clone();
        Worker::start(orders, move |job| send(job, &path))
    })
}

/// The path of its file.
#[derive(Clone, Debug)]
pub struct Driver(String);

impl plugged::Device for Driver {
    fn path(&self) -> &str {
        &self.0
    }

    fn place(&self) -> &str {
        &self.0
    }

    fn name(&self) -> &str {
        "DMX4Linux"
    }

    fn other_name(&self) -> &str {
        ""
    }

    fn can(&self, role: Role) -> bool {
        role == Role::Output
    }
}

fn send(job: &Job<Orders>, path: &str) -> io::Result<()> {
    let mut file = File::options().write(true).open(path).map_err(|error| match error.kind() {
        io::ErrorKind::PermissionDenied => {
            io::Error::other(format!("Not allowed. Your user needs the right to write to {path}"))
        }
        _ => error,
    })?;
    job.connected();
    while let Some((frame, false)) =
        job.orders(|orders| (orders.outputs.values().flatten().next().cloned(), orders.is_over))
    {
        if let Some(frame) = frame {
            // A driver may not know that. QLC+ writes anyway, too.
            let _ = file.rewind();
            file.write_all(&frame.values)?;
        }
        thread::sleep(PERIOD);
    }
    Ok(())
}
