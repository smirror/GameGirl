#[cfg(feature = "window")]
mod audio;
mod rom_test;
#[cfg(feature = "window")]
mod window;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use game_girl::cartridge::{load_cartridge_file, CartridgeHeader};
use game_girl::GameBoy;

fn main() -> ExitCode {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "game_girl".to_string());

    let args: Vec<_> = args.collect();
    let (file_path, limit) = match args.as_slice() {
        [flag, rest @ ..] if matches!(flag.as_str(), "--window" | "--gui" | "--link") => {
            return match run_window(flag, rest) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
        [path] if path != "--test-rom" => (path, None),
        [flag, path, rest @ ..] if flag == "--test-rom" && rest.len() <= 1 => {
            let limit = match positive_limit(rest.first(), "M-cycle") {
                Ok(n) => n.unwrap_or(1_000_000),
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::FAILURE;
                }
            };
            (path, Some(limit))
        }
        _ => {
            eprintln!("Usage: {program} <rom.gb|rom.gbc>");
            eprintln!("       {program} --test-rom <rom.gb> [max-m-cycles]");
            eprintln!("       {program} --window [--audio] [--controls FILE] [--resume] [--save-state] <rom.gb> [max-frames]");
            eprintln!("       {program} --window (--camera NAME | --printer QUEUE) <diagnostic.gb> [max-frames]");
            eprintln!(
                "       {program} --gui [--audio] [--controls FILE] [directory] (feature: window)"
            );
            eprintln!("       {program} --link [--audio] [--controls FILE] [--controls2 FILE] [directory]");
            eprintln!("       {program} --link [options] [--resume] [--save-state] <p1.gb> <p2.gb> [max-frames]");
            return ExitCode::FAILURE;
        }
    };

    if !is_supported_rom_path(file_path) {
        eprintln!("File must be a .gb or .gbc file");
        return ExitCode::FAILURE;
    }

    match limit {
        None => inspect(file_path),
        Some(n) => run_test_rom(file_path, n),
    }
}

fn positive_limit(arg: Option<&String>, unit: &str) -> Result<Option<u64>, String> {
    arg.map(|s| {
        s.parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("{unit} limit must be a positive integer"))
    })
    .transpose()
}

fn run_window(mode: &str, args: &[String]) -> Result<(), String> {
    let gui = mode == "--gui";
    let mut options = Desktop::default();
    let mut rest = args;
    while let [flag, tail @ ..] = rest {
        rest = match flag.as_str() {
            "--audio" => {
                options.audio = true;
                tail
            }
            "--resume" if !gui => {
                options.resume = true;
                tail
            }
            "--save-state" if !gui => {
                options.save = true;
                tail
            }
            "--controls" | "--controls2" | "--camera" | "--printer" => {
                let [value, remaining @ ..] = tail else {
                    return Err(format!("{flag} requires a value"));
                };
                if value.is_empty() || value.starts_with('-') {
                    return Err(format!("Invalid {flag} value"));
                }
                match flag.as_str() {
                    "--controls" => options.controls = Some(Path::new(value)),
                    "--controls2" if mode == "--link" => options.controls2 = Some(Path::new(value)),
                    "--controls2" => return Err("--controls2 requires --link".into()),
                    "--camera" | "--printer"
                        if options.camera.is_some() || options.printer.is_some() =>
                    {
                        return Err("Select only one device per run".into())
                    }
                    "--camera" if mode == "--window" => options.camera = Some(value),
                    "--printer" if mode == "--window" => options.printer = Some(value),
                    _ => return Err(format!("{flag} needs a single --window ROM")),
                }
                remaining
            }
            _ if flag.starts_with("--") => return Err(format!("Unknown option: {flag}")),
            _ => break,
        };
    }
    if options.resume {
        options.check_restore()?;
    }
    let launch = match (mode, rest) {
        ("--gui", []) => Launch::Library(Path::new(".")),
        ("--gui", [dir]) => Launch::Library(Path::new(dir)),
        ("--window", [file, limit @ ..]) if limit.len() <= 1 => {
            options.limit = positive_limit(limit.first(), "Frame")?;
            Launch::Single(rom_path(file)?)
        }
        ("--link", [left, right, limit @ ..]) if limit.len() <= 1 => {
            options.limit = positive_limit(limit.first(), "Frame")?;
            Launch::Pair(rom_path(left)?, rom_path(right)?)
        }
        ("--link", [] | [_]) if !options.resume && !options.save => {
            let dir = rest.first().map_or(Path::new("."), Path::new);
            if !dir.is_dir() {
                return Err("--link needs a directory or two ROM files".into());
            }
            Launch::LinkLibrary(dir)
        }
        ("--link", _) => return Err("Usage: --link [directory] or --link [--resume] [--save-state] <p1.gb> <p2.gb> [max-frames]".into()),
        _ => return Err("Usage: --gui [directory] or --window <rom.gb> [max-frames]".into()),
    };
    #[cfg(feature = "window")]
    {
        window::run(launch, options)
    }
    #[cfg(not(feature = "window"))]
    {
        let _ = (options, launch);
        Err(
            "Window support is disabled. Run: cargo run --release --features window -- --gui"
                .into(),
        )
    }
}

fn rom_path(path: &str) -> Result<&Path, String> {
    if is_supported_rom_path(path) {
        Ok(Path::new(path))
    } else {
        Err("File must be a .gb or .gbc file".into())
    }
}

#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "window"), allow(dead_code))]
enum Launch<'a> {
    Library(&'a Path),
    Single(&'a Path),
    LinkLibrary(&'a Path),
    Pair(&'a Path, &'a Path),
}

#[derive(Default)]
struct Desktop<'a> {
    audio: bool,
    controls: Option<&'a Path>,
    controls2: Option<&'a Path>,
    camera: Option<&'a str>,
    printer: Option<&'a str>,
    resume: bool,
    save: bool,
    limit: Option<u64>,
}

impl Desktop<'_> {
    // A snapshot has no matching host printer transfer or camera session.
    // The same rule must apply to --resume and in-window load shortcuts.
    fn check_restore(&self) -> Result<(), String> {
        if self.camera.is_some() || self.printer.is_some() {
            return Err("Cannot restore a state during device diagnostics".into());
        }
        Ok(())
    }
}

fn inspect(file_path: &str) -> ExitCode {
    let bytes = match std::fs::read(file_path) {
        Ok(bytes) => {
            println!("Loaded ROM: {} bytes", bytes.len());
            bytes
        }
        Err(error) => {
            eprintln!("could not read ROM '{file_path}': {error}");
            return ExitCode::FAILURE;
        }
    };

    match CartridgeHeader::parse(&bytes).and_then(|header| {
        print_header(&header);
        header.check_supported()
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run_test_rom(path: &str, limit: u64) -> ExitCode {
    let cartridge = match load_cartridge_file(path) {
        Ok(cartridge) => cartridge,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let mut gb = GameBoy::new(cartridge);
    let outcome = rom_test::run(&mut gb, limit);
    let position = format!("PC=0x{:04X}, {} M-cycles", gb.cpu().pc, gb.m_cycles());
    match outcome {
        Ok(()) => {
            println!("PASS ({position})");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error} ({position})");
            ExitCode::FAILURE
        }
    }
}

fn is_supported_rom_path(path: impl AsRef<Path>) -> bool {
    path.as_ref()
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("gb") || extension.eq_ignore_ascii_case("gbc")
        })
}

fn print_header(header: &CartridgeHeader) {
    println!("Header:");
    println!("  title: {}", header.title);
    println!(
        "  cartridge_type: {:?} (0x{:02X})",
        header.cartridge_type, header.cartridge_type_code
    );
    println!(
        "  rom_size: {} bytes (code 0x{:02X})",
        header.rom_size, header.rom_size_code
    );
    println!(
        "  ram_size: {} bytes (code 0x{:02X})",
        header.ram_size, header.ram_size_code
    );
    println!("  cgb_flag: 0x{:02X}", header.cgb_flag);
    println!("  header_checksum: 0x{:02X}", header.header_checksum);
    println!("  global_checksum: 0x{:04X}", header.global_checksum);
    println!("  entry_point: {}", format_bytes(&header.entry_point));
}

fn format_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}
