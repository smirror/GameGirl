//! Generate three original post-boot DMG diagnostics (no boot logo).
//! `cargo run --example device_roms -- <output-directory>`
//!
//! `camera.gb` captures once at startup. `rumble.gb` inverts the A and drives
//! the motor while A is held. `printer.gb` sends its displayed card once.

#[path = "device_roms/programs.rs"]
mod programs;

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(directory), None) = (args.next(), args.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: device_roms <output-directory>",
        ));
    };
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory)?;
    for (name, rom) in [
        ("printer.gb", programs::printer()),
        ("camera.gb", programs::camera()),
        ("rumble.gb", programs::rumble()),
    ] {
        let path = directory.join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(&rom)?;
        println!("{}", path.display());
    }
    Ok(())
}
