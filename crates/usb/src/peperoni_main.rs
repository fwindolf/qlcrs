fn main() {
    qlcrs_device::serve(qlcrs_usb::peperoni(qlcrs_usb::devices, qlcrs_usb::open));
}
