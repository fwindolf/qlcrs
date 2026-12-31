fn main() {
    qlcrs_device::serve(qlcrs_hid::Hid::new(qlcrs_hid::devices, qlcrs_hid::open));
}
