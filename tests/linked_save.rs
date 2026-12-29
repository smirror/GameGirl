use game_girl::cartridge::Cartridge;
use game_girl::link::step_linked;
use game_girl::save::{linked_snapshot_path, load_linked_snapshot, save_linked_snapshot};
use game_girl::{GameBoy, FRAME_M_CYCLES};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Slot(PathBuf);

impl Slot {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "gg_link_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("pair.gglink"))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

fn machine(data: u8, control: u8) -> GameBoy {
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x109].copy_from_slice(&[
        0x3e, data, 0xe0, 1, // SB
        0x3e, control, 0xe0, 2,    // SC
        0x76, // HALT keeps both sides stepping one cycle at a time
    ]);
    GameBoy::new(Cartridge::from_bytes(rom).unwrap())
}

fn pair() -> (GameBoy, GameBoy) {
    (machine(0xa4, 0x81), machine(0x3c, 0x80))
}

#[test]
fn restore_between_the_two_halves_of_the_last_edge() {
    let slot = Slot::new();
    let (mut a, mut b) = pair();
    while a.m_cycles() < 1024 {
        step_linked(&mut a, &mut b).unwrap();
    }
    assert_eq!(b.m_cycles(), 1023);
    assert_eq!(a.bus().read8(0xff02) & 0x80, 0);
    assert_eq!(b.bus().read8(0xff02) & 0x80, 0x80);
    save_linked_snapshot(&slot.0, &a, &b, true).unwrap();
    let expected = step_linked(&mut a, &mut b).unwrap();
    let (mut left, mut right) = pair();
    assert!(load_linked_snapshot(&slot.0, &mut left, &mut right).unwrap());
    assert_eq!(step_linked(&mut left, &mut right).unwrap(), expected);
    for (gb, original, data) in [(&left, &a, 0x3c), (&right, &b, 0xa4)] {
        assert_eq!(gb.bus().read8(0xff01), data);
        assert_eq!(gb.bus().read8(0xff0f) & 8, 8);
        assert_eq!(gb.save_state().unwrap(), original.save_state().unwrap());
    }

    assert!(load_linked_snapshot(&slot.0, &mut left, &mut right).unwrap());
    left.clear_link_timing();
    right.clear_link_timing();
    step_linked(&mut left, &mut right).unwrap();
    assert_eq!(right.bus().read8(0xff02) & 0x80, 0x80);
    save_linked_snapshot(&slot.0, &left, &right, false).unwrap();
    assert!(!load_linked_snapshot(&slot.0, &mut a, &mut b).unwrap());
}

#[test]
fn wrong_swapped_or_corrupt_slots_are_not_loaded_or_overwritten() {
    let slot = Slot::new();
    let (mut a, mut b) = pair();
    a.step().unwrap();
    b.step().unwrap();
    save_linked_snapshot(&slot.0, &a, &b, true).unwrap();
    let mut bytes = fs::read(&slot.0).unwrap();
    let (left, right) = pair();
    for (mut l, mut r) in [(right, left), (pair().0, machine(0xff, 0x80))] {
        assert!(load_linked_snapshot(&slot.0, &mut l, &mut r).is_err());
        assert_eq!((l.m_cycles(), r.m_cycles()), (0, 0));
        assert!(save_linked_snapshot(&slot.0, &l, &r, false).is_err());
        assert_eq!(fs::read(&slot.0).unwrap(), bytes);
    }
    let recovery = slot.0.with_extension("gglink.tmp");
    fs::write(&recovery, b"recover").unwrap();
    assert!(save_linked_snapshot(&slot.0, &a, &b, false).is_err());
    assert_eq!(fs::read(&recovery).unwrap(), b"recover");
    fs::remove_file(recovery).unwrap();
    bytes[8] ^= 1;
    fs::write(&slot.0, &bytes).unwrap();
    let (mut left, mut right) = pair();
    assert!(load_linked_snapshot(&slot.0, &mut left, &mut right).is_err());
    assert_eq!((left.m_cycles(), right.m_cycles()), (0, 0));
    assert!(save_linked_snapshot(&slot.0, &left, &right, true).is_err());
    assert_eq!(fs::read(&slot.0).unwrap(), bytes);
}

#[test]
fn slot_name_and_clock_limit() {
    let slot = Slot::new();
    let (mut a, b) = pair();
    let path = linked_snapshot_path("first.gb".as_ref(), &b);
    let hash = path
        .to_str()
        .unwrap()
        .strip_prefix("first.gb.")
        .unwrap()
        .strip_suffix(".gglink")
        .unwrap();
    assert_eq!(hash.len(), 16);
    assert!(u64::from_str_radix(hash, 16).is_ok());
    while a.base_m_cycles() < FRAME_M_CYCLES - 1 {
        a.step().unwrap();
    }
    save_linked_snapshot(&slot.0, &a, &b, false).unwrap();
    a.step().unwrap();
    assert!(save_linked_snapshot(&slot.0, &a, &b, false).is_err());
}
