use super::{Channel, Envelope};

#[derive(Default)]
pub(super) struct Pulse {
    pub(super) envelope: Envelope,
    remaining: u16,
    position: u8,
}

crate::state::fields!(
    Pulse {
        envelope,
        remaining,
        position
    },
    |p| p.remaining <= 2048 && p.position < 8
);
crate::state::fields!(
    Sweep {
        shadow,
        remaining,
        enabled,
        negated
    },
    |s| s.shadow <= 0x7FF && s.remaining <= 8 && (!s.enabled || s.remaining != 0)
);

impl Pulse {
    pub(super) fn trigger(&mut self, channel: &Channel) {
        // Retrigger reloads the period, but not the duty sequencer phase.
        self.remaining = 2048 - channel.frequency();
        self.envelope.trigger(channel.regs[2]);
    }

    pub(super) fn tick(&mut self, channel: &Channel) {
        if self.remaining <= 1 {
            self.position = (self.position + 1) & 7;
            self.remaining = 2048 - channel.frequency();
        } else {
            self.remaining -= 1;
        }
    }

    pub(super) fn sample(&self, duty: u8) -> i16 {
        let pattern = [0b00000001, 0b10000001, 0b10000111, 0b01111110][usize::from(duty >> 6)];
        if pattern & (0x80 >> self.position) != 0 {
            self.envelope.level
        } else {
            -self.envelope.level
        }
    }
}

#[derive(Default)]
pub(super) struct Sweep {
    shadow: u16,
    remaining: u8,
    enabled: bool,
    negated: bool,
}

impl Sweep {
    fn period(reg: u8) -> u8 {
        match (reg >> 4) & 7 {
            0 => 8,
            period => period,
        }
    }

    pub(super) fn write(&self, channel: &mut Channel, old: u8) {
        // Clearing negate after a subtraction shuts down pulse 1.
        if self.negated && old & 8 != 0 && channel.regs[0] & 8 == 0 {
            channel.active = false;
        }
    }

    pub(super) fn trigger(&mut self, channel: &mut Channel) {
        let reg = channel.regs[0];
        self.shadow = channel.frequency();
        self.remaining = Self::period(reg);
        self.enabled = reg & 0x77 != 0;
        self.negated = false;
        if reg & 7 != 0 {
            self.calculate(channel);
        }
    }

    fn calculate(&mut self, channel: &mut Channel) -> u16 {
        let reg = channel.regs[0];
        let delta = self.shadow >> (reg & 7);
        if reg & 8 != 0 {
            self.negated = true;
            self.shadow - delta
        } else {
            let result = self.shadow + delta;
            if result > 0x7FF {
                channel.active = false;
            }
            result
        }
    }

    pub(super) fn clock(&mut self, channel: &mut Channel) {
        if !self.enabled {
            return;
        }
        self.remaining -= 1;
        if self.remaining != 0 {
            return;
        }
        let reg = channel.regs[0];
        self.remaining = Self::period(reg);
        if reg & 0x70 == 0 {
            return;
        }
        let next = self.calculate(channel);
        if next <= 0x7FF && reg & 7 != 0 {
            self.shadow = next;
            channel.regs[3] = next as u8;
            channel.regs[4] = (channel.regs[4] & !7) | (next >> 8) as u8;
            self.calculate(channel); // second overflow check, without updating
        }
    }
}
