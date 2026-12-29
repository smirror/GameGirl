use game_girl::cartridge::Cartridge;
use game_girl::link::{step_linked, LinkedStep, Printer};
use game_girl::GameBoy;

const INTERNAL: u8 = 0x81;
const EXTERNAL: u8 = 0x80;

// The ROM, not the host, starts each transfer, polls SC.7 and records SB and
// IF in successive WRAM pairs. IE remains zero so IF.3 stays observable.
fn diagnostic(bytes: &[u8], control: u8) -> GameBoy {
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]); // JP $0150
    let mut code = vec![0x21, 0x00, 0xC0]; // LD HL,$C000
    if control == EXTERNAL {
        code.push(0x00); // Offset the two polling loops by one M-cycle.
    }
    for &byte in bytes {
        code.extend_from_slice(&[
            0xAF, 0xE0, 0x0F, // XOR A; LDH (IF),A
            0x3E, byte, 0xE0, 0x01, // LD A,byte; LDH (SB),A
            0x3E, control, 0xE0, 0x02, // LD A,control; LDH (SC),A
            0xF0, 0x02, 0xE6, 0x80, 0x20, 0xFA, // LDH A,(SC); AND $80; JR NZ,-6
            0xF0, 0x01, 0x22, // LDH A,(SB); LD (HL+),A
            0xF0, 0x0F, 0x22, // LDH A,(IF); LD (HL+),A
        ]);
    }
    code.push(0x76); // HALT
    rom[0x150..0x150 + code.len()].copy_from_slice(&code);
    GameBoy::new(Cartridge::from_bytes(rom).unwrap())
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
