use game_girl::cartridge::Cartridge;
use game_girl::save::{load_snapshot, save_snapshot, BatterySave};
use game_girl::GameBoy;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "game_girl_battery_{}_{id}_{serial}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn cartridge(kind: u8) -> Cartridge {
    let mut bytes = vec![0; 0x8000];
    bytes[0x147] = kind;
    bytes[0x149] = match kind {
        0x06 | 0x0F => 0,
        0x1B | 0xFC => 4,
        0x1E => 5,
        _ => 3,
    };
    Cartridge::from_bytes(bytes).unwrap()
}

fn set_clock(cart: &mut Cartridge, registers: [u8; 5]) {
    for (i, byte) in registers.into_iter().enumerate() {
        cart.write_rom(0x4000, 8 + i as u8);
        cart.write_ram(0xA000, byte);
    }
}

fn clock(cart: &mut Cartridge) -> [u8; 5] {
    cart.write_rom(0, 0x0A);
    cart.write_rom(0x6000, 0);
    cart.write_rom(0x6000, 1);
    std::array::from_fn(|i| {
        cart.write_rom(0x4000, 8 + i as u8);
        cart.read_ram(0xBFFF)
    })
}

fn markers(dir: &Path, first_boot: bool) {
    for kind in [0x03, 0x06, 0x0F, 0x10, 0x13, 0x1B, 0x1E, 0xFC] {
        let path = dir.join(format!("{kind:02x}.sav"));
        let mut cart = cartridge(kind);
        assert!(cart.has_battery());
        let mut save =
            BatterySave::load(&path, &mut cart, if first_boot { 100 } else { 102 }).unwrap();
        assert_eq!(path.exists(), !first_boot);
        assert!(!cart.rumble_on());
        cart.write_rom(0, 0x0A);
        if kind != 0x0F {
            // Use a non-default RAM bank wherever possible, including MBC1 mode 1.
            cart.write_rom(0x6000, 1);
            cart.write_rom(
                0x4000,
                if matches!(kind, 0x1B | 0x1E | 0xFC) {
                    15
                } else {
                    3
                },
            );
            if first_boot {
                cart.write_ram(0xBFFF, 0xAD);
            } else {
                let expected = if kind == 6 { 0xFD } else { 0xAD };
                assert_eq!(cart.read_ram(0xBFFF), expected, "{kind:02x}");
                if kind != 6 {
                    cart.write_rom(0x4000, 0);
                    assert_eq!(cart.read_ram(0xBFFF), 0);
                }
            }
        }
        if matches!(kind, 0x0F | 0x10) {
            if first_boot {
                // Save live time, not a stale snapshot.
                assert_eq!(clock(&mut cart), [0; 5]);
                set_clock(&mut cart, [59, 59, 23, 255, 1]);
            } else {
                assert_eq!(clock(&mut cart), [1, 0, 0, 0, 0x80]);
            }
        }
        if first_boot {
            save.flush(&cart, 100).unwrap();
        }
    }
}

#[test]
fn battery_roundtrips_between_processes() {
    const DIR: &str = "GAME_GIRL_BATTERY_TEST_DIR";
    if let Some(dir) = env::var_os(DIR) {
        markers(
            Path::new(&dir),
            env::var("GAME_GIRL_BOOT").unwrap() == "first",
        );
        return;
    }
    let dir = TempDir::new();
    for boot in ["first", "second"] {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", "battery_roundtrips_between_processes"])
            .env(DIR, &dir.0)
            .env("GAME_GIRL_BOOT", boot)
            .output()
            .unwrap();
        assert!(output.status.success(), "{boot}: {output:?}");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 8);
    }
}

#[test]
fn offline_elapsed_halt_backwards_clock_and_subsecond_phase() {
    let dir = TempDir::new();
    let path = dir.0.join("clock.sav");
    let mut cart = cartridge(0x10);
    let mut save = BatterySave::load(&path, &mut cart, 0).unwrap();
    cart.write_rom(0, 0x0A);
    set_clock(&mut cart, [58, 59, 23, 255, 0]);
    for _ in 0..1_048_575 {
        cart.tick();
    }
    save.flush(&cart, 500).unwrap();
    for now in [100, 500] {
        let mut restored = cartridge(0x10);
        BatterySave::load(&path, &mut restored, now).unwrap();
        assert_eq!(clock(&mut restored), [58, 59, 23, 255, 0]);
        restored.tick();
        assert_eq!(clock(&mut restored), [59, 59, 23, 255, 0]);
    }
    BatterySave::load(&path, &mut cart, 502 + 512 * 86_400).unwrap();
    assert_eq!(clock(&mut cart), [0, 0, 0, 0, 0x81]);
    set_clock(&mut cart, [31, 7, 14, 5, 0x40]);
    save.flush(&cart, 1000).unwrap();
    let mut restored = cartridge(0x10);
    BatterySave::load(&path, &mut restored, u64::MAX).unwrap();
    assert_eq!(clock(&mut restored), [31, 7, 14, 5, 0x40]);
}

#[test]
fn rejects_wrong_rom_raw_truncated_oversize_and_corrupt_without_mutation() {
    let dir = TempDir::new();
    let path = dir.0.join("game.sav");
    let mut cart = cartridge(0x10);
    let mut save = BatterySave::load(&path, &mut cart, 10).unwrap();
    save.flush(&cart, 10).unwrap();
    let good = fs::read(&path).unwrap();
    let mut other = vec![0; 0x8000];
    other[0x147] = 0x10;
    other[0x149] = 3;
    other[0x500] = 1;
    let mut wrong_game = Cartridge::from_bytes(other).unwrap();
    assert!(BatterySave::load(&path, &mut wrong_game, 20).is_err());
    assert!(save.flush(&wrong_game, 20).is_err());
    assert_eq!(fs::read(&path).unwrap(), good);
    cart.write_rom(0, 0x0A);
    cart.write_ram(0xA000, 0x34);
    let mut corrupt = good.clone();
    corrupt[20] ^= 1;
    for bad in [
        vec![],
        vec![0xFA; 32768],
        vec![0; good.len()],
        good[..good.len() - 1].to_vec(),
        vec![0; good.len() + 1],
        corrupt,
    ] {
        fs::write(&path, &bad).unwrap();
        assert_eq!(
            BatterySave::load(&path, &mut cart, 30).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(cart.read_ram(0xA000), 0x34);
        assert!(save.flush(&cart, 30).is_err());
        assert_eq!(fs::read(&path).unwrap(), bad);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
}

#[test]
fn snapshot_replacement_checks_the_slot_and_preserves_recovery_files() {
    let dir = TempDir::new();
    let slot = dir.0.join("test.gb.ggstate");
    let tmp = dir.0.join("test.gb.ggstate.tmp");
    let mut gb = GameBoy::new(cartridge(0x03));
    assert_eq!(
        load_snapshot(&slot, &mut gb).unwrap_err().kind(),
        ErrorKind::NotFound
    );
    save_snapshot(&slot, &gb).unwrap();
    let original = fs::read(&slot).unwrap();
    gb.step().unwrap();
    fs::write(&tmp, b"recover me").unwrap();
    assert_eq!(
        save_snapshot(&slot, &gb).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&tmp).unwrap(), b"recover me");
    assert!(fs::read(&slot).unwrap() == original);
    fs::remove_file(&tmp).unwrap();
    save_snapshot(&slot, &gb).unwrap();
    let saved = gb.save_state().unwrap();
    assert!(saved != original);
    let other = GameBoy::new(cartridge(0x06));
    assert!(save_snapshot(&slot, &other).is_err());
    assert!(!tmp.exists());
    gb.step().unwrap();
    load_snapshot(&slot, &mut gb).unwrap();
    assert!(gb.save_state().unwrap() == saved);
}

#[test]
fn no_battery_failed_write_and_stale_handle_never_clobber_files() {
    let dir = TempDir::new();
    let path = dir.0.join("cart.sav");
    for kind in [0, 1, 2, 5, 0x11, 0x12, 0x19, 0x1A, 0x1C, 0x1D] {
        assert!(BatterySave::load(&path, &mut cartridge(kind), 0).is_err());
    }
    let mut cart = cartridge(6);
    let mut save = BatterySave::load(&path, &mut cart, 0).unwrap();
    let mut stale = BatterySave::load(&path, &mut cart, 0).unwrap();
    save.flush(&cart, 0).unwrap();
    let good = fs::read(&path).unwrap();
    cart.write_rom(0, 10);
    cart.write_ram(0xA000, 9);
    assert!(stale.flush(&cart, 0).is_err());
    let tmp = dir.0.join("cart.sav.tmp");
    fs::write(&tmp, b"unrelated").unwrap();
    assert!(save.flush(&cart, 0).is_err());
    assert_eq!(fs::read(&tmp).unwrap(), b"unrelated");
    assert_eq!(fs::read(&path).unwrap(), good);
    fs::remove_file(tmp).unwrap();
    save.flush(&cart, 0).unwrap();
    assert_ne!(fs::read(&path).unwrap(), good);
}
