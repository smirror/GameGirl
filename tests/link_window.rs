use std::process::Command;

const CLI: &str = env!("CARGO_BIN_EXE_game_girl");

#[test]
fn link_requires_a_directory_or_two_roms_and_exclusive_use_of_the_port() {
    for (args, message) in [
        (&["--link", "left.gb"][..], "two ROM"),
        (&["--link", "left.gb", "right.gba"], ".gb or .gbc"),
        (&["--link", "a.gb", "b.gb", "0"], "positive integer"),
        (&["--link", "--resume", "."], "Usage:"),
        (
            &["--link", "--printer", "test", "a.gb", "b.gb"],
            "single --window",
        ),
        (
            &["--link", "--camera", "test", "a.gb", "b.gb"],
            "single --window",
        ),
        (
            &["--window", "--controls2", "file", "a.gb"],
            "requires --link",
        ),
    ] {
        let result = Command::new(CLI).args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(message),
            "{args:?}: {result:?}"
        );
    }
}

#[cfg(not(feature = "window"))]
#[test]
fn link_explains_the_window_feature() {
    let result = Command::new(CLI)
        .args(["--link", "a.gb", "b.gb"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("--features window"));
}

#[cfg(feature = "window")]
mod desktop {
    use super::*;
    use game_girl::cartridge::load_cartridge_file;
    use game_girl::save::{linked_snapshot_path, load_linked_snapshot, BatterySave};
    use game_girl::{GameBoy, FRAME_M_CYCLES};
    use std::fs;
    use std::path::PathBuf;

    struct Sandbox(PathBuf);

    impl Sandbox {
        fn new(label: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("gg-link-{}-{label}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn play(&self, args: &[&str], success: bool) {
            let result = Command::new(CLI)
                .current_dir(&self.0)
                .env("SDL_VIDEODRIVER", "dummy")
                .env("SDL_RENDER_DRIVER", "software")
                .env("SDL_AUDIODRIVER", "dummy")
                .arg("--link")
                .args(args)
                .output()
                .unwrap();
            assert_eq!(result.status.success(), success, "{result:?}");
        }

        fn battery(&self, rom: &str, player: u8) -> u8 {
            let mut cart = load_cartridge_file(self.0.join(rom)).unwrap();
            let slot = self.0.join(format!("{rom}.p{player}.ggsav"));
            assert!(slot.is_file());
            BatterySave::load(slot, &mut cart, 0).unwrap();
            cart.write_rom(0, 0x0A);
            cart.read_ram(0xA000)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    // One end drives the clock. Both save the *received* byte in MBC1 RAM.
    fn rom(data: u8, clock: u8, model: u8) -> Vec<u8> {
        let mut bytes = vec![0; 0x8000];
        bytes[0x143] = model;
        bytes[0x147] = 3;
        bytes[0x149] = 2;
        let code = [
            0x3E, 0x0A, 0xEA, 0, 0, // enable RAM
            0x3E, data, 0xE0, 1, // SB
            0x3E, clock, 0xE0, 2, // SC
            0xF0, 2, 0xE6, 0x80, 0x20, 0xFA, // wait for SC.7 to clear
            0xF0, 1, 0xEA, 0, 0xA0, 0x76, // SB -> RAM, HALT
        ];
        bytes[0x100..0x100 + code.len()].copy_from_slice(&code);
        bytes
    }

    #[test]
    fn two_desktop_roms_exchange_bytes_and_resume_in_one_slot() {
        let dir = Sandbox::new("pair");
        let (a, b) = (dir.0.join("a.gb"), dir.0.join("b.gbc"));
        fs::write(&a, rom(0xA5, 0x81, 0)).unwrap();
        fs::write(&b, rom(0x3C, 0x80, 0xC0)).unwrap();
        dir.play(
            &[
                "--audio",
                "--controls",
                "p1.ini",
                "--controls2",
                "p2.ini",
                "--save-state",
                "a.gb",
                "b.gbc",
                "2",
            ],
            true,
        );
        assert_eq!(dir.battery("a.gb", 1), 0x3C);
        assert_eq!(dir.battery("b.gbc", 2), 0xA5);
        assert_ne!(
            fs::read(dir.0.join("p1.ini")).unwrap(),
            fs::read(dir.0.join("p2.ini")).unwrap()
        );
        let mut left = GameBoy::new(load_cartridge_file(&a).unwrap());
        let mut right = GameBoy::new(load_cartridge_file(&b).unwrap());
        let slot = linked_snapshot_path(&a, &right);
        assert!(load_linked_snapshot(&slot, &mut left, &mut right).unwrap());
        assert_eq!(left.base_m_cycles(), 2 * FRAME_M_CYCLES);
        assert_eq!(right.base_m_cycles(), left.base_m_cycles());
        dir.play(&["--resume", "--save-state", "a.gb", "b.gbc", "3"], true);
        assert!(load_linked_snapshot(&slot, &mut left, &mut right).unwrap());
        for (gb, received) in [(&left, 0x3C), (&right, 0xA5)] {
            assert_eq!(gb.base_m_cycles(), 5 * FRAME_M_CYCLES);
            assert_eq!(gb.bus().read8(0xA000), received);
            assert_eq!(gb.bus().read8(0xFF0F) & 8, 8);
        }
        fs::write(&slot, b"unrelated").unwrap();
        dir.play(&["--resume", "a.gb", "b.gbc", "1"], false);
        dir.play(&["--save-state", "a.gb", "b.gbc", "1"], false);
        assert_eq!(fs::read(slot).unwrap(), b"unrelated");
    }

    #[test]
    fn same_rom_twice_keeps_solo_files_and_two_independent_batteries() {
        let dir = Sandbox::new("same");
        let path = dir.0.join("same.gb");
        fs::write(&path, rom(0x55, 0x80, 0)).unwrap();
        fs::write(dir.0.join("same.gb.ggsav"), b"solo").unwrap();
        for (seat, marker) in [(1, 0x42), (2, 0x99)] {
            let mut cart = load_cartridge_file(&path).unwrap();
            let slot = dir.0.join(format!("same.gb.p{seat}.ggsav"));
            let mut save = BatterySave::load(slot, &mut cart, 0).unwrap();
            cart.write_rom(0, 0x0A);
            cart.write_ram(0xA000, marker);
            save.flush(&cart, 0).unwrap();
        }
        // Neither side generates a clock, so the ROM never overwrites its marker.
        dir.play(&["--save-state", "same.gb", "same.gb", "1"], true);
        assert_eq!(dir.battery("same.gb", 1), 0x42);
        assert_eq!(dir.battery("same.gb", 2), 0x99);
        assert_eq!(fs::read(dir.0.join("same.gb.ggsav")).unwrap(), b"solo");
        assert!(!dir.0.join("same.gb.ggstate").exists());
    }
}
