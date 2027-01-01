//! A script program that starts, but never says that it is ready.

fn main() -> std::io::Result<()> {
    std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).map(|_| ())
}
