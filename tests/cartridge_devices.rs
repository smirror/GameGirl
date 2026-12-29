use game_girl::cartridge::Cartridge;
use game_girl::GameBoy;

// Tiny diagnostic ROMs: run from the fixed ROM window, recording reads in WRAM.
#[derive(Default)]
struct Program(Vec<u8>);

impl Program {
    fn write(&mut self, address: u16, value: u8) {
        self.0.extend([0x3E, value, 0xEA]); // LD A,d8; LD [a16],A
        self.0.extend(address.to_le_bytes());
    }

    fn sample(&mut self, address: u16, slot: u8) {
        self.0.push(0xFA); // LD A,[a16]; LD [C000+slot],A
        self.0.extend(address.to_le_bytes());
        self.0.extend([0xEA, slot, 0xC0]);
    }

    fn end(&self) -> u16 {
        0x150 + self.0.len() as u16
    }

    fn cartridge(&self, kind: u8, ram: u8) -> Cartridge {
        let mut rom = vec![0; 0x8000];
        rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 1]);
        rom[0x147] = kind;
        rom[0x149] = ram;
        rom[0x150..usize::from(self.end())].copy_from_slice(&self.0);
        Cartridge::from_bytes(rom).unwrap()
    }
}

fn run_to(gb: &mut GameBoy, pc: u16, limit: u64) {
    while gb.cpu().pc != pc {
        assert!(gb.m_cycles() < limit, "stuck at {:04X}", gb.cpu().pc);
        gb.step().unwrap();
    }
}

#[test]
fn mbc3_rom_latches_midnight_wrap_and_clears_sticky_carry() {
    let mut rom = Program::default();
    rom.write(0, 10);
    rom.write(0x4000, 3);
    rom.write(0xA000, 0xA5);
    for (reg, value) in [(12, 0x41), (11, 255), (10, 23), (9, 59), (8, 59)] {
        rom.write(0x4000, reg);
        rom.write(0xA000, value);
    }
    rom.write(0x6000, 0);
    rom.write(0x6000, 1);
    rom.write(0x4000, 12);
    rom.write(0xA000, 1); // resume without clearing day bit 8
    for _ in 0..3 {
        // LD BC,FFFF; DEC BC; LD A,B; OR C; JR NZ,-5. Total delay ~1.31 s.
        rom.0
            .extend([0x01, 0xFF, 0xFF, 0x0B, 0x78, 0xB1, 0x20, 0xFB]);
    }
    rom.write(0x4000, 8);
    rom.write(0x6000, 1); // no preceding zero: old snapshot
    rom.sample(0xBFFF, 0);
    rom.write(0x6000, 0);
    rom.write(0x6000, 1);
    for i in 0..5 {
        rom.write(0x4000, 8 + i);
        rom.sample(0xA000, 1 + i);
    }
    rom.write(0xA000, 0x40); // clear carry, halt
    rom.write(0x6000, 0);
    rom.write(0x6000, 1);
    rom.sample(0xA000, 6);
    rom.write(0x4000, 3);
    rom.sample(0xA000, 7);
    let mut gb = GameBoy::new(rom.cartridge(0x10, 3));
    run_to(&mut gb, rom.end(), 1_400_000);
    let result = std::array::from_fn(|i| gb.bus().read8(0xC000 + i as u16));
    assert_eq!(result, [59, 0, 0, 0, 0, 0x80, 0x40, 0xA5]);
}

#[test]
fn rumble_rom_drives_motor_instead_of_ram_bank_bit_three() {
    let mut rom = Program::default();
    rom.write(0, 10);
    rom.write(0x4000, 3);
    rom.write(0xA000, 0xAB);
    rom.write(0x4000, 11);
    let motor = rom.end();
    rom.sample(0xA000, 0);
    rom.write(0x4000, 3);
    rom.sample(0xA000, 1);
    for (kind, on, high_bank, low_bank) in [
        (0x1B, false, 0, 0xAB),
        (0x1C, true, 0xFF, 0xFF),
        (0x1D, true, 0xAB, 0xAB),
        (0x1E, true, 0xAB, 0xAB),
    ] {
        let mut gb = GameBoy::new(rom.cartridge(kind, 4));
        assert!(!gb.bus().cartridge().rumble_on());
        run_to(&mut gb, motor, 100);
        assert_eq!(gb.bus().cartridge().rumble_on(), on);
        run_to(&mut gb, rom.end(), 100);
        assert!(!gb.bus().cartridge().rumble_on());
        assert_eq!(gb.bus().read8(0xC000), high_bank);
        assert_eq!(gb.bus().read8(0xC001), low_bank);
    }
}

#[test]
fn camera_rom_programs_matrix_polls_trigger_and_reads_captured_tiles() {
    let mut rom = Program::default();
    rom.write(0x4000, 0x1F); // register writes work even with RAM disabled
    for i in 0..16 {
        for (j, threshold) in [64, 128, 192].into_iter().enumerate() {
            // A different threshold at x=0, y=1 tests the 4x4 repeat.
            let value = if i == 4 && j == 0 { 0 } else { threshold };
            rom.write(0xA006 + 3 * i + j as u16, value);
        }
    }
    rom.write(0xA080, 0xFD);
    rom.sample(0xA000, 0);
    rom.sample(0xA006, 1);
    rom.0.extend([0xFA, 0, 0xA0, 0xE6, 1, 0x20, 0xF9]); // wait for busy to clear
    rom.sample(0xA000, 2);
    rom.write(0x4000, 0);
    rom.sample(0xA100, 3);
    rom.sample(0xA101, 4);
    let mut cart = rom.cartridge(0xFC, 4);
    let mut frame = std::array::from_fn(|i| [0, 64, 128, 192][i % 4]);
    frame[128 * 112 - 1] = 0;
    cart.set_camera_frame(&frame);
    let mut gb = GameBoy::new(cart);
    run_to(&mut gb, rom.end(), 34_000);
    let result = std::array::from_fn(|i| gb.bus().read8(0xC000 + i as u16));
    assert_eq!(result, [5, 0, 4, 0xAA, 0xCC]);
    for row in 0..14 * 16 * 8 {
        let address = 0xA100 + row * 2;
        let expected = match row {
            1791 => (0xAB, 0xCD), // last pixel of last tile black
            _ if row % 4 == 1 => (0x22, 0xCC),
            _ => (0xAA, 0xCC),
        };
        assert_eq!(
            (gb.bus().read8(address), gb.bus().read8(address + 1)),
            expected,
            "{address:04x}"
        );
    }
}
