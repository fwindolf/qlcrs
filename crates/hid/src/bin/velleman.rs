fn main() {
    qlcrs_device::serve(qlcrs_hid::velleman(qlcrs_hid::devices, qlcrs_hid::open));
}
