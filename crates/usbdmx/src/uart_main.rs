fn main() {
    qlcrs_device::serve(qlcrs_usbdmx::uart(qlcrs_usbdmx::uarts));
}
