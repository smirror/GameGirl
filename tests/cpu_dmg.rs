use game_girl::cartridge::Cartridge;
use game_girl::{Button, GameBoy};

fn diagnostic(code: &[u8]) -> GameBoy {
    let mut bytes = vec![0; 0x8000];
    bytes[0x60] = 0xD9; // Joypad ISR: RETI
    bytes[0x100..0x100 + code.len()].copy_from_slice(code);
    GameBoy::new(Cartridge::from_bytes(bytes).unwrap())
}

#[test]
fn stop_waits_for_a_selected_key_even_with_ie_off_and_stale_joypad_if() {
    let mut gb = diagnostic(&[
        0x3E, 0x10, 0xE0, 0x00, // select buttons, not directions
        0x10, 0x00, // STOP
        0xF0, 0x00, 0xEA, 0x00, 0xC0, // copy P1 to WRAM after wake
    ]);
    gb.set_button(Button::B, true);
    gb.set_button(Button::B, false);
    assert_eq!(gb.bus().read8(0xFF0F) & 0x10, 0x10);
    for cycles in [2, 3, 1] {
        assert_eq!(gb.step().unwrap().m_cycles, cycles);
    }
    assert!(gb.cpu().stopped());
    assert!(!gb.cpu().halted());
    assert_eq!(gb.cpu().pc, 0x106);
    assert_eq!(gb.bus().read8(0xFF04), 0);
    let ly = gb.bus().read8(0xFF44);
    gb.set_button(Button::Right, true);
    for _ in 0..256 {
        assert_eq!(gb.step().unwrap().m_cycles, 1);
    }
    assert!(gb.cpu().stopped());
    assert_eq!(gb.cpu().pc, 0x106);
    assert_eq!(gb.bus().read8(0xFF04), 0);
    assert_eq!(gb.bus().read8(0xFF44), ly);
    gb.set_button(Button::A, true);
    assert_eq!(gb.step().unwrap().m_cycles, 3);
    assert!(!gb.cpu().stopped());
    assert_eq!(gb.step().unwrap().m_cycles, 4);
    assert_eq!(gb.bus().read8(0xC000), 0xDE);
    assert_eq!(gb.bus().read8(0xFF0F) & 0x10, 0x10);
}

#[test]
fn joypad_interrupt_on_wake_returns_past_stop_padding() {
    let mut gb = diagnostic(&[
        0x3E, 0x10, 0xE0, 0xFF, // enable joypad interrupt
        0xFB, 0x10, 0x00, // EI; STOP
    ]);
    for _ in 0..4 {
        gb.step().unwrap();
    }
    assert!(gb.cpu().stopped() && gb.cpu().ime());
    gb.set_button(Button::Start, true);
    assert_eq!(gb.step().unwrap().m_cycles, 5);
    assert!(!gb.cpu().stopped() && !gb.cpu().ime());
    assert_eq!(gb.cpu().pc, 0x60);
    assert_eq!((gb.bus().read8(0xFFFC), gb.bus().read8(0xFFFD)), (7, 1));
    assert_eq!(gb.bus().read8(0xFF0F) & 0x10, 0);
    assert_eq!(gb.step().unwrap().m_cycles, 4);
    assert_eq!(
        (gb.cpu().pc, gb.cpu().sp, gb.cpu().ime()),
        (0x107, 0xFFFE, true)
    );
}
