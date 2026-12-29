use super::*;
use crate::cartridge::Cartridge;

fn machine(code: &[u8]) -> (Cpu, Bus) {
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x100 + code.len()].copy_from_slice(code);
    (
        Cpu::after_boot(1),
        Bus::new(Cartridge::from_bytes(rom).unwrap()),
    )
}

fn step(cpu: &mut Cpu, bus: &mut Bus, cycles: u64) {
    let start = bus.m_cycles;
    cpu.step(bus).unwrap();
    assert_eq!(bus.m_cycles - start, cycles);
}

#[test]
fn every_ld_r8_encoding_updates_only_its_destination() {
    for dst in 0..8 {
        for src in 0..=8 {
            if (dst, src) == (6, 6) {
                continue; // HALT
            }
            let opcode = if src == 8 {
                0x06 | dst << 3
            } else {
                0x40 | dst << 3 | src
            };
            let (mut cpu, mut bus) = machine(&[opcode, 9]);
            cpu.regs = [1, 2, 3, 4, 0xC0, 5];
            cpu.a = 8;
            bus.write8(0xC005, 7);
            let mut expected = [1, 2, 3, 4, 0xC0, 5, 7, 8, 9];
            expected[usize::from(dst)] = expected[usize::from(src)];
            step(
                &mut cpu,
                &mut bus,
                1 + u64::from(src == 8) + u64::from(dst == 6 || src == 6),
            );
            assert_eq!(cpu.regs, expected[..6]);
            assert_eq!(
                (bus.read8(0xC005), cpu.a, cpu.f),
                (expected[6], expected[7], 0xB0)
            );
            assert_eq!(cpu.pc, 0x101 + u16::from(src == 8));
        }
    }
}

#[test]
fn alu_sources_share_flags_and_only_memory_or_immediates_cost_a_read() {
    // A, input, carry in, expected AF. Cases include carry/borrow beyond FF.
    for (op, a, value, carry, af) in [
        (0, 0xFF, 1, C, 0x00B0),
        (1, 0x0F, 0, C, 0x1020),
        (2, 0, 1, C, 0xFF70),
        (3, 0, 0xFF, C, 0x00F0),
        (4, 0xF0, 0x0F, C, 0x00A0),
        (5, 0x5A, 0x5A, C, 0x0080),
        (6, 0xF0, 0x0F, C, 0xFF00),
        (7, 0x10, 1, C, 0x1060),
    ] {
        for (base, cycles) in [(0x80, 1), (0x86, 2), (0xC6, 2)] {
            let (mut cpu, mut bus) = machine(&[base | op << 3, value]);
            cpu.a = a;
            cpu.f = carry | N | H | Z;
            cpu.regs[0] = value;
            cpu.set_pair(2, 0xC000);
            bus.write8(0xC000, value);
            step(&mut cpu, &mut bus, cycles);
            assert_eq!(cpu.af(), af);
        }
    }
}

#[test]
fn inc_dec_preserve_carry_and_word_operations_preserve_flags() {
    for carry in [0, C] {
        for (op, input, result, flags) in [
            (0x34, 0xFF, 0, Z | H),
            (0x34, 0x0F, 0x10, H),
            (0x35, 0, 0xFF, N | H),
            (0x35, 1, 0, Z | N),
        ] {
            let (mut cpu, mut bus) = machine(&[op, 0x03, 0x0B]);
            cpu.f = carry;
            cpu.set_pair(2, 0xC000);
            cpu.set_pair(0, 0xFFFF);
            bus.write8(0xC000, input);
            step(&mut cpu, &mut bus, 3);
            assert_eq!((bus.read8(0xC000), cpu.f), (result, flags | carry));
            step(&mut cpu, &mut bus, 2);
            assert_eq!((cpu.bc(), cpu.f), (0, flags | carry));
            step(&mut cpu, &mut bus, 2);
            assert_eq!((cpu.bc(), cpu.f), (0xFFFF, flags | carry));
        }
    }
}

#[test]
fn word_add_preserves_zero_but_sp_displacement_uses_low_byte_flags() {
    let (mut cpu, mut bus) = machine(&[0x09, 0xF8, 0xFE, 0xE8, 0xFF]);
    cpu.sp = 1;
    cpu.set_pair(2, 0xFFFF);
    cpu.set_pair(0, 1);
    step(&mut cpu, &mut bus, 2);
    assert_eq!((cpu.hl(), cpu.f), (0, Z | H | C));
    step(&mut cpu, &mut bus, 3);
    assert_eq!((cpu.hl(), cpu.sp, cpu.f), (0xFFFF, 1, 0));
    step(&mut cpu, &mut bus, 4);
    assert_eq!((cpu.sp, cpu.f), (0, H | C));
}

#[test]
fn cb_cycle_cost_and_bit_operations_cover_all_targets() {
    for op in 0u8..=255 {
        let (mut cpu, mut bus) = machine(&[0xCB, op]);
        cpu.set_pair(2, 0xC000);
        cpu.f = N | C;
        let target = op & 7;
        let group = op >> 6;
        let bit = (op >> 3) & 7;
        let input = 0xA5;
        cpu.write_r8(&mut bus, target, input);
        let cycles = match (target, group) {
            (6, 1) => 3,
            (6, _) => 4,
            _ => 2,
        };
        step(&mut cpu, &mut bus, cycles);
        let (result, flags) = match group {
            0 => (
                [0x4B, 0xD2, 0x4B, 0xD2, 0x4A, 0xD2, 0x5A, 0x52][usize::from(bit)],
                if bit == 6 { 0 } else { C },
            ),
            1 => (input, C | H | if input & (1 << bit) == 0 { Z } else { 0 }),
            2 => (input & !(1 << bit), N | C),
            _ => (input | (1 << bit), N | C),
        };
        assert_eq!(
            (cpu.read_r8(&mut bus, target), cpu.f),
            (result, flags),
            "CB {op:02X}"
        );
        assert_eq!(cpu.pc, 0x102);
    }
}

#[test]
fn zero_flag_distinguishes_accumulator_and_cb_rotates() {
    for op in 0..4 {
        let (mut cpu, mut bus) = machine(&[0x07 | (op << 3), 0xCB, 0x07 | (op << 3)]);
        cpu.set_af(0);
        step(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.af(), 0);
        step(&mut cpu, &mut bus, 2);
        assert_eq!(cpu.af(), 0x80);
    }
}

#[test]
fn decimal_adjust_handles_both_addition_and_subtraction() {
    for (a, f, expected) in [
        (0x9A, 0, 0x0090),
        (0x0F, N | H, 0x0940),
        (0xFF, N | H | C, 0x9950),
    ] {
        let (mut cpu, mut bus) = machine(&[0x27]);
        cpu.a = a;
        cpu.f = f;
        step(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.af(), expected);
    }
}

#[test]
fn conditional_displacements_calls_and_returns_charge_only_the_taken_path() {
    for (cc, flag) in [(0, 0), (8, Z), (16, 0), (24, C)] {
        for take in [false, true] {
            let f = if take { flag } else { flag ^ (Z | C) };
            let (mut cpu, mut bus) = machine(&[0x20 | cc, 0xFC]);
            cpu.f = f;
            step(&mut cpu, &mut bus, if take { 3 } else { 2 });
            assert_eq!(cpu.pc, if take { 0xFE } else { 0x102 });

            let (mut cpu, mut bus) = machine(&[0xC4 | cc, 0x05, 1, 0, 0, 0xC0 | cc]);
            cpu.f = f;
            step(&mut cpu, &mut bus, if take { 6 } else { 3 });
            if take {
                assert_eq!((cpu.pc, cpu.sp), (0x105, 0xFFFC));
                assert_eq!((bus.read8(0xFFFC), bus.read8(0xFFFD)), (3, 1));
            } else {
                assert_eq!((cpu.pc, cpu.sp), (0x103, 0xFFFE));
                cpu.pc = 0x105;
            }
            step(&mut cpu, &mut bus, if take { 5 } else { 2 });
            assert_eq!(cpu.pc, if take { 0x103 } else { 0x106 });
            assert_eq!(cpu.sp, 0xFFFE);
        }
    }
}

#[test]
fn push_pop_mask_f_and_restart_pushes_the_next_pc() {
    for vector in (0..=0x38).step_by(8) {
        let (mut cpu, mut bus) = machine(&[0xD5, 0xF1, 0xC7 | vector]);
        cpu.set_pair(1, 0x42FF);
        step(&mut cpu, &mut bus, 4);
        assert_eq!((bus.read8(cpu.sp), bus.read8(cpu.sp + 1)), (0xFF, 0x42));
        step(&mut cpu, &mut bus, 3);
        assert_eq!((cpu.af(), cpu.sp), (0x42F0, 0xFFFE));
        step(&mut cpu, &mut bus, 4);
        assert_eq!((cpu.pc, cpu.sp), (u16::from(vector), 0xFFFC));
        assert_eq!((bus.read8(cpu.sp), bus.read8(cpu.sp + 1)), (3, 1));
    }
}

#[test]
fn ei_waits_one_instruction_then_services_only_the_highest_enabled_request() {
    for bit in 0..5 {
        let (mut cpu, mut bus) = machine(&[0xFB, 0x01, 0x34, 0x12, 0]);
        bus.write8(0xFFFF, 0xFF << bit);
        bus.write8(0xFF0F, 0xFF);
        step(&mut cpu, &mut bus, 1);
        assert!(!cpu.ime());
        step(&mut cpu, &mut bus, 3);
        assert!(cpu.ime());
        assert_eq!(cpu.bc(), 0x1234);
        step(&mut cpu, &mut bus, 5);
        assert!(!cpu.ime());
        assert_eq!((cpu.pc, cpu.sp), (0x40 + bit * 8, 0xFFFC));
        assert_eq!((bus.read8(0xFFFC), bus.read8(0xFFFD)), (4, 1));
        assert_eq!(bus.read8(0xFF0F), !(1u8 << bit));
        assert_eq!(bus.read8(0xFFFF), 0xFF << bit);
        bus.write8(0xC000, 0xD9); // RETI restores IME immediately.
        cpu.pc = 0xC000;
        step(&mut cpu, &mut bus, 4);
        assert_eq!((cpu.pc, cpu.sp, cpu.ime()), (0x104, 0xFFFE, true));
    }
}

#[test]
fn interrupt_priority_can_change_during_dispatch_but_not_after_the_push() {
    for (warmup, vector, remaining) in [(2, 0x50, 0x10), (0, 0x60, 0x04)] {
        let (mut cpu, mut bus) = machine(&[]);
        cpu.ime = true;
        bus.write8(0xFFFF, 0x14); // Timer and Joypad
        bus.write8(0xFF0F, 0x10);
        bus.write8(0xFF04, 0);
        bus.write8(0xFF05, 0xFF);
        bus.write8(0xFF07, 5);
        // The timer requests its interrupt on dispatch cycle 3 or 5.
        for _ in 0..warmup {
            bus.idle();
        }
        step(&mut cpu, &mut bus, 5);
        assert_eq!((cpu.pc, cpu.sp, cpu.ime()), (vector, 0xFFFC, false));
        assert_eq!(bus.pending_interrupts(), remaining);
    }
}

#[test]
fn stop_with_a_selected_button_held_is_halt_or_a_one_byte_nop() {
    for pending in [false, true] {
        let (mut cpu, mut bus) = machine(&[0x10, 0]);
        bus.set_button(crate::Button::A, true);
        if pending {
            bus.write8(0xFFFF, 0x10);
        }
        step(&mut cpu, &mut bus, 1);
        assert!(!cpu.stopped());
        assert_eq!(cpu.halted(), !pending);
        assert_eq!(cpu.pc, if pending { 0x101 } else { 0x102 });
        assert_eq!(bus.read8(0xFF04), 0xAB);
    }
}

#[test]
fn enabled_irq_alone_neither_blocks_stop_nor_wakes_it() {
    let (mut cpu, mut bus) = machine(&[0x10, 0x3E, 9]);
    bus.write8(0xFFFF, 1); // VBlank already pending, IME off.
    step(&mut cpu, &mut bus, 1);
    step(&mut cpu, &mut bus, 1);
    assert!(cpu.stopped());
    assert_eq!(cpu.pc, 0x101);
    bus.set_button(crate::Button::Down, true);
    step(&mut cpu, &mut bus, 2);
    assert_eq!((cpu.a, cpu.pc), (9, 0x103));
    assert_eq!(bus.pending_interrupts(), 1);
}

#[test]
fn di_cancels_pending_ei_and_repeated_ei_does_not_postpone_it() {
    for (next, enabled) in [(0xF3, false), (0xFB, true)] {
        let (mut cpu, mut bus) = machine(&[0xFB, next, 0]);
        bus.write8(0xFFFF, 1);
        bus.write8(0xFF0F, 1);
        step(&mut cpu, &mut bus, 1);
        step(&mut cpu, &mut bus, 1);
        assert_eq!(cpu.ime(), enabled);
        step(&mut cpu, &mut bus, if enabled { 5 } else { 1 });
        assert_eq!(cpu.pc, if enabled { 0x40 } else { 0x103 });
    }
}

#[test]
fn masked_halt_waits_then_wakes_without_acknowledgement_when_ime_is_off() {
    let (mut cpu, mut bus) = machine(&[0x76, 0x3E, 9]);
    bus.write8(0xFF0F, 4);
    step(&mut cpu, &mut bus, 1);
    step(&mut cpu, &mut bus, 1);
    assert!(cpu.halted());
    assert_eq!(cpu.pc, 0x101);
    bus.write8(0xFFFF, 4);
    step(&mut cpu, &mut bus, 2);
    assert_eq!((cpu.a, cpu.pc, cpu.halted()), (9, 0x103, false));
    assert_eq!(bus.pending_interrupts(), 4);
}

#[test]
fn already_pending_request_suppresses_one_fetch_increment_instead_of_halting() {
    let (mut cpu, mut bus) = machine(&[0x76, 0x3E, 0]);
    bus.write8(0xFFFF, 4);
    bus.write8(0xFF0F, 4);
    step(&mut cpu, &mut bus, 1);
    assert!(!cpu.halted());
    step(&mut cpu, &mut bus, 2);
    assert_eq!((cpu.a, cpu.pc), (0x3E, 0x102));
    step(&mut cpu, &mut bus, 1);
    assert_eq!(cpu.pc, 0x103);
}
