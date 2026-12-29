//! Generate original post-boot DMG diagnostics (no boot logo).
//! `cargo run --example device_roms -- [--link] <output-directory>`
//! With `--link`, generate only the two interactive cable tests.
//!
//! `camera.gb` captures once at startup. `rumble.gb` inverts the A and drives
//! the motor while A is held. `printer.gb` sends its displayed card once.

#[path = "device_roms/programs.rs"]
mod programs;

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    let link = args.next_if(|arg| arg == "--link").is_some();
    let (Some(directory), None) = (args.next(), args.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: device_roms [--link] <output-directory>",
        ));
    };
    let directory = PathBuf::from(directory);
    fs::create_dir_all(&directory)?;
    let roms = if link {
        vec![
            ("link-p1.gb", programs::link(true)),
            ("link-p2.gb", programs::link(false)),
        ]
    } else {
        vec![
            ("printer.gb", programs::printer()),
            ("camera.gb", programs::camera()),
            ("rumble.gb", programs::rumble()),
        ]
    };
    for (name, rom) in roms {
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
