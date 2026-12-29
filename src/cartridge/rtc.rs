use std::io;

const SECOND: u32 = 1_048_576; // DMG M-cycles
const MASKS: [u8; 5] = [0x3F, 0x3F, 0x1F, 0xFF, 0xC1];
const HALT: u8 = 0x40;
const CARRY: u8 = 0x80;

/// Only the live counter and divider survive power loss, not the latch circuit.
#[derive(Debug, Clone, Default)]
pub(super) struct Rtc {
    live: [u8; 5],
    latched: Option<[u8; 5]>,
    armed: bool,
    divider: u32,
}

crate::state::fields!(
    Rtc {
        live,
        latched,
        armed,
        divider
    },
    |r| r.divider < SECOND
        && std::iter::once(&r.live)
            .chain(r.latched.iter())
            .all(|regs| regs.iter().zip(MASKS).all(|(b, mask)| b & !mask == 0))
);

impl Rtc {
    pub(super) fn latch(&mut self, value: u8) {
        if self.armed && value == 1 {
            self.latched = Some(self.live);
        }
        self.armed = value == 0;
    }

    pub(super) fn read(&self, select: u8) -> u8 {
        match select {
            8..=12 => self.latched.as_ref().unwrap_or(&self.live)[usize::from(select - 8)],
            _ => 0xFF,
        }
    }

    pub(super) fn write(&mut self, select: u8, value: u8) {
        if (8..=12).contains(&select) {
            let index = usize::from(select - 8);
            self.live[index] = value & MASKS[index];
            if select == 8 {
                self.divider = 0;
            }
        }
    }

    pub(super) fn tick(&mut self) {
        if self.live[4] & HALT == 0 {
            self.divider += 1;
            if self.divider == SECOND {
                self.divider = 0;
                self.advance(1);
            }
        }
    }

    // Advance in constant time even for a large jump of the host clock.
    fn advance(&mut self, seconds: u64) {
        if self.live[4] & HALT != 0 {
            return;
        }
        let mut increments = u128::from(seconds);
        for (index, limit) in [60, 60, 24].into_iter().enumerate() {
            let mut field = u128::from(self.live[index]);
            // Out-of-range register writes roll over at the bit width without
            // carrying; only the normal terminal count clocks the next field.
            if field >= limit {
                let until_wrap = u128::from(MASKS[index]) + 1 - field;
                if increments < until_wrap {
                    self.live[index] += increments as u8;
                    return;
                }
                increments -= until_wrap;
                field = 0;
            }
            let total = field + increments;
            self.live[index] = (total % limit) as u8;
            increments = total / limit;
        }
        let days = u128::from(u16::from_le_bytes([self.live[3], self.live[4] & 1])) + increments;
        self.live[3] = days as u8;
        self.live[4] = (self.live[4] & CARRY) | ((days >> 8) as u8 & 1);
        if days >= 512 {
            self.live[4] |= CARRY;
        }
    }

    pub(super) const SAVE_LEN: usize = 5 + 4 + 8;

    pub(super) fn save(&self, out: &mut Vec<u8>, now: u64) {
        out.extend_from_slice(&self.live);
        out.extend_from_slice(&self.divider.to_le_bytes());
        out.extend_from_slice(&now.to_le_bytes());
    }

    pub(super) fn restore(bytes: &[u8], now: u64) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid RTC state");
        let Some((live, rest)) = bytes.split_first_chunk::<5>() else {
            return Err(invalid());
        };
        let Some((divider, stamp)) = rest.split_first_chunk::<4>() else {
            return Err(invalid());
        };
        let saved = u64::from_le_bytes(stamp.try_into().map_err(|_| invalid())?);
        let divider = u32::from_le_bytes(*divider);
        if divider >= SECOND || live.iter().zip(MASKS).any(|(b, mask)| *b & !mask != 0) {
            return Err(invalid());
        }
        let mut clock = Self {
            live: *live,
            divider,
            ..Self::default()
        };
        clock.advance(now.saturating_sub(saved));
        Ok(clock)
    }
}
