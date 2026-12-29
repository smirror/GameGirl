use crate::bus::Bus;
use std::fmt;

mod alu;
#[cfg(test)]
mod tests;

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
    ime: bool,
    enable_pending: bool,
    halted: bool,
    stopped: bool,
    halt_bug: bool,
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

crate::state::fields!(
    Cpu {
        pc,
        sp,
        a,
        f,
        regs,
        ime,
        enable_pending,
        halted,
        stopped,
        halt_bug
    },
    |c| c.f & 0x0F == 0
        && !(c.ime && c.enable_pending)
        && !(c.halted && c.stopped)
        && !(c.halt_bug && (c.halted || c.stopped))
);

impl Cpu {
    pub(crate) fn after_boot(header_checksum: u8) -> Self {
        // The last checksum addition in the DMG boot ROM determines H and C.
        Self {
            pc: 0x0100,
            sp: 0xFFFE,
            a: 0x01,
            f: if header_checksum == 0 { Z } else { Z | H | C },
            regs: [0x00, 0x13, 0x00, 0xD8, 0x01, 0x4D],
            ime: false,
            enable_pending: false,
            halted: false,
            stopped: false,
            halt_bug: false,
        }
    }

    pub(crate) fn after_cgb_boot() -> Self {
        Self {
            a: 0x11,
            f: Z,
            regs: [0, 0, 0xFF, 0x56, 0, 0x0D],
            ..Self::after_boot(0)
        }
    }

    pub fn ime(&self) -> bool {
        self.ime
    }

    pub fn halted(&self) -> bool {
        self.halted
    }

    /// STOP gates the oscillator until a selected P1 input goes low.
    pub fn stopped(&self) -> bool {
        self.stopped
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

    fn pair(&self, code: u8) -> u16 {
        match code {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    fn set_pair(&mut self, code: u8, value: u16) {
        if code == 3 {
            self.sp = value;
        } else {
            let first = 2 * usize::from(code);
            self.regs[first..first + 2].copy_from_slice(&value.to_be_bytes());
        }
    }

    fn fetch(&mut self, bus: &mut Bus) -> u8 {
        let value = bus.cpu_read_inc_dec(self.pc);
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

    fn push_byte(&mut self, bus: &mut Bus, byte: u8) {
        self.sp = self.sp.wrapping_sub(1);
        bus.cpu_write(self.sp, byte);
    }

    fn push(&mut self, bus: &mut Bus, value: u16) {
        // The first SP decrement precedes both writes. The second shares
        // the high-byte write, so a push exposes three addresses in all.
        bus.idle_inc_dec(self.sp);
        for byte in value.to_be_bytes() {
            self.push_byte(bus, byte);
        }
    }

    fn pop(&mut self, bus: &mut Bus) -> u16 {
        // Only the low-byte read on POP/RET also glitches the address bus.
        let lo = bus.cpu_read_inc_dec(self.sp);
        self.sp = self.sp.wrapping_add(1);
        let hi = bus.cpu_read(self.sp);
        self.sp = self.sp.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }

    fn condition(&self, opcode: u8) -> bool {
        match (opcode >> 3) & 3 {
            0 => self.f & Z == 0,
            1 => self.f & Z != 0,
            2 => self.f & C == 0,
            _ => self.f & C != 0,
        }
    }

    fn call(&mut self, bus: &mut Bus, address: u16) {
        self.push(bus, self.pc);
        self.pc = address;
    }

    fn service_interrupt(&mut self, bus: &mut Bus) {
        self.ime = false;
        self.enable_pending = false;
        self.halt_bug = false;
        bus.idle();
        bus.idle_inc_dec(self.sp);
        let [hi, lo] = self.pc.to_be_bytes();
        self.push_byte(bus, hi);
        // Priority is resolved after the high write but before the low write.
        // A wrapping stack can change IE and even cancel the vector entirely.
        let pending = bus.pending_interrupts();
        self.push_byte(bus, lo);
        self.pc = if pending == 0 {
            0
        } else {
            let bit = pending.trailing_zeros();
            bus.acknowledge(1 << bit);
            0x40 + 8 * bit as u16
        };
        bus.idle();
    }

    fn stop(&mut self, bus: &mut Bus) {
        if bus.switch_speed() {
            self.pc = self.pc.wrapping_add(1);
            return;
        }
        // On DMG an enabled request makes STOP a one-byte instruction.
        // Otherwise the padding byte is skipped without another fetch cycle.
        let pending = bus.pending_interrupts() != 0;
        if !pending {
            self.pc = self.pc.wrapping_add(1);
        }
        if bus.joypad_low() {
            // With the wake signal already asserted, STOP acts as HALT or NOP.
            self.halted = !pending;
        } else {
            bus.write8(0xFF04, 0); // Reset DIV, including its timer falling edge.
            self.stopped = true;
        }
    }

    pub(crate) fn step(&mut self, bus: &mut Bus) -> Result<(), UnsupportedOpcode> {
        if self.stopped {
            if !bus.joypad_low() {
                bus.stop_wait();
                return Ok(());
            }
            self.stopped = false;
        }
        let pending = bus.pending_interrupts();
        if pending != 0 {
            self.halted = false;
            if self.ime {
                self.service_interrupt(bus);
                return Ok(());
            }
        } else if self.halted {
            bus.halt_wait();
            return Ok(());
        }

        let pc = self.pc;
        // The HALT bug suppresses the fetch increment itself, including its
        // IDU bus effect, but not the following operand's increment.
        let opcode = if std::mem::take(&mut self.halt_bug) {
            bus.cpu_read(pc)
        } else {
            self.fetch(bus)
        };
        if !self.execute(bus, opcode) {
            self.pc = pc;
            return Err(UnsupportedOpcode { pc, opcode });
        }
        // EI is delayed by one *instruction*, not by one M-cycle. DI cancels
        // an outstanding EI; a second EI must not delay the first one.
        if opcode == 0xF3 {
            self.ime = false;
        } else if self.enable_pending {
            self.ime = true;
        }
        self.enable_pending = opcode == 0xFB && !self.ime;
        Ok(())
    }

    fn execute_cb(&mut self, bus: &mut Bus) {
        let opcode = self.fetch(bus);
        let target = opcode & 7;
        let y = (opcode >> 3) & 7;
        let value = self.read_r8(bus, target);
        let result = match opcode >> 6 {
            0 => self.rotate_shift(y, value),
            1 => {
                self.f = (self.f & C) | H;
                if value & (1 << y) == 0 {
                    self.f |= Z;
                }
                return; // BIT (HL) reads without a write-back cycle.
            }
            2 => value & !(1 << y), // RES
            _ => value | (1 << y),  // SET
        };
        self.write_r8(bus, target, result);
    }

    // A false return means no instruction was decoded; only the fetch occurred.
    fn execute(&mut self, bus: &mut Bus, opcode: u8) -> bool {
        let y = (opcode >> 3) & 7;
        let pair = (opcode >> 4) & 3;
        match opcode {
            0x00 | 0xF3 | 0xFB => {} // DI and EI take effect at the instruction boundary.
            0x01 | 0x11 | 0x21 | 0x31 => {
                let value = self.fetch16(bus);
                self.set_pair(pair, value);
            }
            0x02 | 0x12 | 0x22 | 0x32 | 0x0A | 0x1A | 0x2A | 0x3A => {
                let addr = self.pair(pair.min(2)); // BC, DE, HL+, HL-
                if opcode & 8 == 0 {
                    bus.cpu_write(addr, self.a);
                } else if pair >= 2 {
                    self.a = bus.cpu_read_inc_dec(addr);
                } else {
                    self.a = bus.cpu_read(addr);
                }
                if pair >= 2 {
                    self.set_pair(2, addr.wrapping_add_signed(if pair == 2 { 1 } else { -1 }));
                }
            }
            0x03 | 0x13 | 0x23 | 0x33 | 0x0B | 0x1B | 0x2B | 0x3B => {
                let delta = if opcode & 8 == 0 { 1 } else { -1 };
                let addr = self.pair(pair);
                bus.idle_inc_dec(addr);
                self.set_pair(pair, addr.wrapping_add_signed(delta));
            }
            op if op & 0xC6 == 0x04 => {
                let value = self.read_r8(bus, y);
                let result = self.inc_dec(value, op & 1 != 0);
                self.write_r8(bus, y, result);
            }
            op if op & 0xC7 == 0x06 => {
                let value = self.fetch(bus);
                self.write_r8(bus, y, value);
            }
            0x07 | 0x0F | 0x17 | 0x1F => {
                self.a = self.rotate_shift(y, self.a);
                self.f &= !Z; // Unlike CB rotates, accumulator rotates always clear Z.
            }
            0x08 => {
                let addr = self.fetch16(bus);
                let [lo, hi] = self.sp.to_le_bytes();
                bus.cpu_write(addr, lo);
                bus.cpu_write(addr.wrapping_add(1), hi);
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                self.add_hl(self.pair(pair));
                bus.idle();
            }
            0x10 => self.stop(bus),
            0x18 | 0x20 | 0x28 | 0x30 | 0x38 => {
                let offset = self.fetch(bus) as i8;
                if opcode == 0x18 || self.condition(opcode) {
                    bus.idle();
                    self.pc = self.pc.wrapping_add_signed(i16::from(offset));
                }
            }
            0x27 => self.daa(),
            0x2F => {
                self.a = !self.a;
                self.f |= N | H;
            }
            0x37 => self.f = (self.f & Z) | C,
            0x3F => self.f = (self.f & (Z | C)) ^ C,
            0x76 => {
                self.halt_bug = !self.ime && bus.pending_interrupts() != 0;
                self.halted = !self.halt_bug;
            }
            0x40..=0x7F => {
                let value = self.read_r8(bus, opcode & 7);
                self.write_r8(bus, y, value);
            }
            0x80..=0xBF => {
                let value = self.read_r8(bus, opcode & 7);
                self.alu(y, value);
            }
            0xC0 | 0xC8 | 0xD0 | 0xD8 | 0xC9 | 0xD9 => {
                let conditional = opcode & 1 == 0;
                if conditional {
                    bus.idle();
                }
                if !conditional || self.condition(opcode) {
                    self.pc = self.pop(bus);
                    bus.idle();
                    if opcode == 0xD9 {
                        self.ime = true;
                    }
                }
            }
            0xC1 | 0xD1 | 0xE1 | 0xF1 => {
                let value = self.pop(bus);
                if pair == 3 {
                    self.set_af(value);
                } else {
                    self.set_pair(pair, value);
                }
            }
            0xC3 | 0xC2 | 0xCA | 0xD2 | 0xDA => {
                let address = self.fetch16(bus);
                if opcode == 0xC3 || self.condition(opcode) {
                    bus.idle();
                    self.pc = address;
                }
            }
            0xCB => self.execute_cb(bus),
            0xCD | 0xC4 | 0xCC | 0xD4 | 0xDC => {
                let address = self.fetch16(bus);
                if opcode == 0xCD || self.condition(opcode) {
                    self.call(bus, address);
                }
            }
            0xC5 | 0xD5 | 0xE5 | 0xF5 => {
                let value = if pair == 3 {
                    self.af()
                } else {
                    self.pair(pair)
                };
                self.push(bus, value);
            }
            op if op & 0xC7 == 0xC6 => {
                let value = self.fetch(bus);
                self.alu(y, value);
            }
            op if op & 0xC7 == 0xC7 => self.call(bus, u16::from(op & 0x38)),
            0xE0 | 0xF0 | 0xE2 | 0xF2 | 0xEA | 0xFA => {
                let addr = match opcode {
                    0xE0 | 0xF0 => 0xFF00 | u16::from(self.fetch(bus)),
                    0xE2 | 0xF2 => 0xFF00 | u16::from(self.regs[1]),
                    _ => self.fetch16(bus),
                };
                if opcode & 0x10 == 0 {
                    bus.cpu_write(addr, self.a);
                } else {
                    self.a = bus.cpu_read(addr);
                }
            }
            0xE8 | 0xF8 => {
                let offset = self.fetch(bus);
                let result = self.sp_offset(offset);
                bus.idle();
                if opcode == 0xE8 {
                    bus.idle();
                    self.sp = result;
                } else {
                    self.set_pair(2, result);
                }
            }
            0xE9 => self.pc = self.hl(),
            0xF9 => {
                self.sp = self.hl();
                bus.idle();
            }
            _ => return false,
        }
        true
    }
}
