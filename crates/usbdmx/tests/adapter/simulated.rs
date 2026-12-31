//! The adapter with cables from a list instead of the real ones.

use std::path::Path;
use std::time::Duration;

use qlcrs_usbdmx::{Cable, UsbDmx};

/// The test that plays the cables may have to wait for a busy computer.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let program = std::env::args().next().unwrap();
    let list = Path::new(&program).with_file_name("cables");
    let find = move || {
        let list = std::fs::read_to_string(&list).unwrap_or_default();
        Some(list.lines().map(cable).collect())
    };
    if Path::new(&program).ends_with("uart") {
        qlcrs_device::serve(qlcrs_usbdmx::uart(find));
    } else {
        qlcrs_device::serve(UsbDmx::new(find).with_patience(PATIENCE));
    }
}

/// Such as `/dev/pts/1|0403|6001|DMX USB PRO|EN1`.
fn cable(line: &str) -> Cable {
    let [path, vendor, product, name, serial] = line.split('|').collect::<Vec<_>>()[..] else {
        panic!("not a cable: {line}")
    };
    let number = |text| u16::from_str_radix(text, 16).unwrap();
    Cable {
        path: path.into(),
        vendor: number(vendor),
        product: number(product),
        name: Some(name.into()),
        serial: serial.into(),
    }
}
