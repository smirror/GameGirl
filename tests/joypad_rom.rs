use game_girl::cartridge::load_cartridge_file;
use game_girl::{Button, GameBoy, FRAME_M_CYCLES};

fn advance(gb: &mut GameBoy, periods: u64) {
    let target = gb.m_cycles() + periods * FRAME_M_CYCLES;
    while gb.m_cycles() < target {
        gb.step().unwrap();
    }
}

fn pad_test() -> GameBoy {
    let mut gb = GameBoy::new(load_cartridge_file("roms/joypad/joypad.gb").unwrap());
    advance(&mut gb, 8);
    assert_eq!(gb.bus().read8(0xFF40), 0xF3);
    assert_eq!(gb.bus().read8(0xFF00), 0xCF);
    assert_eq!(gb.bus().read8(0xC000), 0);
    assert_eq!(gb.bus().read8(0xC001), 0);
    // The separator at Window line 3 has an eight-pixel margin on both sides.
    assert_eq!(gb.frame()[107][8..152], [2; 144]);
    assert_eq!((gb.frame()[107][7], gb.frame()[107][152]), (0, 0));
    gb
}

#[test]
fn rom_inverts_only_the_corresponding_keycap_then_restores_it() {
    use Button::*;
    let mut gb = pad_test();
    let idle = *gb.frame();
    for (i, (key, x, y)) in [
        (Right, 48, 64),
        (Left, 16, 64),
        (Up, 32, 48),
        (Down, 32, 80),
        (A, 128, 56),
        (B, 96, 72),
        (Select, 40, 120),
        (Start, 112, 120),
    ]
    .into_iter()
    .enumerate()
    {
        gb.set_button(key, true);
        assert_eq!(gb.bus().read8(0xFF0F) & 0x10, 0x10);
        // HALT -> Joypad vector -> increment the ROM's ISR counter. The
        // input snapshot and OAM don't change until the next VBlank ISR.
        advance(&mut gb, 2);
        assert_eq!(gb.bus().read8(0xC001), i as u8 + 1);
        assert_eq!(gb.bus().read8(0xC000), 1 << i);
        let mut expected = idle;
        for row in &mut expected[y..y + 8] {
            for pixel in &mut row[x..x + 8] {
                *pixel = 3 - *pixel;
            }
        }
        assert!(
            gb.frame() == &expected,
            "{key:?} did not invert its 8x8 keycap"
        );
        gb.set_button(key, false);
        advance(&mut gb, 2);
        assert_eq!(gb.bus().read8(0xC001), i as u8 + 1);
        assert_eq!(gb.bus().read8(0xC000), 0);
        assert!(gb.frame() == &idle, "{key:?} stuck after release");
    }
}

#[test]
fn rom_polls_both_rows_even_if_a_shared_line_has_no_second_edge() {
    let mut gb = pad_test();
    gb.set_button(Button::Right, true);
    advance(&mut gb, 2);
    gb.set_button(Button::A, true);
    advance(&mut gb, 2);
    assert_eq!(gb.bus().read8(0xC000), 0x11);
    assert_eq!(gb.bus().read8(0xC001), 1);
    gb.set_button(Button::Right, false);
    advance(&mut gb, 2);
    assert_eq!(gb.bus().read8(0xC000), 0x10);
    assert_eq!(gb.bus().read8(0xC001), 1);
}
