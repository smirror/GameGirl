use crate::bus::Bus;
use std::fmt;

const Z: u8 = 0x80;
const N: u8 = 0x40;
const H: u8 = 0x20;
const C: u8 = 0x10;

/// SM83 state at an instruction boundary. Register pairs are stored high byte first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cpu {
    pub pc: u16,
    pub sp: u16,
    pub a: u8,
    f: u8,
    // The first six r8 encodings are B, C, D, E, H, L. Code 6 means memory, not F.
    regs: [u8; 6],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedOpcode {
    pub pc: u16,
    pub opcode: u8,
}

impl fmt::Display for UnsupportedOpcode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "unsupported opcode 0x{:02X} at PC=0x{:04X}",
            self.opcode, self.pc
        )
    }
}

impl std::error::Error for UnsupportedOpcode {}

impl Cpu {
    pub(crate) fn after_boot(header_checksum: u8) -> Self {
        // The last checksum addition in the DMG boot ROM determines H and C.
        Self {
            pc: 0x0100,
            sp: 0xFFFE,
            a: 0x01,
            f: if header_checksum == 0 { Z } else { Z | H | C },
            regs: [0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D],
        }
    }

    pub fn af(&self) -> u16 {
        u16::from_be_bytes([self.a, self.f])
    }

    pub fn set_af(&mut self, value: u16) {
        [self.a, self.f] = (value & 0xFFF0).to_be_bytes();
    }

    pub fn bc(&self) -> u16 {
        u16::from_be_bytes([self.regs[0], self.regs[1]])
    }

    pub fn de(&self) -> u16 {
        u16::from_be_bytes([self.regs[2], self.regs[3]])
    }

    pub fn hl(&self) -> u16 {
        u16::from_be_bytes([self.regs[4], self.regs[5]])
    }

    fn fetch(&mut self, bus: &mut Bus) -> u8 {
        let value = bus.cpu_read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        value
    }

    fn fetch16(&mut self, bus: &mut Bus) -> u16 {
        u16::from_le_bytes([self.fetch(bus), self.fetch(bus)])
    }

    fn read_r8(&self, bus: &mut Bus, code: u8) -> u8 {
        match code {
            6 => bus.cpu_read(self.hl()),
            7 => self.a,
            _ => self.regs[usize::from(code)],
        }
    }

    fn write_r8(&mut self, bus: &mut Bus, code: u8, value: u8) {
        match code {
            6 => bus.cpu_write(self.hl(), value),
            7 => self.a = value,
            _ => self.regs[usize::from(code)] = value,
        }
    }

    fn compare(&mut self, value: u8) {
        self.f = N;
        if self.a == value {
            self.f |= Z;
        }
        if (self.a & 0x0F) < (value & 0x0F) {
            self.f |= H;
        }
        if self.a < value {
            self.f |= C;
        }
    }

    pub(crate) fn step(&mut self, bus: &mut Bus) -> Result<(), UnsupportedOpcode> {
        let pc = self.pc;
        let opcode = self.fetch(bus);
        let dst = (opcode >> 3) & 7;
        match opcode {
            0x00 => {}
            // LD rr,d16. Instruction operands are little endian, unlike the register pairs.
            0x01 | 0x11 | 0x21 | 0x31 => {
                let value = self.fetch16(bus);
                if opcode == 0x31 {
                    self.sp = value;
                } else {
                    let first = usize::from(dst);
                    self.regs[first..first + 2].copy_from_slice(&value.to_be_bytes());
                }
            }
            op if op & 0xC7 == 0x06 => {
                let value = self.fetch(bus);
                self.write_r8(bus, dst, value);
            }
            // The (HL),(HL) encoding is HALT, not a load. Leave it unsupported for now.
            0x40..=0x75 | 0x77..=0x7F => {
                let value = self.read_r8(bus, opcode & 7);
                self.write_r8(bus, dst, value);
            }
            0xE0 | 0xF0 | 0xEA | 0xFA => {
                let addr = match opcode {
                    0xE0 | 0xF0 => 0xFF00 | u16::from(self.fetch(bus)),
                    _ => self.fetch16(bus),
                };
                if opcode & 0x10 == 0 {
                    bus.cpu_write(addr, self.a);
                } else {
                    self.a = bus.cpu_read(addr);
                }
            }
            0xFE => {
                let value = self.fetch(bus);
                self.compare(value);
            }
            0xC3 | 0xC2 | 0xCA | 0xD2 | 0xDA => {
                let address = self.fetch16(bus);
                let take = match opcode {
                    0xC2 => self.f & Z == 0,
                    0xCA => self.f & Z != 0,
                    0xD2 => self.f & C == 0,
                    0xDA => self.f & C != 0,
                    _ => true,
                };
                if take {
                    bus.idle();
                    self.pc = address;
                }
            }
            _ => {
                self.pc = pc;
                return Err(UnsupportedOpcode { pc, opcode });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartridge::Cartridge;

    #[test]
    fn every_ld_r8_encoding_updates_only_its_destination() {
        for dst in 0..8 {
            for src in 0..=8 {
                if (dst, src) == (6, 6) {
                    continue; // HALT
                }
                let mut rom = vec![0; 0x8000];
                rom[0x100] = if src == 8 {
                    0x06 | dst << 3
                } else {
                    0x40 | dst << 3 | src
                };
                rom[0x101] = 9;
                let mut bus = Bus::new(Cartridge::from_bytes(rom).unwrap());
                let mut cpu = Cpu::after_boot(1);
                cpu.regs = [1, 2, 3, 4, 0xC0, 5];
                cpu.a = 8;
                bus.write8(0xC005, 7);
                let mut expected = [1, 2, 3, 4, 0xC0, 5, 7, 8, 9];
                expected[usize::from(dst)] = expected[usize::from(src)];
                cpu.step(&mut bus).unwrap();
                assert_eq!(cpu.regs, expected[..6]);
                assert_eq!(
                    (bus.read8(0xC005), cpu.a, cpu.f),
                    (expected[6], expected[7], 0xB0)
                );
                assert_eq!(cpu.pc, 0x101 + u16::from(src == 8));
                assert_eq!(
                    bus.m_cycles,
                    1 + u64::from(src == 8) + u64::from(dst == 6 || src == 6)
                );
            }
        }
    }
}
