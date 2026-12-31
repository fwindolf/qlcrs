fn main() {
    qlcrs_device::serve(qlcrs_board::spi(qlcrs_board::SPI, qlcrs_board::open_spi));
}
