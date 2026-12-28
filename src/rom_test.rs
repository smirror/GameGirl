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
    let mut index = 0;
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
            signal[index] = (signal[index] << 1) | u8::from(bit);
            bits += 1;
            if bits == 8 {
                bits = 0;
                index += 1;
                if index == signal.len() {
                    return match &signal {
                        b"PASS\n" => Ok(()),
                        b"FAIL\n" => Err(Failure::Explicit),
                        _ => Err(Failure::UnexpectedSignal(signal)),
                    };
                }
            }
        }
        // A new request may interrupt a partial byte. Observe the wire, not
        // the requested value: an interrupted transfer never sent that byte.
        if step.serial_start.is_some() {
            signal[index] = 0;
            bits = 0;
        }
    }
    Err(Failure::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_girl::cartridge::Cartridge;

    // Reproducible post-boot ROM-only fixture. No proprietary boot logo.
    fn fixture(message: &[u8]) -> Vec<u8> {
        let mut rom = vec![0u8; 0x8000];
        rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 0x01]);
        rom[0x134..0x13A].copy_from_slice(b"SERIAL");
        rom[0x14D] = rom[0x134..0x14D]
            .iter()
            .fold(0u8, |sum, &byte| sum.wrapping_sub(byte).wrapping_sub(1));
        let mut pc = 0x150;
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
        let sum = rom
            .iter()
            .fold(0u16, |sum, &byte| sum.wrapping_add(u16::from(byte)));
        rom[0x14E..0x150].copy_from_slice(&sum.to_be_bytes());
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
