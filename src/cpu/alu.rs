use super::{Cpu, C, H, N, Z};

fn flags(zero: bool, subtract: bool, half: bool, carry: bool) -> u8 {
    (u8::from(zero) << 7)
        | (u8::from(subtract) << 6)
        | (u8::from(half) << 5)
        | (u8::from(carry) << 4)
}

impl Cpu {
    // Bits 5..3 select the same ALU operation for register, (HL) and immediate inputs.
    pub(super) fn alu(&mut self, op: u8, value: u8) {
        let a = self.a;
        let carry = u8::from(self.f & C != 0 && matches!(op, 1 | 3));
        match op {
            0 | 1 => {
                // ADD, ADC
                let sum = u16::from(a) + u16::from(value) + u16::from(carry);
                let half = (a & 15) + (value & 15) + carry > 15;
                self.a = sum as u8;
                self.f = flags(self.a == 0, false, half, sum > 255);
            }
            2 | 3 | 7 => {
                // SUB, SBC, CP
                let result = a.wrapping_sub(value).wrapping_sub(carry);
                let borrow = u16::from(a) < u16::from(value) + u16::from(carry);
                let half = (a & 15) < (value & 15) + carry;
                self.f = flags(result == 0, true, half, borrow);
                if op != 7 {
                    self.a = result;
                }
            }
            4..=6 => {
                self.a = match op {
                    4 => a & value,
                    5 => a ^ value,
                    _ => a | value,
                };
                self.f = flags(self.a == 0, false, op == 4, false);
            }
            _ => unreachable!("three-bit ALU selector"),
        }
    }

    pub(super) fn inc_dec(&mut self, value: u8, decrement: bool) -> u8 {
        let result = if decrement {
            value.wrapping_sub(1)
        } else {
            value.wrapping_add(1)
        };
        let half = (value ^ result) & 0x10 != 0;
        self.f = flags(result == 0, decrement, half, self.f & C != 0);
        result
    }

    pub(super) fn add_hl(&mut self, value: u16) {
        let hl = self.hl();
        let (sum, carry) = hl.overflowing_add(value);
        let half = (hl & 0xFFF) + (value & 0xFFF) > 0xFFF;
        self.f = flags(self.f & Z != 0, false, half, carry);
        self.set_pair(2, sum);
    }

    // ADD SP,e8 and LD HL,SP+e8 use the unsigned low byte for flags only.
    pub(super) fn sp_offset(&mut self, value: u8) -> u16 {
        let low = self.sp as u8;
        let half = (low & 15) + (value & 15) > 15;
        self.f = flags(false, false, half, low.overflowing_add(value).1);
        self.sp.wrapping_add_signed(i16::from(value as i8))
    }

    pub(super) fn rotate_shift(&mut self, op: u8, value: u8) -> u8 {
        let carry_in = u8::from(self.f & C != 0);
        let (result, carry) = match op {
            0 => (value.rotate_left(1), value >> 7),          // RLC
            1 => (value.rotate_right(1), value & 1),          // RRC
            2 => ((value << 1) | carry_in, value >> 7),       // RL
            3 => ((value >> 1) | (carry_in << 7), value & 1), // RR
            4 => (value << 1, value >> 7),                    // SLA
            5 => ((value >> 1) | (value & 0x80), value & 1),  // SRA
            6 => (value.rotate_left(4), 0),                   // SWAP
            7 => (value >> 1, value & 1),                     // SRL
            _ => unreachable!("three-bit shift selector"),
        };
        self.f = flags(result == 0, false, false, carry != 0);
        result
    }

    pub(super) fn daa(&mut self) {
        let subtract = self.f & N != 0;
        let carry = self.f & C != 0 || (!subtract && self.a > 0x99);
        let adjust_low = self.f & H != 0 || (!subtract && self.a & 15 > 9);
        let adjustment = u8::from(carry) * 0x60 + u8::from(adjust_low) * 6;
        self.a = if subtract {
            self.a.wrapping_sub(adjustment)
        } else {
            self.a.wrapping_add(adjustment)
        };
        self.f = flags(self.a == 0, subtract, false, carry);
    }
}
