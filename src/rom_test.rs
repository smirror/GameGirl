//! Host-side protocol for the small serial diagnostic ROMs, not a universal
//! pass/fail detector for blargg, mooneye, or interactive games.
use game_girl::GameBoy;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Explicit,
    UnexpectedSignal([u8; 5]),
    Unsupported(u8),
    Timeout,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Explicit => write!(f, "FAIL"),
            Self::UnexpectedSignal(bytes) => write!(f, "unexpected serial signal {bytes:02X?}"),
            Self::Unsupported(opcode) => write!(f, "unsupported opcode 0x{opcode:02X}"),
            Self::Timeout => write!(f, "timeout"),
        }
    }
}

pub fn run(gb: &mut GameBoy, limit: u64) -> Result<(), Failure> {
    let mut signal = [0; 5];
    for byte in &mut signal {
        *byte = read_byte(gb, limit)?;
    }
    match &signal {
        b"PASS\n" => Ok(()),
        b"FAIL\n" => Err(Failure::Explicit),
        _ => Err(Failure::UnexpectedSignal(signal)),
    }
}

fn read_byte(gb: &mut GameBoy, limit: u64) -> Result<u8, Failure> {
    let mut byte = 0;
    let mut bits = 0;
    while gb.m_cycles() < limit {
        let step = gb
            .step()
            .map_err(|error| Failure::Unsupported(error.opcode))?;
        // Budget is checked at instruction boundaries. A late PASS must not win.
        if gb.m_cycles() > limit {
            break;
        }
        if let Some(bit) = step.serial_bit {
            byte = (byte << 1) | u8::from(bit);
            bits += 1;
            if bits == 8 {
                return Ok(byte);
            }
        }
        // A new request may interrupt a partial byte. Observe the wire, not
        // the requested value: an interrupted transfer never sent that byte.
        if step.serial_start.is_some() {
            byte = 0;
            bits = 0;
        }
    }
    Err(Failure::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_girl::cartridge::{load_cartridge_file, Cartridge};
    use std::path::Path;

    // blargg uses text, not the five-byte protocol. Check the complete
    // transcript on the serial wire, including every individual subtest.
    fn check_blargg(name: &str, expected: &[u8], limit: u64) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("roms/blargg-gb-tests")
            .join(name)
            .join(format!("{name}.gb"));
        let mut gb = GameBoy::new(load_cartridge_file(path).unwrap());
        for (index, &byte) in expected.iter().enumerate() {
            let actual = read_byte(&mut gb, limit);
            assert_eq!(
                actual,
                Ok(byte),
                "{name} byte {index}, PC={:04X}, {} M-cycles",
                gb.cpu().pc,
                gb.m_cycles()
            );
        }
    }

    #[test]
    fn blargg_instr_timing() {
        check_blargg("instr_timing", b"instr_timing\n\n\nPassed\n", 1_000_000);
    }

    #[test]
    fn blargg_cpu_instrs() {
        check_blargg("cpu_instrs", b"cpu_instrs\n\n01:ok  02:ok  03:ok  04:ok  05:ok  06:ok  07:ok  08:ok  09:ok  10:ok  11:ok  \n\nPassed all tests\n", 80_000_000);
    }

    // Reproducible post-boot ROM-only fixture. No proprietary boot logo.
    fn fixture(message: &[u8]) -> Vec<u8> {
        let mut rom = vec![0u8; 0x8000];
        rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]);
        rom[0x134..0x13A].copy_from_slice(b"SERIAL");
        rom[0x14D] = rom[0x134..0x14D]
            .iter()
            .fold(0u8, |sum, &byte| sum.wrapping_sub(byte).wrapping_sub(1));
        emit_message(&mut rom, 0x150, message);
        checksum(&mut rom);
        rom
    }

    fn emit_message(rom: &mut [u8], mut pc: usize, message: &[u8]) {
        for &byte in message {
            let [lo, hi] = ((pc + 8) as u16).to_le_bytes();
            let code = [
                0x3E, byte, 0xE0, 0x01, // LD A,byte; LDH (SB),A
                0x3E, 0x81, 0xE0, 0x02, // start transfer
                0xF0, 0x02, 0xFE, 0x80, // wait: LDH A,(SC); CP $80
                0xD2, lo, hi, // JP NC,wait while SC.7 is set
            ];
            rom[pc..pc + code.len()].copy_from_slice(&code);
            pc += code.len();
        }
        let [lo, hi] = (pc as u16).to_le_bytes();
        rom[pc..pc + 3].copy_from_slice(&[0xC3, lo, hi]);
    }

    fn checksum(rom: &mut [u8]) {
        rom[0x14E..0x150].fill(0);
        let sum = rom
            .iter()
            .fold(0u16, |sum, &byte| sum.wrapping_add(u16::from(byte)));
        rom[0x14E..0x150].copy_from_slice(&sum.to_be_bytes());
    }

    fn timer_fixture() -> Vec<u8> {
        let mut rom = fixture(b"PASS\n");
        emit_message(&mut rom, 0x300, b"FAIL\n");
        rom[0x101..0x103].copy_from_slice(&0x0200u16.to_le_bytes());
        // Timer ISR: LD A,$42; LD ($C000),A; RETI.
        rom[0x50..0x56].copy_from_slice(&[0x3E, 0x42, 0xEA, 0, 0xC0, 0xD9]);
        let main = [
            0x3E, 4, 0xE0, 0xFF, // Only the timer is enabled in IE.
            0xAF, 0xE0, 0x0F, 0xE0, 4, // Clear IF and reset DIV.
            0x3E, 0xFC, 0xE0, 5, // TIMA overflows after four falling edges.
            0x3E, 5, 0xE0, 7, // TAC: enable, select DIV bit 3.
            0xFB, 0x76, // EI; HALT
            0xAF, 0xE0, 7, // Resume here and stop the timer.
            0xFA, 0, 0xC0, 0xFE, 0x42, // LD A,($C000); CP $42
            0xCA, 0x50, 1, 0xC3, 0, 3, // JP Z,pass; JP fail
        ];
        rom[0x200..0x200 + main.len()].copy_from_slice(&main);
        checksum(&mut rom);
        rom
    }

    fn machine(bytes: Vec<u8>) -> GameBoy {
        GameBoy::new(Cartridge::from_bytes(bytes).unwrap())
    }

    #[test]
    fn only_the_exact_signal_passes_and_not_before_its_last_bit() {
        let rom = fixture(b"PASS\n");
        assert_eq!(rom.as_slice(), include_bytes!("../roms/serial/pass.gb"));
        let mut gb = machine(rom.clone());
        assert_eq!(run(&mut gb, 6000), Ok(()));
        let elapsed = gb.m_cycles();
        assert!(elapsed >= 5 * 1024);
        assert_eq!(
            run(&mut machine(rom.clone()), elapsed - 1),
            Err(Failure::Timeout)
        );
        assert_eq!(run(&mut machine(rom), elapsed), Ok(()));
        assert_eq!(
            run(&mut machine(fixture(b"FAIL\n")), 6000),
            Err(Failure::Explicit)
        );
        assert_eq!(
            run(&mut machine(fixture(b"XPASS\n")), 9000),
            Err(Failure::UnexpectedSignal(*b"XPASS"))
        );
    }

    #[test]
    fn timer_irq_wakes_halt_and_returns_before_reporting_success() {
        let rom = timer_fixture();
        assert_eq!(
            rom.as_slice(),
            include_bytes!("../roms/serial/timer_irq.gb")
        );
        let mut gb = machine(rom);
        // WRAM isn't initialized by the boot ROM. The ISR must be the first
        // writer of the marker, regardless of the cell's power-on value.
        let before = gb.bus().read8(0xC000);
        assert_ne!(before, 0x42);
        while !gb.cpu().halted() && gb.m_cycles() < 100 {
            gb.step().unwrap();
        }
        assert!(gb.cpu().halted() && gb.cpu().ime());
        let resume = gb.cpu().pc;
        assert_eq!(resume, 0x213);
        assert_eq!(gb.bus().read8(0xC000), before);
        while gb.bus().read8(0xFF0F) & 4 == 0 && gb.m_cycles() < 100 {
            assert_eq!(gb.step().unwrap().m_cycles, 1);
            assert_eq!(gb.cpu().pc, resume);
        }
        assert_eq!(gb.step().unwrap().m_cycles, 5);
        assert_eq!(
            (gb.cpu().pc, gb.cpu().sp, gb.cpu().ime()),
            (0x50, 0xFFFC, false)
        );
        assert_eq!(gb.bus().read8(0xFF0F) & 4, 0);
        for cycles in [2, 4, 4] {
            assert_eq!(gb.step().unwrap().m_cycles, cycles);
        }
        assert_eq!(
            (gb.cpu().pc, gb.cpu().sp, gb.cpu().ime()),
            (resume, 0xFFFE, true)
        );
        assert_eq!(gb.bus().read8(0xC000), 0x42);
        assert_eq!(run(&mut gb, 6000), Ok(()));
    }

    #[test]
    fn timer_rom_needs_both_a_running_timer_and_the_isr_marker() {
        let mut rom = timer_fixture();
        rom[0x20E] &= !4; // Disable TAC without changing IE or the interrupt code.
        let mut gb = machine(rom);
        let before = gb.bus().read8(0xC000);
        assert_ne!(before, 0x42);
        assert_eq!(run(&mut gb, 6000), Err(Failure::Timeout));
        assert_eq!((gb.cpu().pc, gb.m_cycles()), (0x213, 6000));
        assert!(gb.cpu().halted());
        assert_eq!(gb.bus().read8(0xC000), before);

        let mut rom = timer_fixture();
        rom[0x51] = 0x41; // Returning from the ISR is necessary but not sufficient.
        assert_eq!(run(&mut machine(rom), 6000), Err(Failure::Explicit));
    }

    #[test]
    fn repeated_requests_without_waiting_do_not_send_a_pass() {
        let mut rom = fixture(b"PASS\n");
        // Replace each SC polling loop with NOPs. All five starts now happen
        // before the first serial edge, so only the last byte reaches the wire.
        for offset in (0x150..0x19B).step_by(15) {
            rom[offset + 8..offset + 15].fill(0);
        }
        assert_eq!(run(&mut machine(rom), 6000), Err(Failure::Timeout));
    }

    #[test]
    fn unsupported_opcode_and_infinite_loop_are_not_test_signals() {
        let mut rom = fixture(b"");
        let mut gb = machine(rom.clone());
        assert_eq!(run(&mut gb, 40), Err(Failure::Timeout));
        assert_eq!((gb.cpu().pc, gb.m_cycles()), (0x150, 40));
        rom[0x150] = 0xD3;
        let mut gb = machine(rom);
        assert_eq!(run(&mut gb, 40), Err(Failure::Unsupported(0xD3)));
        assert_eq!((gb.cpu().pc, gb.m_cycles()), (0x150, 5));
    }
}
