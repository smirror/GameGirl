//! Small, self-contained SM83 diagnostics; no boot ROM or game assets required.
use game_girl::bus::Bus;
use game_girl::cartridge::Cartridge;
use game_girl::{GameBoy, AUDIO_SAMPLE_RATE, FRAME_M_CYCLES};

fn cartridge(flag: u8, code: &[u8]) -> Cartridge {
    let mut bytes = vec![0; 0x8000];
    bytes[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 1]);
    bytes[0x143] = flag;
    bytes[0x150..0x150 + code.len()].copy_from_slice(code);
    for i in 0..64 {
        bytes[0x6000 + i] = i as u8 + 1;
    }
    Cartridge::from_bytes(bytes).unwrap()
}

fn write(code: &mut Vec<u8>, addr: u16, value: u8) {
    let [lo, hi] = addr.to_le_bytes();
    code.extend([0x3E, value, 0xEA, lo, hi]); // LD A,d8; LD (a16),A
}

fn run(code: &[u8]) -> GameBoy {
    let mut gb = GameBoy::new(cartridge(0xC0, code));
    let end = 0x150 + code.len() as u16;
    for _ in 0..=code.len() {
        gb.step().unwrap();
        if gb.cpu().pc == end {
            return gb;
        }
    }
    panic!(
        "diagnostic stopped at {:04X}, expected {end:04X}",
        gb.cpu().pc
    );
}

#[test]
fn header_and_explicit_overrides_select_registers_and_ports_together() {
    for flag in [0x80, 0xC0] {
        let gb = GameBoy::new(cartridge(flag, &[]));
        let cpu = gb.cpu();
        assert_eq!(
            (cpu.af(), cpu.bc(), cpu.de(), cpu.hl()),
            (0x1180, 0, 0xFF56, 13)
        );
        assert_eq!(gb.bus().read8(0xFF4D), 0x7E);
        assert!(gb.color_frame().is_some());
    }
    assert!(GameBoy::new_cgb(cartridge(0, &[])).color_frame().is_some());
    for gb in [
        GameBoy::new(cartridge(0, &[])),
        GameBoy::new_dmg(cartridge(0x80, &[])),
    ] {
        assert_eq!(gb.cpu().a, 1);
        assert!(gb.color_frame().is_none());
        for addr in [0xFF4D, 0xFF4F, 0xFF55, 0xFF68, 0xFF69, 0xFF6B, 0xFF70] {
            assert_eq!(gb.bus().read8(addr), 0xFF);
        }
    }
}

#[test]
fn banked_wram_echo_and_vram_are_isolated() {
    let mut bus = Bus::new(cartridge(0x80, &[]));
    bus.write8(0xC100, 0xCA);
    for bank in 1..8 {
        bus.write8(0xFF70, bank);
        bus.write8(0xF100, 0x30 + bank);
    }
    for bank in 0..8 {
        bus.write8(0xFF70, 0xF8 | bank);
        assert_eq!(bus.read8(0xFF70), 0xF8 | bank);
        assert_eq!(bus.read8(0xD100), 0x30 + bank.max(1));
        assert_eq!(bus.read8(0xE100), 0xCA);
    }
    bus.write8(0x9FFF, 0xBE);
    bus.write8(0xFF4F, 0xFF);
    assert_eq!(bus.read8(0x9FFF), 0);
    bus.write8(0x9FFF, 0xEF);
    bus.write8(0xFF4F, 0);
    assert_eq!(bus.read8(0xFF4F), 0xFE);
    assert_eq!(bus.read8(0x9FFF), 0xBE);
    bus.write8(0xFF4F, 1);
    assert_eq!(bus.read8(0x9FFF), 0xEF);
}

#[test]
fn palette_indices_wrap_independently_and_advance_even_when_blocked() {
    let mut code = vec![];
    write(&mut code, 0xFF68, 0xBF);
    write(&mut code, 0xFF69, 0x12);
    write(&mut code, 0xFF69, 0x34);
    write(&mut code, 0xFF6A, 0x80);
    write(&mut code, 0xFF6B, 0x56);
    // Mode 3 blocks writes to the data, not the index.
    let gb = run(&code);
    assert_eq!(gb.bus().read8(0xFF41) & 3, 3);
    assert_eq!(gb.bus().read8(0xFF68), 0xC1);
    assert_eq!(gb.bus().read8(0xFF6A), 0xC1);
    // Even the previously written byte reads as FF until HBlank.
    write(&mut code, 0xFF68, 0xBF);
    code.extend([0xF0, 0x69]);
    let gb = run(&code);
    assert_eq!(gb.cpu().a, 0xFF);
    assert_eq!(gb.bus().read8(0xFF68), 0xFF);
    write(&mut code, 0xFF6A, 0);
    code.extend([0; 28]);
    let gb = run(&code);
    assert_eq!(gb.bus().read8(0xFF41) & 3, 0);
    assert_eq!(gb.bus().read8(0xFF69), 0x12);
    assert_eq!(gb.bus().read8(0xFF6B), 0xFF);
}

fn palette(code: &mut Vec<u8>, port: u16, index: u8, value: u16) {
    write(code, port, 0x80 | (index * 2));
    for byte in value.to_le_bytes() {
        write(code, port + 1, byte);
    }
}

fn render(mut code: Vec<u8>, lcdc: u8) -> GameBoy {
    write(&mut code, 0xFF40, lcdc);
    code.push(0x76); // HALT while the LCD draws.
    let mut gb = run(&code);
    for _ in 0..FRAME_M_CYCLES {
        if gb.step().unwrap().frame_ready {
            return gb;
        }
    }
    panic!("missing CGB VBlank");
}

#[test]
fn background_and_window_read_independent_attributes_even_with_master_priority_off() {
    let mut code = vec![];
    write(&mut code, 0xFF40, 0);
    palette(&mut code, 0xFF68, 13, 0x801F); // palette 3, color 1, bit 15 ignored
    palette(&mut code, 0xFF68, 30, 0x7C00); // palette 7, color 2
    write(&mut code, 0xFF4B, 15); // WX - 7 = 8
    write(&mut code, 0x9800, 1);
    write(&mut code, 0x9C00, 2);
    write(&mut code, 0x8021, 0x80);
    write(&mut code, 0xFF4F, 1);
    write(&mut code, 0x801E, 1); // bottom-right pixel of bank 1, tile 1
    write(&mut code, 0x9800, 0x6B); // X/Y flip, bank 1, palette 3
    write(&mut code, 0x9C00, 7);
    let gb = render(code, 0xF0);
    let frame = gb.color_frame().unwrap();
    assert_eq!((frame[0][0], frame[0][8]), (0x001F, 0x7C00));
    assert_eq!(
        (frame[0][7], frame[1][0], frame[1][8]),
        (0x7FFF, 0x7FFF, 0x7FFF)
    );
}

fn sprite_line(lcdc: u8, bg: u8, obj: u8, opri: u8) -> [u16; 160] {
    let mut code = vec![];
    write(&mut code, 0xFF40, 0);
    write(&mut code, 0xFF6C, opri);
    palette(&mut code, 0xFF68, 1, 0x001F);
    palette(&mut code, 0xFF6A, 9, 0x03E0);
    palette(&mut code, 0xFF6A, 6, 0x7C00);
    write(&mut code, 0x8000, 0xEF); // index 0 at x=3
    write(&mut code, 0x8021, 0xFF);
    write(&mut code, 0xFF4F, 1);
    write(&mut code, 0x8010, 0xDF); // first OBJ transparent at x=4
    write(&mut code, 0x9800, bg);
    for (i, byte) in [16, 10, 1, 0x0A | obj, 16, 8, 2, 1].into_iter().enumerate() {
        write(&mut code, 0xFE00 + i as u16, byte);
    }
    render(code, lcdc).color_frame().unwrap()[0]
}

#[test]
fn object_order_transparency_and_both_priority_flags_resolve_before_palette_lookup() {
    let (red, green, blue) = (0x001F, 0x03E0, 0x7C00);
    assert_eq!(&sprite_line(0x93, 0, 0, 0)[2..5], &[green, green, blue]);
    assert_eq!(&sprite_line(0x93, 0, 0, 1)[2..5], &[blue; 3]);
    assert_eq!(&sprite_line(0x93, 0x80, 0, 0)[2..5], &[red, green, red]);
    assert_eq!(&sprite_line(0x93, 0, 0x80, 0)[2..5], &[red, green, blue]);
    assert_eq!(
        &sprite_line(0x92, 0x80, 0x80, 0)[2..5],
        &[green, green, blue]
    );
}

const SWITCH: [u8; 6] = [0x3E, 1, 0xE0, 0x4D, 0x10, 0]; // prepare KEY1; STOP

fn dma_setup() -> Vec<u8> {
    let mut code = vec![];
    write(&mut code, 0xFF40, 0);
    write(&mut code, 0xFF4F, 1);
    for (addr, value) in [
        (0xFF51, 0x60),
        (0xFF52, 0x0F),
        (0xFF53, 0xE1),
        (0xFF54, 0x0F),
    ] {
        write(&mut code, addr, value);
    }
    code
}

#[test]
fn gdma_masks_addresses_and_charges_eight_base_cycles_per_block_at_both_speeds() {
    for speed in [1, 2] {
        let mut code = dma_setup();
        if speed == 2 {
            code.extend(SWITCH);
        }
        let before = run(&code);
        write(&mut code, 0xFF55, 1);
        let gb = run(&code);
        assert_eq!(gb.m_cycles() - before.m_cycles(), 6 + 16 * speed);
        assert_eq!(gb.base_m_cycles() - before.base_m_cycles(), 6 / speed + 16);
        assert_eq!(gb.bus().read8(0xFF55), 0xFF);
        for i in 0..32 {
            assert_eq!(gb.bus().read8(0x8100 + i), i as u8 + 1);
        }
        write(&mut code, 0xFF4F, 0);
        assert_eq!(run(&code).bus().read8(0x8100), 0);
    }
}

#[test]
fn hdma_transfers_once_per_visible_hblank_and_can_be_cancelled() {
    let mut code = dma_setup();
    write(&mut code, 0xFF40, 0x91);
    write(&mut code, 0xFF55, 0x82); // three blocks
    code.extend([0; 56]); // dot 248, just before HBlank
    let mut gb = run(&code);
    assert_eq!(gb.bus().read8(0xFF55), 2);
    assert_eq!(gb.step().unwrap().m_cycles, 9); // NOP + transfer
    assert_eq!(gb.bus().read8(0xFF55), 1);
    assert_eq!(gb.bus().read8(0x810F), 16);
    assert_eq!(gb.bus().read8(0x8110), 0);
    for _ in 0..106 {
        gb.step().unwrap();
    }
    assert_eq!(gb.bus().read8(0xFF55), 0);
    assert_eq!(gb.bus().read8(0x811F), 32);
    for _ in 0..106 {
        gb.step().unwrap();
    }
    assert_eq!(gb.bus().read8(0xFF55), 0xFF);
    assert_eq!(gb.bus().read8(0x812F), 48);
    write(&mut code, 0xFF55, 0);
    code.extend([0; 114]);
    let gb = run(&code);
    assert_eq!(gb.bus().read8(0xFF55), 0x81);
    assert_eq!(gb.bus().read8(0x8110), 0);
}

#[test]
fn hdma_waits_through_vblank_and_uses_the_selected_wram_bank() {
    let mut code = dma_setup();
    write(&mut code, 0xFF70, 6);
    write(&mut code, 0xD000, 0x5A);
    write(&mut code, 0xFF51, 0xD0);
    write(&mut code, 0xFF40, 0x91);
    code.extend([0; 144 * 114]); // NOP to VBlank
    write(&mut code, 0xFF55, 0x80);
    let mut gb = run(&code);
    assert_eq!(gb.bus().read8(0xFF44), 144);
    for _ in 6..10 * 114 {
        gb.step().unwrap();
    }
    assert_eq!(gb.bus().read8(0xFF44), 0);
    assert_eq!(gb.bus().read8(0xFF55), 0);
    assert_eq!(gb.bus().read8(0x8100), 0);
    for _ in 0..63 {
        gb.step().unwrap();
    }
    assert_eq!(gb.bus().read8(0xFF55), 0xFF);
    assert_eq!(gb.bus().read8(0x8100), 0x5A);
}

#[test]
fn double_speed_doubles_div_and_tima_but_not_scanlines_pcm_or_apu_length() {
    let mut code = SWITCH.to_vec();
    let switched = run(&code);
    assert_eq!(switched.bus().read8(0xFF4D), 0xFE);
    assert_eq!(switched.bus().read8(0xFF04), 0);
    assert!(!switched.cpu().stopped());
    write(&mut code, 0xFF07, 5);
    write(&mut code, 0xFF11, 0x3F); // length 1
    write(&mut code, 0xFF14, 0xC0);
    code.push(0x76);
    let mut gb = run(&code);
    let start = gb.m_cycles();
    let ly = gb.bus().read8(0xFF44);
    let tima = gb.bus().read8(0xFF05);
    for _ in 0..228 {
        gb.step().unwrap();
    }
    assert_eq!(gb.m_cycles() - start, 228);
    assert_eq!(gb.bus().read8(0xFF44), ly + 1);
    assert_eq!(gb.bus().read8(0xFF05), tima + 57);
    while gb.m_cycles() - switched.m_cycles() < 4095 {
        gb.step().unwrap();
    }
    assert_eq!(gb.bus().read8(0xFF26) & 1, 1);
    gb.step().unwrap();
    assert_eq!(gb.bus().read8(0xFF26) & 1, 0);
    assert_eq!(gb.bus().read8(0xFF04), 64);
    assert_eq!(gb.base_m_cycles() - switched.base_m_cycles(), 2048);
    let mut audio = vec![];
    gb.drain_audio(&mut audio);
    assert_eq!(
        audio.len() as u64 / 2,
        gb.base_m_cycles() * u64::from(AUDIO_SAMPLE_RATE) / 1_048_576
    );
}

#[test]
fn speed_round_trip_preserves_elapsed_time_and_unprepared_stop_still_waits() {
    let mut code = SWITCH.to_vec();
    code.push(0); // leave a half-cycle before switching back
    code.extend(SWITCH);
    code.extend([0x10, 0]);
    let mut gb = run(&code);
    assert!(gb.cpu().stopped());
    assert_eq!(gb.bus().read8(0xFF4D), 0x7E);
    let first = run(&SWITCH);
    assert_eq!(first.base_m_cycles(), first.m_cycles());
    assert_eq!(
        gb.base_m_cycles(),
        first.base_m_cycles() + (gb.m_cycles() - first.m_cycles() - 1) / 2 + 1
    );
    let before = gb.base_m_cycles();
    gb.step().unwrap();
    assert_eq!(gb.base_m_cycles(), before + 1);
    assert_eq!(gb.bus().read8(0xFF04), 0);
}
