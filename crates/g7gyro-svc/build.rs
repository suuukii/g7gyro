//! Gives the program its icon and version. Needs Windows' resource compiler, so
//! builds from other systems go without them.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../assets/g7gyro.ico");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("../../assets/g7gyro.ico")
            .set("ProductName", "g7gyro")
            .set("FileDescription", "g7gyro: leitura do controle")
            .set("LegalCopyright", "MIT ou Apache-2.0")
            .compile()?;
    }
    Ok(())
}
