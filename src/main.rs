mod rom_test;
#[cfg(feature = "window")]
mod window;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use game_girl::cartridge::{load_cartridge_file, Cartridge, CartridgeHeader};
use game_girl::GameBoy;

enum Mode {
    Inspect,
    Test(u64),
    Window(Option<u64>),
}

fn main() -> ExitCode {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "game_girl".to_string());

    let args: Vec<_> = args.collect();
    let (file_path, mode) = match args.as_slice() {
        [path] if !matches!(path.as_str(), "--test-rom" | "--window") => (path, Mode::Inspect),
        [flag, path, rest @ ..]
            if matches!(flag.as_str(), "--test-rom" | "--window") && rest.len() <= 1 =>
        {
            let limit = match rest.first().map(|count| count.parse::<u64>()) {
                None => None,
                Some(Ok(n)) if n > 0 => Some(n),
                _ => {
                    let unit = if flag == "--window" {
                        "Frame"
                    } else {
                        "M-cycle"
                    };
                    eprintln!("{unit} limit must be a positive integer");
                    return ExitCode::FAILURE;
                }
            };
            let mode = if flag == "--window" {
                Mode::Window(limit)
            } else {
                Mode::Test(limit.unwrap_or(1_000_000))
            };
            (path, mode)
        }
        _ => {
            eprintln!("Usage: {program} <rom.gb|rom.gbc>");
            eprintln!("       {program} --test-rom <rom.gb> [max-m-cycles]");
            eprintln!("       {program} --window <rom.gb> [max-frames] (feature: window)");
            return ExitCode::FAILURE;
        }
    };

    if !is_supported_rom_path(file_path) {
        eprintln!("File must be a .gb or .gbc file");
        return ExitCode::FAILURE;
    }

    match mode {
        Mode::Inspect => inspect(file_path),
        Mode::Test(limit) => run_test_rom(file_path, limit),
        Mode::Window(limit) => match run_window(file_path, limit) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        },
    }
}

#[cfg(feature = "window")]
fn run_window(path: &str, limit: Option<u64>) -> Result<(), String> {
    let cartridge = load_cartridge_file(path).map_err(|error| error.to_string())?;
    window::run(&mut GameBoy::new(cartridge), limit)
}

#[cfg(not(feature = "window"))]
fn run_window(_path: &str, _limit: Option<u64>) -> Result<(), String> {
    Err("Window support is disabled. Run: cargo run --release --features window -- --window <rom.gb>".into())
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

    let header = match CartridgeHeader::parse(&bytes) {
        Ok(header) => header,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    print_header(&header);

    match Cartridge::from_bytes(bytes) {
        Ok(_) => ExitCode::SUCCESS,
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
