use game_girl::cartridge::Cartridge;
use game_girl::link::{step_linked, LinkedStep, Printer};
use game_girl::GameBoy;

const INTERNAL: u8 = 0x81;
const EXTERNAL: u8 = 0x80;

// The ROM, not the host, starts each transfer, polls SC.7 and records SB and
// IF in successive WRAM pairs. IE remains zero so IF.3 stays observable.
fn diagnostic(bytes: &[u8], control: u8) -> GameBoy {
    GameBoy::new(program(bytes, control, &[], false))
}

const DOUBLE: [u8; 6] = [0x3E, 1, 0xE0, 0x4D, 0x10, 0]; // KEY1; STOP

fn program(bytes: &[u8], control: u8, startup: &[u8], gdma: bool) -> Cartridge {
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]); // JP $0150
    let mut code = startup.to_vec();
    code.extend([0x21, 0x00, 0xC0]); // LD HL,$C000
    if control == EXTERNAL {
        code.push(0x00); // Offset the two polling loops by one M-cycle.
    }
    for &byte in bytes {
        code.extend_from_slice(&[
            0xAF, 0xE0, 0x0F, // XOR A; LDH (IF),A
            0x3E, byte, 0xE0, 0x01, // LD A,byte; LDH (SB),A
            0x3E, control, 0xE0, 0x02, // LD A,control; LDH (SC),A
        ]);
        if gdma {
            // Copy 128 blocks from ROM to VRAM while the serial port is active.
            for (reg, value) in [(0x51, 0x40), (0x52, 0), (0x53, 0), (0x54, 0), (0x55, 0x7F)] {
                code.extend([0x3E, value, 0xE0, reg]);
            }
        }
        code.extend_from_slice(&[
            0xF0, 0x02, 0xE6, 0x80, 0x20, 0xFA, // LDH A,(SC); AND $80; JR NZ,-6
            0xF0, 0x01, 0x22, // LDH A,(SB); LD (HL+),A
            0xF0, 0x0F, 0x22, // LDH A,(IF); LD (HL+),A
        ]);
    }
    code.push(0x76); // HALT
    rom[0x150..0x150 + code.len()].copy_from_slice(&code);
    Cartridge::from_bytes(rom).unwrap()
}

fn check_received(gb: &GameBoy, expected: &[u8]) {
    assert!(gb.cpu().halted(), "ROM timed out waiting for SC.7");
    assert_eq!(gb.bus().read8(0xFF02) & 0x80, 0);
    assert_eq!(gb.bus().read8(0xFF0F) & 8, 8);
    for (i, &byte) in expected.iter().enumerate() {
        let addr = 0xC000 + i as u16 * 2;
        assert_eq!(gb.bus().read8(addr), byte, "SB for byte {i}");
        assert_eq!(gb.bus().read8(addr + 1) & 8, 8, "IF.3 for byte {i}");
    }
}

#[test]
fn unplugged_input_is_high_but_supplies_no_clock() {
    let mut gb = diagnostic(&[0xA5], INTERNAL);
    let mut outgoing = 0;
    while gb.m_cycles() < 1200 {
        if let Some(bit) = gb.step().unwrap().serial_bit {
            outgoing = (outgoing << 1) | u8::from(bit);
        }
    }
    assert_eq!(outgoing, 0xA5);
    check_received(&gb, &[0xFF]);

    let mut gb = diagnostic(&[0x3C], EXTERNAL);
    while gb.m_cycles() < 2048 {
        assert_eq!(gb.step().unwrap().serial_bit, None);
    }
    assert_eq!(gb.bus().read8(0xFF01), 0x3C);
    assert_eq!(gb.bus().read8(0xFF02), 0xFE);
    assert_eq!(gb.bus().read8(0xFF0F) & 8, 0);
}

#[test]
fn connecting_two_external_ports_does_not_generate_edges() {
    let mut a = diagnostic(&[0xA5], EXTERNAL);
    let mut b = diagnostic(&[0x3C], EXTERNAL);
    while a.m_cycles().max(b.m_cycles()) < 2048 {
        match step_linked(&mut a, &mut b).unwrap() {
            LinkedStep::Left(step) | LinkedStep::Right(step) => assert_eq!(step.serial_bit, None),
        }
    }
    for gb in [&a, &b] {
        assert_eq!(gb.bus().read8(0xFF02), 0xFE);
        assert_eq!(gb.bus().read8(0xFF0F) & 8, 0);
    }
}

#[test]
fn either_machine_can_clock_the_exchange_on_eight_shared_edges() {
    for (left, right) in [(INTERNAL, EXTERNAL), (EXTERNAL, INTERNAL)] {
        let mut a = diagnostic(&[0xA5, 0x42], left);
        let mut b = diagnostic(&[0x3C, 0x99], right);
        let mut edges = [0; 2];
        while a.m_cycles().max(b.m_cycles()) < 2200 {
            let (gb, step, i) = match step_linked(&mut a, &mut b).unwrap() {
                LinkedStep::Left(step) => (&a, step, 0),
                LinkedStep::Right(step) => (&b, step, 1),
            };
            if let Some(bit) = step.serial_bit {
                edges[i] += 1;
                let edge = 128 * edges[i];
                assert!((edge..edge + step.m_cycles).contains(&gb.m_cycles()));
                if edges[i] == 1 {
                    assert_eq!(bit, i == 0);
                    assert_eq!(gb.bus().read8(0xFF01), [0x4A, 0x79][i]);
                }
                let complete = edges[i] % 8 == 0;
                assert_eq!(gb.bus().read8(0xFF02) & 0x80 == 0, complete);
                assert_eq!(gb.bus().read8(0xFF0F) & 8 != 0, complete);
            }
        }
        assert_eq!(edges, [16, 16]);
        check_received(&a, &[0x3C, 0x99]);
        check_received(&b, &[0xA5, 0x42]);
    }
}

#[test]
fn mixed_speed_peers_follow_the_clock_owner_in_either_direction() {
    for (fast_clock, slow_clock) in [(INTERNAL, EXTERNAL), (EXTERNAL, INTERNAL)] {
        let mut fast = GameBoy::new_cgb(program(&[0xA5, 0x42], fast_clock, &DOUBLE, false));
        // Wait for the other end's KEY1 preparation and 2,050-cycle STOP pause.
        let mut slow = GameBoy::new_dmg(program(&[0x3C, 0x99], slow_clock, &[0; 2056], false));
        let mut edges = [Vec::new(), Vec::new()];
        for _ in 0..30_000 {
            let (side, step, time) = match step_linked(&mut fast, &mut slow).unwrap() {
                LinkedStep::Left(s) => (0, s, fast.base_m_cycles()),
                LinkedStep::Right(s) => (1, s, slow.base_m_cycles()),
            };
            if step.serial_bit.is_some() {
                edges[side].push(time);
            }
        }
        assert!(fast.base_m_cycles().abs_diff(slow.base_m_cycles()) <= 1);
        for times in &edges {
            assert_eq!(times.len(), 16);
        }
        for (a, b) in edges[0].iter().zip(&edges[1]) {
            assert!(a.abs_diff(*b) <= 3, "edges at {a} and {b}");
        }
        let period = if fast_clock == INTERNAL { 64 } else { 128 };
        assert!(edges[0]
            .windows(2)
            .all(|pair| (pair[1] - pair[0]).abs_diff(period) <= 3));
        check_received(&fast, &[0x3C, 0x99]);
        check_received(&slow, &[0xA5, 0x42]);
    }
}

#[test]
fn long_gdma_exposes_every_serial_edge_and_resumes_mid_transfer() {
    for startup in [&[][..], &DOUBLE] {
        let mut gb = GameBoy::new_cgb(program(b"PASS\n", INTERNAL, startup, true));
        let mut bits = Vec::new();
        let mut resumed: Option<GameBoy> = None;
        while !gb.cpu().halted() && gb.m_cycles() < 20_000 {
            let step = gb.step().unwrap();
            bits.extend(step.serial_bit);
            if let Some(other) = &mut resumed {
                assert_eq!(other.step().unwrap(), step);
            } else if bits.len() == 1 && gb.bus().read8(0xFF55) < 0x80 {
                let mut other = GameBoy::new_cgb(program(b"PASS\n", INTERNAL, startup, true));
                other.load_state(&gb.save_state().unwrap()).unwrap();
                resumed = Some(other);
            }
        }
        assert_eq!(bits.len(), 40);
        for (byte, &expected) in bits.as_chunks::<8>().0.iter().zip(b"PASS\n") {
            assert_eq!(
                byte.iter().fold(0u8, |n, &bit| (n << 1) | u8::from(bit)),
                expected
            );
        }
        check_received(&gb, &[0xFF; 5]);
        assert_eq!(gb.bus().read8(0xFF55), 0xFF);
        assert!(gb.save_state().unwrap() == resumed.unwrap().save_state().unwrap());
    }
}

#[test]
fn linked_machines_exchange_data_through_gdma_stalls() {
    for (fast_clock, slow_clock) in [(INTERNAL, EXTERNAL), (EXTERNAL, INTERNAL)] {
        let mut fast = GameBoy::new_cgb(program(&[0xA5], fast_clock, &DOUBLE, true));
        let mut slow = GameBoy::new_cgb(program(&[0x3C], slow_clock, &[0; 2056], true));
        for _ in 0..5000 {
            step_linked(&mut slow, &mut fast).unwrap();
        }
        check_received(&fast, &[0x3C]);
        check_received(&slow, &[0xA5]);
    }
}

#[test]
fn printer_replies_shift_during_long_gdma() {
    let init = [0x88, 0x33, 1, 0, 0, 0, 1, 0, 0, 0];
    let mut gb = GameBoy::new_cgb(program(&init, INTERNAL, &[], true));
    let mut printer = Printer::default();
    while !gb.cpu().halted() && gb.m_cycles() < 12_000 {
        printer.step(&mut gb).unwrap();
    }
    check_received(&gb, &[0, 0, 0, 0, 0, 0, 0, 0, 0x81, 0]);
}

#[test]
fn printer_returns_alive_then_checksum_status_and_accepts_a_fresh_init() {
    let init = [0x88, 0x33, 1, 0, 0, 0, 1, 0, 0, 0];
    let mut bad = init;
    bad[7] = 1; // Incorrect high checksum byte.
    let mut gb = diagnostic(&[bad, init].concat(), INTERNAL);
    let mut printer = Printer::default();
    while gb.m_cycles() < 21 * 1024 && !gb.cpu().halted() {
        printer.step(&mut gb).unwrap();
    }
    let mut expected = [0; 20];
    expected[8..10].copy_from_slice(&[0x81, 0x01]);
    expected[18..20].copy_from_slice(&[0x81, 0x00]);
    check_received(&gb, &expected);
}

fn packet(command: u8, compression: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x88, 0x33, command, compression];
    bytes.extend((payload.len() as u16).to_le_bytes());
    bytes.extend_from_slice(payload);
    let sum = bytes[2..].iter().map(|&v| u32::from(v)).sum::<u32>() as u16;
    bytes.extend(sum.to_le_bytes());
    bytes.extend([0, 0]);
    bytes
}

fn exchange(printer: &mut Printer, packets: &[(Vec<u8>, u8)]) {
    let mut wire = Vec::new();
    let mut replies = Vec::new();
    for (bytes, status) in packets {
        wire.extend_from_slice(bytes);
        replies.resize(wire.len() - 2, 0);
        replies.extend([0x81, *status]);
    }
    let mut gb = diagnostic(&wire, INTERNAL);
    while !gb.cpu().halted() && gb.m_cycles() < wire.len() as u64 * 1100 {
        printer.step(&mut gb).unwrap();
    }
    check_received(&gb, &replies);
}

#[test]
fn printer_decodes_literal_and_repeat_runs_and_maps_the_print_palette() {
    // Literal first scanline, 14 solid bytes, then 129+129+46 blank bytes.
    let row = [1, 0x55, 0x33, 0x8C, 255, 0xFF, 0, 0xFF, 0, 0xAC, 0];
    let mut printer = Printer::default();
    exchange(
        &mut printer,
        &[
            (packet(1, 0, &[]), 0),
            (packet(4, 1, &row), 0),
            (packet(15, 0, &[]), 8),
            (packet(4, 0, &[]), 8),
            (packet(2, 0, &[1, 0x13, 0x1B, 0x40]), 8),
            (packet(15, 0, &[]), 6),
            (packet(15, 0, &[]), 4),
            (packet(1, 0, &[]), 0),
            // A second job cannot overwrite the pending image.
            (packet(4, 1, &row), 0),
            (packet(4, 0, &[]), 8),
            (packet(2, 0, &[1, 0, 0xE4, 0x40]), 0x10),
        ],
    );
    let page = printer.take_page().unwrap();
    assert_eq!((page.width, page.height), (160, 8));
    assert_eq!(&page.luma[..8], &[0, 85, 170, 255, 0, 85, 170, 255]);
    assert_eq!(
        &page.luma[160..169],
        &[255, 255, 255, 255, 255, 255, 255, 255, 0]
    );
    assert!(printer.take_page().is_none());
}

#[test]
fn printer_rejects_invalid_packets_without_mutating_or_printing_partial_data() {
    let mut printer = Printer::default();
    let print = packet(2, 0, &[1, 0, 0xE4, 0x40]);
    let mut bad_print = print.clone();
    bad_print[10] ^= 1;
    let mut bad_sum = packet(4, 0, &[0]);
    bad_sum[6] ^= 1;
    exchange(
        &mut printer,
        &[
            (packet(4, 0, &[0x80]), 0),
            (packet(4, 0, &[]), 0x10), // incomplete tile row
            (bad_sum, 1),
            (packet(4, 2, &[0]), 0x10),
            (packet(4, 1, &[0x80, 5, 0x80]), 0x10), // missing repeat value
            (packet(4, 1, &[2, 1, 2]), 0x10),       // short literal
            (packet(4, 1, &[0xFF; 10]), 0x10),      // expands to 645 bytes
            (packet(4, 0, &[0; 319]), 8),
            (print.clone(), 0x10), // missing EOF
            (packet(4, 0, &[]), 8),
            (bad_print, 1),
            (packet(2, 0, &[1, 0, 0xE4]), 0x10),
            (packet(2, 0, &[1, 0, 0xE4, 0x80]), 0x10),
            (packet(2, 0, &[0, 0, 0xE4, 0x40]), 8), // feed only
            (packet(15, 0, &[1]), 0x10),
        ],
    );
    assert!(printer.take_page().is_none());
    exchange(&mut printer, &[(print, 8)]);
    let page = printer.take_page().unwrap();
    assert_eq!(page.luma[0], 170);
    assert!(page.luma[1..].iter().all(|&p| p == 255));
}

#[test]
fn printer_bounds_packets_and_total_image_size_and_resynchronizes() {
    let mut printer = Printer::default();
    let mut oversized = [0xFF; 641];
    oversized[4..14].copy_from_slice(&packet(1, 0, &[])); // embedded magic
    let band = packet(4, 1, &[0xFE, 0xFF].repeat(5)); // 5 x 128 bytes
    let mut packets = vec![(packet(4, 0, &oversized), 0x10), (band.clone(), 0)];
    packets.extend(vec![(band.clone(), 8); 11]);
    packets.extend([
        (band, 0x10), // 13 bands would exceed 8 KiB
        (packet(4, 1, &[0xFE, 255, 0xFE, 255, 0xBE, 255]), 8),
        (packet(4, 0, &[]), 8),
        (packet(2, 0, &[1, 0, 0xE4, 0x40]), 8),
    ]);
    exchange(&mut printer, &packets);
    let page = printer.take_page().unwrap();
    assert_eq!((page.width, page.height), (160, 200));
    assert!(page.luma.iter().all(|&p| p == 0));
}
