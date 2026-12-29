//! DMG and CGB sound hardware. Oscillators run on the bus clock, independently of
//! whether a host ever consumes the stereo output.
mod pulse;
#[cfg(test)]
mod tests;
mod wave;

use pulse::{Pulse, Sweep};
use std::collections::VecDeque;
use wave::Wave;

/// Number of stereo frames produced per second of emulated time.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
const M_CYCLES_PER_SECOND: u32 = 1_048_576;
pub(crate) const BUFFER_FRAMES: usize = 4096;

// Unconnected and write-only bits are pulled high on reads. Each channel
// occupies five addresses, including the unused NR20 and NR40 slots.
const READ_MASK: [u8; 20] = [
    0x80, 0x3F, 0x00, 0xFF, 0xBF, // pulse 1
    0xFF, 0x3F, 0x00, 0xFF, 0xBF, // pulse 2
    0x7F, 0xFF, 0x9F, 0xFF, 0xBF, // wave
    0xFF, 0xFF, 0x00, 0x00, 0xBF, // noise
];

#[derive(Default)]
pub(crate) struct Apu {
    color: bool,
    powered: bool,
    next_step: u8,
    channels: [Channel; 4],
    pulses: [Pulse; 2],
    sweep: Sweep,
    wave: Wave,
    noise: Noise,
    volume: u8,
    routing: u8,
    sample_phase: u32,
    output: VecDeque<[i16; 2]>,
}

crate::state::fields!(
    Apu {
        powered,
        next_step,
        channels,
        pulses,
        sweep,
        wave,
        noise,
        volume,
        routing,
        sample_phase,
        output; skip: color
    },
    |a| a.next_step < 8
        && a.sample_phase < M_CYCLES_PER_SECOND
        && a.channels.iter().enumerate().all(|(i, ch)| {
            let dac = if i == 2 {
                ch.regs[0] & 0x80 != 0
            } else {
                ch.regs[2] & 0xF8 != 0
            };
            ch.length <= max_length(i) && (!ch.active || (a.powered && dac))
        })
        && (!a.channels[2].active || a.wave.remaining != 0)
        && (!a.channels[3].active || a.noise.remaining != 0)
);
crate::state::fields!(Channel {
    regs,
    length,
    active
});
crate::state::fields!(Envelope { level, remaining }, |e| (0..=15)
    .contains(&e.level)
    && e.remaining <= 7);
crate::state::fields!(
    Noise {
        envelope,
        lfsr,
        remaining
    },
    |n| n.lfsr <= 0x7FFF && n.remaining <= Noise::period(0xFF)
);

impl Apu {
    pub(crate) fn after_boot(color: bool) -> Self {
        let mut apu = Self {
            color,
            powered: true,
            volume: 0x77,
            routing: 0xF3,
            ..Self::default()
        };
        // Boot leaves pulse 1 enabled, with its envelope already silent.
        apu.channels[0].regs[1] = 0x80;
        apu.channels[0].regs[2] = 0xF3;
        apu.channels[0].active = true;
        apu
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0xFF10..=0xFF23 => {
                let i = usize::from(addr - 0xFF10);
                self.channels[i / 5].regs[i % 5] | READ_MASK[i]
            }
            0xFF24 => self.volume,
            0xFF25 => self.routing,
            0xFF26 => {
                let mut status = 0x70 | (u8::from(self.powered) << 7);
                for (i, channel) in self.channels.iter().enumerate() {
                    status |= u8::from(channel.active) << i;
                }
                status
            }
            0xFF30..=0xFF3F => self.wave.read(addr, self.channels[2].active, self.color),
            _ => 0xFF,
        }
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0xFF26 => self.power(value & 0x80 != 0),
            0xFF30..=0xFF3F => self
                .wave
                .write(addr, value, self.channels[2].active, self.color),
            // Only DMG accepts length writes while powered off.
            _ if !self.powered && self.color => {}
            0xFF11 | 0xFF16 | 0xFF1B | 0xFF20 => {
                let i = usize::from(addr - 0xFF11) / 5;
                let max = max_length(i);
                self.channels[i].length = max - (u16::from(value) & (max - 1));
                if self.powered {
                    self.channels[i].regs[1] = value;
                }
            }
            _ if !self.powered => {}
            0xFF10..=0xFF23 => {
                let offset = usize::from(addr - 0xFF10);
                let i = offset / 5;
                let register = offset % 5;
                let channel = &mut self.channels[i];
                let old = channel.regs[register];
                channel.regs[register] = value;
                if addr == 0xFF10 {
                    self.sweep.write(channel, old);
                }
                let dac = if i == 2 {
                    channel.regs[0] & 0x80 != 0
                } else {
                    channel.regs[2] & 0xF8 != 0
                };
                let was_active = channel.active;
                if register == 4 {
                    let extra_clock = self.next_step & 1 != 0;
                    channel.control(old, max_length(i), extra_clock);
                    if value & 0x80 != 0 {
                        match i {
                            0 | 1 => {
                                self.pulses[i].trigger(channel);
                                if i == 0 {
                                    self.sweep.trigger(channel);
                                }
                            }
                            2 => self.wave.trigger(channel, was_active && !self.color),
                            _ => self.noise.trigger(channel),
                        }
                    }
                }
                channel.active &= dac;
            }
            0xFF24 => self.volume = value,
            0xFF25 => self.routing = value,
            _ => {}
        }
    }

    fn power(&mut self, on: bool) {
        if self.powered && !on {
            self.next_step = 0;
            self.volume = 0;
            self.routing = 0;
            for channel in &mut self.channels {
                channel.active = false;
                channel.regs = [0; 5];
            }
            self.pulses = Default::default();
            self.sweep = Sweep::default();
            self.wave.power_off();
            self.noise = Noise::default();
        } else if !self.powered && on && self.color {
            // CGB resets all four counters on power-up; DMG retains them.
            for channel in &mut self.channels {
                channel.length = 0;
            }
        }
        self.powered = on;
    }

    /// Falling edge of DIV bit 4 (512 Hz), including writes to DIV.
    pub(crate) fn clock_sequencer(&mut self) {
        if !self.powered {
            return;
        }
        if self.next_step & 1 == 0 {
            for channel in &mut self.channels {
                channel.clock_length();
            }
        }
        if matches!(self.next_step, 2 | 6) {
            self.sweep.clock(&mut self.channels[0]);
        }
        if self.next_step == 7 {
            for (pulse, channel) in self.pulses.iter_mut().zip(&self.channels) {
                pulse.envelope.clock(channel.regs[2]);
            }
            self.noise.envelope.clock(self.channels[3].regs[2]);
        }
        self.next_step = (self.next_step + 1) & 7;
    }

    /// Advance one M-cycle. Keep the fractional sample time across drains,
    /// power transitions and LCD frames so silent and audible runs stay in sync.
    pub(crate) fn tick(&mut self) {
        if self.channels[0].active {
            self.pulses[0].tick(&self.channels[0]);
        }
        if self.channels[1].active {
            self.pulses[1].tick(&self.channels[1]);
        }
        if self.channels[2].active {
            self.wave.tick(&self.channels[2]);
        }
        if self.channels[3].active {
            self.noise.tick(self.channels[3].regs[3]);
        }
        self.sample_phase += AUDIO_SAMPLE_RATE;
        if self.sample_phase >= M_CYCLES_PER_SECOND {
            self.sample_phase -= M_CYCLES_PER_SECOND;
            if self.output.len() == BUFFER_FRAMES {
                self.output.pop_front();
            }
            self.output.push_back(self.mix());
        }
    }

    fn mix(&self) -> [i16; 2] {
        let levels = [
            self.pulses[0].sample(self.channels[0].regs[1]),
            self.pulses[1].sample(self.channels[1].regs[1]),
            self.wave.sample(self.channels[2].regs[2]),
            self.noise.sample(),
        ];
        // NR51 high nibble = left, low = right. NR50 volume zero is
        // gain 1, not mute. Four channels × 15 × 8 × 64 fit in an i16.
        [4, 0].map(|shift| {
            let mask = self.routing >> shift;
            let mut sum = 0;
            for (i, level) in levels.iter().enumerate() {
                if self.channels[i].active && mask & (1 << i) != 0 {
                    sum += level;
                }
            }
            sum * i16::from(1 + ((self.volume >> shift) & 7)) * 64
        })
    }

    pub(crate) fn drain_audio(&mut self, out: &mut Vec<i16>) {
        out.extend(self.output.drain(..).flatten());
    }
}

fn max_length(index: usize) -> u16 {
    if index == 2 {
        256
    } else {
        64
    }
}

#[derive(Default)]
struct Channel {
    regs: [u8; 5],
    length: u16,
    active: bool,
}

impl Channel {
    fn frequency(&self) -> u16 {
        u16::from_le_bytes([self.regs[3], self.regs[4] & 7])
    }

    fn clock_length(&mut self) {
        if self.regs[4] & 0x40 != 0 && self.length != 0 {
            self.length -= 1;
            if self.length == 0 {
                self.active = false;
            }
        }
    }

    fn control(&mut self, old: u8, max: u16, extra_clock: bool) {
        // When the next sequencer step skips length, enabling the counter
        // clocks it now. A simultaneous trigger may then reload AND clock it.
        if extra_clock && old & 0x40 == 0 {
            self.clock_length();
        }
        if self.regs[4] & 0x80 != 0 {
            self.active = true;
            if self.length == 0 {
                self.length = max;
                if extra_clock {
                    self.clock_length();
                }
            }
        }
    }
}

#[derive(Default)]
struct Envelope {
    level: i16,
    remaining: u8,
}

impl Envelope {
    fn trigger(&mut self, reg: u8) {
        self.level = i16::from(reg >> 4);
        self.remaining = reg & 7;
    }

    fn clock(&mut self, reg: u8) {
        if self.remaining == 0 {
            return;
        }
        self.remaining -= 1;
        if self.remaining == 0 && reg & 7 != 0 {
            let next = self.level + if reg & 8 != 0 { 1 } else { -1 };
            if (0..=15).contains(&next) {
                self.level = next;
                self.remaining = reg & 7;
            }
        }
    }
}

#[derive(Default)]
struct Noise {
    envelope: Envelope,
    lfsr: u16,
    remaining: u32,
}

impl Noise {
    fn period(reg: u8) -> u32 {
        // NR43 divisors in M-cycles, before the clock shift.
        [2, 4, 8, 12, 16, 20, 24, 28][usize::from(reg & 7)] << (reg >> 4)
    }

    fn trigger(&mut self, channel: &Channel) {
        self.envelope.trigger(channel.regs[2]);
        self.lfsr = 0x7FFF;
        self.remaining = Self::period(channel.regs[3]);
    }

    fn tick(&mut self, reg: u8) {
        self.remaining -= 1;
        if self.remaining == 0 {
            self.remaining = Self::period(reg);
            if reg >> 4 < 14 {
                let feedback = (self.lfsr ^ (self.lfsr >> 1)) & 1;
                self.lfsr = (self.lfsr >> 1) | (feedback << 14);
                if reg & 8 != 0 {
                    self.lfsr = (self.lfsr & !0x40) | (feedback << 6);
                }
            }
        }
    }

    fn sample(&self) -> i16 {
        if self.lfsr & 1 == 0 {
            self.envelope.level
        } else {
            -self.envelope.level
        }
    }
}
