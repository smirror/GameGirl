use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn cli_path() -> &'static str {
    env!("CARGO_BIN_EXE_game_girl")
}

#[test]
fn help_explains_how_to_skip_the_intro_without_opening_a_display() {
    let output = Command::new(cli_path()).arg("--help").output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    for mode in ["--gui", "--window"] {
        assert!(help
            .lines()
            .any(|line| line.contains(mode) && line.contains("--skip-intro")));
    }
}

#[test]
fn window_rejects_invalid_frame_limits_before_opening_a_display() {
    for count in ["0", "-1", "abc"] {
        let output = Command::new(cli_path())
            .args(["--window", "roms/hello-world/hello-world.gb", count])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr)
            .contains("Frame limit must be a positive integer"));
    }
}

#[cfg(not(feature = "window"))]
#[test]
fn headless_build_explains_how_to_enable_the_window() {
    let output = Command::new(cli_path())
        .args(["--window", "roms/hello-world/hello-world.gb", "5"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features window"));
}

#[cfg(feature = "window")]
#[test]
fn window_cli_validates_rom_before_opening_opt_in_audio() {
    let run = |flags: &[&str], rom: &std::path::Path| {
        Command::new(cli_path())
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_RENDER_DRIVER", "software")
            .env("SDL_AUDIODRIVER", "nonexistent-audio-driver")
            .arg("--window")
            .args(flags)
            .arg(rom)
            .arg("5")
            .output()
            .unwrap()
    };
    let hello = std::path::Path::new("roms/hello-world/hello-world.gb");
    let output = run(&[], hello);
    assert!(output.status.success(), "{output:?}");

    let output = run(&["--skip-intro", "--audio"], hello);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("nonexistent-audio-driver"),
        "{output:?}"
    );

    let invalid = temp_path("invalid.gb");
    fs::write(&invalid, [0; 3]).unwrap();
    let output = run(&["--audio"], &invalid);
    fs::remove_file(invalid).unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("ROM is too short"),
        "{output:?}"
    );
}

#[cfg(feature = "window")]
#[test]
fn window_audio_and_battery_survive_restart_without_touching_raw_saves() {
    use game_girl::cartridge::load_cartridge_file;
    use game_girl::save::BatterySave;

    struct WorkDir(PathBuf);
    impl Drop for WorkDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path = temp_path("restart");
    fs::create_dir(&path).unwrap();
    let dir = WorkDir(path);
    let rom = dir.0.join("counter.gb");
    let save = dir.0.join("counter.gb.ggsav");
    let raw = dir.0.join("counter.sav");
    fs::write(&raw, b"other emulator").unwrap();
    let mut bytes = rom_only_bytes();
    bytes[0x147] = 0x13; // MBC3 + RAM + battery, no RTC
    bytes[0x149] = 2;
    let code = [
        0x3E, 10, 0xEA, 0, 0, // RAM enable
        0x21, 0, 0xA0, 0x34, // INC (A000) once on every launch
        0x18, 0xFE,
    ];
    bytes[0x100..0x100 + code.len()].copy_from_slice(&code);
    fs::write(&rom, &bytes).unwrap();
    let play = || {
        Command::new(cli_path())
            .env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_RENDER_DRIVER", "software")
            .env("SDL_AUDIODRIVER", "dummy")
            .args(["--window", "--audio", "--skip-intro"])
            .arg(&rom)
            .arg("3")
            .output()
            .unwrap()
    };
    let mut expected = load_cartridge_file(&rom).unwrap();
    expected.write_rom(0, 10);
    let initial = expected.read_ram(0xA000);
    for boot in 1..=2 {
        let output = play();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("Audio: dummy"));
        let mut restored = load_cartridge_file(&rom).unwrap();
        BatterySave::load(&save, &mut restored, 0).unwrap();
        restored.write_rom(0, 10);
        assert_eq!(restored.read_ram(0xA000), initial.wrapping_add(boot));
    }
    fs::write(&save, b"truncated").unwrap();
    let error = play();
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains("could not load"));
    assert_eq!(fs::read(save).unwrap(), b"truncated");
    assert_eq!(fs::read(raw).unwrap(), b"other emulator");
}

#[cfg(feature = "window")]
#[test]
fn snapshots_and_controls_survive_restarts_and_reject_invalid_files_in_place() {
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path = temp_path("snapshots");
    fs::create_dir(&path).unwrap();
    let dir = Directory(path);
    let mut bytes = rom_only_bytes();
    bytes[0x100..0x102].copy_from_slice(&[0x18, 0xFE]);
    bytes[0x147] = 0x13;
    bytes[0x149] = 2;
    let rom = dir.0.join("test.gb");
    fs::write(&rom, &bytes).unwrap();
    let slot = dir.0.join("test.gb.ggstate");
    let save = dir.0.join("test.gb.ggsav");
    let controls = dir.0.join("controls.txt");
    let run = |flag: &str, ok: bool| {
        let output = Command::new(cli_path())
            .current_dir(&dir.0)
            .env("SDL_VIDEODRIVER", "dummy")
            .env("SDL_RENDER_DRIVER", "software")
            .args([
                "--window",
                "--skip-intro",
                "--controls",
                "controls.txt",
                flag,
                "test.gb",
                "2",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    run("--save-state", true);
    let original = fs::read(&slot).unwrap();
    let edited = fs::read_to_string(&controls)
        .unwrap()
        .replace("A = Z, a", "A = Space, y");
    assert!(edited.contains("A = Space, y"));
    fs::write(&controls, &edited).unwrap();
    assert!(!run("--resume", true).contains("using defaults"));
    assert_eq!(fs::read_to_string(&controls).unwrap(), edited);
    fs::write(&controls, "bad binding").unwrap();
    assert!(run("--resume", true).contains("using defaults"));
    assert_eq!(fs::read_to_string(&controls).unwrap(), "bad binding");
    fs::write(&controls, &edited).unwrap();
    assert!(!run("--resume", true).contains("using defaults"));
    assert!(fs::read(&slot).unwrap() == original);
    let battery = fs::read(&save).unwrap();
    let mut newer = original.clone();
    newer[7] += 1;
    let mut corrupt = original.clone();
    corrupt[200] ^= 1;
    bytes[0x7FFF] ^= 1;
    let other =
        game_girl::GameBoy::new(game_girl::cartridge::Cartridge::from_bytes(bytes).unwrap())
            .save_state()
            .unwrap();
    for (bad, why) in [
        (newer, "unsupported version"),
        (corrupt, "checksum mismatch"),
        (other, "different ROM"),
    ] {
        fs::write(&slot, &bad).unwrap();
        for flag in ["--resume", "--save-state"] {
            assert!(run(flag, false).contains(why));
            assert!(fs::read(&slot).unwrap() == bad);
            assert!(fs::read(&save).unwrap() == battery);
            assert!(!dir.0.join("test.gb.ggstate.tmp").exists());
        }
    }
}

fn temp_path(file_name: &str) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after unix epoch")
        .as_nanos();

    std::env::temp_dir().join(format!(
        "game_girl_cli_{}_{}_{}",
        std::process::id(),
        suffix,
        file_name
    ))
}

fn rom_only_bytes() -> Vec<u8> {
    let mut bytes = vec![0; 0x8000];
    bytes[0x0134..0x0138].copy_from_slice(b"TEST");
    bytes[0x0147] = 0x00;
    bytes[0x0148] = 0x00;
    bytes[0x0149] = 0x00;
    bytes
}

#[test]
fn byte_and_cartridge_loaders_agree_on_board_support() {
    use game_girl::cartridge::{load_cartridge_file, load_rom_file, CartridgeError};

    let path = temp_path("board.gb");
    let mut bytes = rom_only_bytes();
    for code in [0, 3, 6, 0x10, 0x1E, 0xFC, 0xFF] {
        bytes[0x147] = code;
        fs::write(&path, &bytes).unwrap();
        let raw = load_rom_file(&path);
        let cart = load_cartridge_file(&path);
        if code == 0xFF {
            assert!(matches!(
                raw,
                Err(CartridgeError::UnsupportedCartridgeType(0xFF))
            ));
            assert!(matches!(
                cart,
                Err(CartridgeError::UnsupportedCartridgeType(0xFF))
            ));
        } else {
            assert!(raw.unwrap() == bytes);
            assert_eq!(cart.unwrap().header.cartridge_type_code, code);
        }
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn loads_valid_gb_rom() {
    let path = temp_path("valid.gb");
    fs::write(&path, rom_only_bytes()).expect("test ROM should be writable");

    let output = Command::new(cli_path())
        .arg(&path)
        .output()
        .expect("CLI should run");

    fs::remove_file(&path).ok();

    assert!(
        output.status.success(),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Loaded ROM: 32768 bytes"));
    assert!(stdout.contains("Header:"));
    assert!(stdout.contains("title: TEST"));
    assert!(stdout.contains("cartridge_type: RomOnly (0x00)"));
    assert!(stdout.contains("rom_size: 32768 bytes (code 0x00)"));
    assert!(stdout.contains("ram_size: 0 bytes (code 0x00)"));
}

#[test]
fn loads_banked_cartridges_and_displays_the_controller() {
    for (path, kind) in [
        ("mbc1/bits_bank1.gb", "Mbc1 (0x01)"),
        ("mbc2/ram.gb", "Mbc2 (0x06)"),
        ("mbc5/rom_512kb.gb", "Mbc5 (0x19)"),
    ] {
        let output = Command::new(cli_path())
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .arg(format!("roms/mooneye/emulator-only/{path}"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{path}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains(kind));
    }
}

#[test]
fn prints_header_before_rejecting_unsupported_cartridge_type() {
    let path = temp_path("unsupported.gb");
    let mut bytes = rom_only_bytes();
    bytes[0x0147] = 0xFF; // HuC1 is not implemented.
    fs::write(&path, bytes).expect("test ROM should be writable");

    let output = Command::new(cli_path())
        .arg(&path)
        .output()
        .expect("CLI should run");

    fs::remove_file(&path).ok();

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("cartridge_type: Unsupported(255) (0xFF)"),
        "stdout should include parsed header, got: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported cartridge type: 0xFF"),
        "stderr should explain unsupported type, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn accepts_case_insensitive_gbc_extension() {
    let path = temp_path("valid.GBC");
    fs::write(&path, rom_only_bytes()).expect("test ROM should be writable");

    let output = Command::new(cli_path())
        .arg(&path)
        .output()
        .expect("CLI should run");

    fs::remove_file(&path).ok();

    assert!(
        output.status.success(),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rejects_missing_argument_with_usage() {
    let output = Command::new(cli_path()).output().expect("CLI should run");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Usage:"),
        "stderr should include usage, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rejects_non_rom_extension_before_reading_file() {
    let output = Command::new(cli_path())
        .arg("notes.txt")
        .output()
        .expect("CLI should run");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("File must be a .gb or .gbc file"),
        "stderr should explain supported extensions, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn reports_missing_rom_file() {
    let path = temp_path("missing.gb");

    let output = Command::new(cli_path())
        .arg(&path)
        .output()
        .expect("CLI should run");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("could not read ROM"),
        "stderr should explain read failure, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn reports_too_short_rom_file() {
    let path = temp_path("too-short.gb");
    fs::write(&path, [0x01, 0x02, 0x03]).expect("test ROM should be writable");

    let output = Command::new(cli_path())
        .arg(&path)
        .output()
        .expect("CLI should run");

    fs::remove_file(&path).ok();

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("ROM is too short: 3 bytes read, expected at least 336 bytes"),
        "stderr should explain header length failure, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
