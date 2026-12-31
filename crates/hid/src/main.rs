fn main() {
    qlcrs_device::serve(qlcrs_hid::hid(qlcrs_hid::devices, qlcrs_hid::open));
}
