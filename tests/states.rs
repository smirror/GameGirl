use game_girl::cartridge::Cartridge;
use game_girl::state::MAX_STATE_BYTES;
use game_girl::{Button, GameBoy, FRAME_M_CYCLES};

// A diagnostic in the fixed ROM window, with plenty of unused ROM to check
// that snapshots contain neither the image nor a history of executed code.
fn rom(kind: u8, program: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0; 1024 * 1024];
    bytes[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 1]);
    bytes[0x147..0x14A].copy_from_slice(&[kind, 5, 4]);
    bytes[0x150..0x150 + program.len()].copy_from_slice(program);
    bytes[0x8000] = 0xA5;
    bytes
}

fn cart(bytes: &[u8]) -> Cartridge {
    Cartridge::from_bytes(bytes.to_vec()).unwrap()
}

fn run_until(gb: &mut GameBoy, cycle: u64) {
    while gb.m_cycles() < cycle {
        gb.step().unwrap();
    }
}

fn audio(gb: &mut GameBoy) -> Vec<i16> {
    let mut out = Vec::new();
    gb.drain_audio(&mut out);
    out
}

fn restore(gb: &GameBoy, target: &mut GameBoy) {
    let state = gb.save_state().unwrap();
    assert!(state.len() < MAX_STATE_BYTES);
    target.load_state(&state).unwrap();
    assert_eq!(target.cpu(), gb.cpu());
    assert_eq!(target.m_cycles(), gb.m_cycles());
    assert_eq!(target.base_m_cycles(), gb.base_m_cycles());
    assert!(target.frame() == gb.frame());
    assert!(target.color_frame() == gb.color_frame());
    assert!(target.save_state().unwrap() == state);
}

#[test]
fn dmg_partial_dma_serial_lcd_and_oscillators_continue_in_lockstep() {
    let mut code = Vec::new();
    for (port, value) in [
        (0x10, 0x19),
        (0x12, 0xA2),
        (0x13, 0xED),
        (0x14, 0x83), // sweep
        (0x17, 0x85),
        (0x19, 0x87), // pulse 2
        (0x30, 0xA5),
        (0x1A, 0x80),
        (0x1C, 0x20),
        (0x1E, 0x87), // wave
        (0x21, 0xF3),
        (0x22, 0x19),
        (0x23, 0x80), // noise
        (0x25, 0xFF),
        (0x05, 0xFD),
        (0x06, 0xF0),
        (0x07, 5), // timer
        (0x01, 0x53),
        (0x02, 0x81),
        (0x46, 0x80), // SB/SC, VRAM -> OAM
    ] {
        code.extend([0x3E, value, 0xE0, port]);
    }
    code.extend([
        0x21, 0, 0xC0, // HL=C000
        0x34, 0x7E, 0xE0, 0x47, // INC (HL); LD A,(HL); LDH (BGP),A
        0xF0, 0, 0xEA, 1, 0xC0, // mirror P1 into C001
        0x18, 0xF5, // loop
    ]);
    let bytes = rom(0, &code);
    let mut gb = GameBoy::new_dmg(cart(&bytes));
    let mut other = GameBoy::new_cgb(cart(&bytes));
    gb.set_button(Button::A, true);
    run_until(&mut gb, 150);
    assert_eq!(gb.bus().read8(0xFF01), 0xA7); // exactly one edge
    assert_eq!(gb.bus().read8(0xFF46), 0x80);
    restore(&gb, &mut other);
    let queued = audio(&mut gb);
    assert!(!queued.is_empty());
    assert_eq!(audio(&mut other), queued);
    let mut bits = 0;
    let mut frames = 0;
    while gb.m_cycles() < FRAME_M_CYCLES * 3 {
        let step = gb.step().unwrap();
        assert_eq!(other.step().unwrap(), step);
        assert_eq!(gb.cpu(), other.cpu());
        bits += u8::from(step.serial_bit.is_some());
        if step.frame_ready {
            frames += 1;
            assert!(gb.frame() == other.frame());
            assert!(gb.frame().iter().flatten().any(|&x| x != 0));
            gb.set_button(Button::A, false);
            other.set_button(Button::A, false);
        }
    }
    assert_eq!((bits, frames), (7, 3));
    let samples = audio(&mut gb);
    assert!(samples.iter().any(|&v| v != 0));
    assert_eq!(audio(&mut other), samples);
    assert!(gb.save_state().unwrap() == other.save_state().unwrap());
    run_until(&mut gb, FRAME_M_CYCLES * 4 + 9000);
    restore(&gb, &mut other); // nonblank front and partially drawn back buffers
}

#[test]
fn forced_cgb_keeps_double_speed_banked_ram_and_in_flight_hblank_dma() {
    let bytes = rom(
        0,
        &[
            0xAF, 0xE0, 0x40, // turn off LCD
            0x3E, 1, 0xE0, 0x4D, 0x10, 0, // KEY1, STOP
            0x3E, 0x80, 0xE0, 0x68, 0x3E, 0x1F, 0xE0, 0x69, 0xAF, 0xE0, 0x69, // red
            0x3E, 5, 0xE0, 0x70, 0x3E, 0x52, 0xEA, 0, 0xD0, // WRAM bank 5
            0x3E, 0xD0, 0xE0, 0x51, 0x3E, 0x10, 0xE0, 0x53, // D000 -> 9000
            0x3E, 0x91, 0xE0, 0x40, 0x3E, 0x9F, 0xE0, 0x55, // 32 blocks
            0x18, 0xFE,
        ],
    );
    let mut gb = GameBoy::new_cgb(cart(&bytes));
    let mut other = GameBoy::new(cart(&bytes));
    run_until(&mut gb, 3300);
    assert!(gb.bus().read8(0xFF55) < 31);
    assert!(gb.m_cycles() > gb.base_m_cycles());
    restore(&gb, &mut other);
    assert_eq!(other.bus().read8(0xD000), 0x52);
    for machine in [&mut gb, &mut other] {
        run_until(machine, FRAME_M_CYCLES * 5);
        assert_eq!(machine.bus().read8(0xFF55), 0xFF);
        assert_eq!(machine.color_frame().unwrap()[0][0], 0x1F);
    }
    assert!(gb.save_state().unwrap() == other.save_state().unwrap());
    restore(&gb, &mut GameBoy::new_dmg(cart(&bytes)));
}

#[test]
fn restores_mapper_registers_ram_rumble_and_latched_rtc_without_wall_time() {
    for kind in [0x03, 0x06, 0x10, 0x1E] {
        let bytes = rom(kind, &[0x18, 0xFE]);
        let mut board = cart(&bytes);
        board.write_rom(0, 10);
        board.write_rom(0x2100, 2);
        board.write_rom(0x4000, if kind == 0x1E { 11 } else { 0 });
        board.write_ram(0xA000, 0xAB);
        if kind == 0x10 {
            board.write_rom(0x4000, 8);
            board.write_ram(0xA000, 57);
            board.write_rom(0x6000, 0);
            board.write_rom(0x6000, 1);
            board.write_ram(0xA000, 9); // live seconds differ from latched seconds
            board.write_rom(0x6000, 0);
        }
        let mut gb = GameBoy::new(board);
        run_until(&mut gb, 9000);
        let mut other = GameBoy::new(cart(&bytes));
        restore(&gb, &mut other);
        assert_eq!(other.bus().read8(0x4000), 0xA5);
        assert_eq!(other.bus().cartridge().rumble_on(), kind == 0x1E);
        assert_eq!(
            other.bus().read8(0xA000),
            match kind {
                0x06 => 0xFB,
                0x10 => 57,
                _ => 0xAB,
            }
        );
    }
}

#[test]
fn camera_mid_exposure_and_full_audio_queue_fit_the_limit() {
    let bytes = rom(0xFC, &[0x18, 0xFE]);
    let mut board = cart(&bytes);
    board.set_camera_frame(&[0x55; 128 * 112]);
    board.write_rom(0x4000, 0x10);
    board.write_ram(0xA002, 0x20); // long exposure
    board.write_ram(0xA006, 0x60);
    board.write_ram(0xA000, 1);
    let mut gb = GameBoy::new_cgb(board);
    let mut other = GameBoy::new(cart(&bytes));
    run_until(&mut gb, 100_000);
    assert_eq!(gb.bus().read8(0xA000), 1);
    restore(&gb, &mut other);
    for machine in [&mut gb, &mut other] {
        assert_eq!(audio(machine).len(), 4096 * 2);
        run_until(machine, 170_000);
        assert_eq!(machine.bus().read8(0xA000), 0);
    }
    assert!(gb.save_state().unwrap() == other.save_state().unwrap());
}

fn reseal(bytes: &mut [u8]) {
    // Deliberately construct internally invalid v1 payloads with valid checksums.
    let (body, check) = bytes.split_at_mut(bytes.len() - 8);
    let hash = body.iter().fold(0xcbf29ce484222325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    check.copy_from_slice(&hash.to_le_bytes());
}

#[test]
fn untrusted_bytes_are_rejected_without_changing_the_live_machine() {
    let mut bytes = rom(0, &[0x18, 0xFE]);
    let snapshot = GameBoy::new(cart(&bytes)).save_state().unwrap();
    assert_eq!(&snapshot[..8], b"GGSTATE\x01");
    let mut live = GameBoy::new_cgb(cart(&bytes));
    live.set_button(Button::Left, true);
    run_until(&mut live, 847);
    let before = live.save_state().unwrap();
    let mut reject = |bad: &[u8]| {
        assert!(live.load_state(bad).is_err());
        assert!(live.save_state().unwrap() == before);
    };
    for n in [0, 7, 16, snapshot.len() / 2, snapshot.len() - 1] {
        reject(&snapshot[..n]);
    }
    reject(&vec![0; MAX_STATE_BYTES + 1]);
    bytes[0x90000] = 1; // outside the header and both mapped windows
    reject(&GameBoy::new(cart(&bytes)).save_state().unwrap());
    let mut damaged = snapshot.clone();
    damaged[500] ^= 1;
    reject(&damaged);
    // V1 offsets for a plain DMG board with no RAM or pending events.
    let sprite_count = 17 + 17 + 1 + 0x2000 + 0x2000 + 160 + 10 + 40;
    let dot = sprite_count + 8 + 1 + 2 * 160 * 144 + 6;
    let queue = snapshot.len() - 8 - 295 - 8;
    for (index, value) in [
        (0, 0),
        (7, 2),
        (16, 2), // magic, version, model
        (22, 1),
        (29, 2), // F low bits, noncanonical IME
        (sprite_count, 11),
        (dot, 1),          // unsafe sprite slice, unaligned LCD clock
        (queue + 7, 0x80), // huge PCM frame count
    ] {
        let mut bad = snapshot.clone();
        bad[index] = value;
        reseal(&mut bad);
        reject(&bad);
    }
    // Enabled wave channel with DAC on but no timer to count down.
    let mut bad = snapshot.clone();
    let wave = dot + 4 + 2 + 2 * 8;
    bad[wave] = 0x80;
    bad[wave + 7] = 1;
    reseal(&mut bad);
    reject(&bad);
    // Matching CPU and base clocks, but no room for a host frame deadline.
    let clocks = snapshot.len() - 8 - 3 - 16;
    let mut bad = snapshot.clone();
    bad[clocks..clocks + 16].fill(0xFF);
    reseal(&mut bad);
    reject(&bad);
    // CGB registers are the final 8 bytes of the body.
    for (offset, value) in [(2, 8), (3, 1), (6, 0x20)] {
        let mut bad = before.clone();
        bad[before.len() - 16 + offset] = value;
        reseal(&mut bad);
        reject(&bad);
    }
    for n in [snapshot.len() - 1, snapshot.len() + 1] {
        let mut bad = snapshot.clone();
        bad.resize(n, 0);
        reseal(&mut bad);
        reject(&bad);
    }
}
