fn main() {
    qlcrs_device::serve(qlcrs_usb::udmx(qlcrs_usb::devices, qlcrs_usb::open));
}
