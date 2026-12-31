use std::io;
use std::time::Duration;

use nusb::transfer::TransferError;
use nusb::transfer::{Buffer, Bulk, ControlIn, ControlOut, ControlType, In, Out, Recipient};
use nusb::{DeviceInfo, Endpoint, ErrorKind, Interface, MaybeFuture};

use crate::device::{Device, Model, Port};

const INTERFACE: u8 = 0;
const SEND: u8 = 0x02;
const RECEIVE: u8 = 0x82;
/// The size of an answer.
const ANSWER: usize = 8;

/// Those that are plugged in now, or `None` if the system does not tell.
pub fn devices() -> Option<Vec<Device>> {
    let found = nusb::list_devices().wait();
    let found =
        found.inspect_err(|error| eprintln!("cannot look for USB devices: {error}")).ok()?;
    let mut devices: Vec<_> = found.filter_map(|info| device(&info)).collect();
    devices.sort_by(|a, b| a.path.cmp(&b.path));
    Some(devices.into_iter().flat_map(Device::outputs).collect())
}

fn path(info: &DeviceInfo) -> String {
    format!("{}:{:03}", info.bus_id(), info.device_address())
}

fn device(info: &DeviceInfo) -> Option<Device> {
    let (model, other_name) = Model::of(info.vendor_id(), info.product_id())?;
    let ports: Vec<_> = info.port_chain().iter().map(u8::to_string).collect();
    Some(Device {
        path: path(info),
        place: format!("{}-{}", info.bus_id(), ports.join(".")),
        // The word of QLC+ for one that does not tell.
        name: info.product_string().unwrap_or("Unknown").into(),
        other_name: other_name.into(),
        model,
        firmware: info.device_version(),
        output: 0,
    })
}

pub fn open(device: &Device) -> io::Result<Box<dyn Port>> {
    let mut found = nusb::list_devices().wait().map_err(refused)?;
    let info = found.find(|info| path(info) == device.path).ok_or(io::ErrorKind::NotFound)?;
    let open = info.open().wait().map_err(refused)?;
    let configuration = match device.model {
        Model::Udmx => None,
        Model::XSwitch => Some(2),
        Model::Rodin | Model::Dmx21 => Some(1),
    };
    if let Some(wanted) = configuration
        // Setting it again would interrupt the light.
        && open.active_configuration().map(|now| now.configuration_value()).ok() != Some(wanted)
        && let Err(error) = open.set_configuration(wanted).wait()
    {
        // Windows cannot, and QLC+ goes on, too.
        eprintln!("{}: {error}", device.name);
    }
    let interface = open.claim_interface(INTERFACE).wait().map_err(refused)?;
    Ok(Box::new(Native { interface, out: None, back: None }))
}

/// What a user can do about it.
fn refused(error: nusb::Error) -> io::Error {
    let help = match error.kind() {
        ErrorKind::PermissionDenied if cfg!(target_os = "linux") => {
            "Not allowed. Install the files z65-anyma-udmx.rules and z65-peperoni.rules of QLC+"
        }
        ErrorKind::Busy => "Another program uses the device, such as QLC+",
        ErrorKind::Unsupported if cfg!(windows) => {
            "It needs the driver WinUSB, which the program Zadig installs"
        }
        ErrorKind::Disconnected => return io::ErrorKind::NotConnected.into(),
        _ => return error.into(),
    };
    io::Error::other(help)
}

fn failed(error: TransferError) -> io::Error {
    match error {
        TransferError::Disconnected => io::Error::new(io::ErrorKind::NotConnected, error),
        TransferError::Stall => io::Error::other("The device refuses what it is told"),
        TransferError::Cancelled => io::Error::other("The device does not answer in time"),
        _ => io::Error::other(error),
    }
}

struct Native {
    interface: Interface,
    // Only some devices have them.
    out: Option<Endpoint<Bulk, Out>>,
    back: Option<Endpoint<Bulk, In>>,
}

impl Native {
    fn out(&mut self) -> io::Result<&mut Endpoint<Bulk, Out>> {
        if self.out.is_none() {
            self.out = Some(self.interface.endpoint(SEND).map_err(refused)?);
        }
        self.out.as_mut().ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn back(&mut self) -> io::Result<&mut Endpoint<Bulk, In>> {
        if self.back.is_none() {
            self.back = Some(self.interface.endpoint(RECEIVE).map_err(refused)?);
        }
        self.back.as_mut().ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

impl Port for Native {
    fn write(&mut self, request: u8, value: u16, data: &[u8], timeout: Duration) -> io::Result<()> {
        let (control_type, recipient) = (ControlType::Vendor, Recipient::Interface);
        let index = INTERFACE.into();
        let request = ControlOut { control_type, recipient, request, value, index, data };
        self.interface.control_out(request, timeout).wait().map_err(failed)
    }

    fn read(&mut self, request: u8, length: u16, timeout: Duration) -> io::Result<Vec<u8>> {
        let (control_type, recipient) = (ControlType::Vendor, Recipient::Interface);
        let index = INTERFACE.into();
        let request = ControlIn { control_type, recipient, request, value: 0, index, length };
        self.interface.control_in(request, timeout).wait().map_err(failed)
    }

    fn send(&mut self, data: &[u8], timeout: Duration) -> io::Result<()> {
        self.out()?.transfer_blocking(data.to_vec().into(), timeout).status.map_err(failed)
    }

    fn receive(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        let receive = self.back()?;
        // It has to be a whole packet.
        let length = ANSWER.next_multiple_of(receive.max_packet_size());
        let done = receive.transfer_blocking(Buffer::new(length), timeout);
        done.status.map_err(failed)?;
        Ok(done.buffer.into_vec())
    }

    fn clear(&mut self, receives: bool) -> io::Result<()> {
        let cleared = match receives {
            true => self.back()?.clear_halt().wait(),
            false => self.out()?.clear_halt().wait(),
        };
        cleared.map_err(refused)
    }
}
