//! Plugs in a virtual controller that moves by itself, to see whether Windows,
//! Steam and games accept it. Needs the libvirtualgamepad driver (see
//! `scripts/virtual-pad-driver.ps1`); no real controller.
#![forbid(unsafe_code)]

#[cfg(windows)]
mod test;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    test::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("virtual-pad-test only runs on Windows.");
}
