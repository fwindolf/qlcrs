fn main() {
    qlcrs_device::serve(qlcrs_usbdmx::UsbDmx::new(qlcrs_usbdmx::cables));
}
