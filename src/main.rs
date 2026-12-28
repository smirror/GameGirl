mod rom_test;

use std::env;
use std::path::Path;
use std::process::ExitCode;

use game_girl::cartridge::{load_cartridge_file, Cartridge, CartridgeHeader};
use game_girl::GameBoy;

fn main() -> ExitCode {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "game_girl".to_string());

    let args: Vec<_> = args.collect();
    let (file_path, limit) = match args.as_slice() {
        [path] if path != "--test-rom" => (path, None),
        [mode, path] if mode == "--test-rom" => (path, Some(1_000_000)),
        [mode, path, count] if mode == "--test-rom" => {
            let Some(limit) = count.parse::<u64>().ok().filter(|&n| n > 0) else {
                eprintln!("M-cycle limit must be a positive integer");
                return ExitCode::FAILURE;
            };
            (path, Some(limit))
        }
        _ => {
            eprintln!("Usage: {program} <rom.gb|rom.gbc>");
            eprintln!("       {program} --test-rom <rom.gb> [max-m-cycles]");
            return ExitCode::FAILURE;
        }
    };

    if !is_supported_rom_path(file_path) {
        eprintln!("File must be a .gb or .gbc file");
        return ExitCode::FAILURE;
    }

    if let Some(limit) = limit {
        return run_test_rom(file_path, limit);
    }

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
