fn main() {
    qlcrs_device::serve(qlcrs_board::gpio(qlcrs_board::chips, qlcrs_board::open_chip));
}
