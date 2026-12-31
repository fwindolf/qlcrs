//! The adapter with a server of the test. The program is called like its port.

#[cfg(unix)]
fn main() {
    let program = std::env::args().next().unwrap();
    let port: u16 =
        std::path::Path::new(&program).file_name().unwrap().to_str().unwrap().parse().unwrap();
    qlcrs_device::serve(qlcrs_ola::ola((std::net::Ipv4Addr::LOCALHOST, port).into()));
}

#[cfg(not(unix))]
fn main() {}
