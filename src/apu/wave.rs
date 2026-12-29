use super::Channel;

#[derive(Default)]
pub(super) struct Wave {
    ram: [u8; 16],
    position: u8,
    latch: u8,
    pub(super) remaining: u16,
    fetching: bool,
}

crate::state::fields!(
    Wave {
        ram,
        position,
        latch,
        remaining,
        fetching
    },
    |w| w.position < 32 && w.remaining <= 2051
);

impl Wave {
    pub(super) fn power_off(&mut self) {
        *self = Self {
            ram: self.ram,
            ..Self::default()
        };
    }

    // Playback redirects all addresses to the current byte. CGB keeps it
    // accessible between fetches; DMG has only a two-T-cycle fetch window.
    fn address(&self, addr: u16, active: bool, color: bool) -> Option<usize> {
        if active {
            (color || self.fetching).then_some(usize::from(self.position / 2))
        } else {
            Some(usize::from(addr & 15))
        }
    }

    pub(super) fn read(&self, addr: u16, active: bool, color: bool) -> u8 {
        self.address(addr, active, color)
            .map_or(0xFF, |i| self.ram[i])
    }

    pub(super) fn write(&mut self, addr: u16, value: u8, active: bool, color: bool) {
        if let Some(i) = self.address(addr, active, color) {
            self.ram[i] = value;
        }
    }

    pub(super) fn trigger(&mut self, channel: &Channel, dmg_retrigger: bool) {
        // On DMG a retrigger just before a fetch corrupts the start of wave RAM.
        // Bytes 0..3 copy singly; later reads copy an aligned four-byte row.
        if dmg_retrigger && self.remaining == 1 {
            let index = usize::from(((self.position + 1) & 31) / 2);
            if index < 4 {
                self.ram[0] = self.ram[index];
            } else {
                let start = index & !3;
                self.ram.copy_within(start..start + 4, 0);
            }
        }
        self.position = 0;
        self.fetching = false;
        // The first sample uses the previous latch until the first fetch.
        self.remaining = 2048 - channel.frequency() + 3;
    }

    pub(super) fn tick(&mut self, channel: &Channel) {
        // Wave timer units are two T-cycles, twice the pulse timer rate.
        for _ in 0..2 {
            self.remaining -= 1;
            self.fetching = self.remaining == 0;
            if self.fetching {
                self.remaining = 2048 - channel.frequency();
                self.position = (self.position + 1) & 31;
                self.latch = self.ram[usize::from(self.position / 2)];
            }
        }
    }

    pub(super) fn sample(&self, volume: u8) -> i16 {
        let code = (volume >> 5) & 3;
        if code == 0 {
            return 0;
        }
        let nibble = if self.position & 1 == 0 {
            self.latch >> 4
        } else {
            self.latch & 15
        };
        (i16::from(nibble) * 2 - 15) >> (code - 1)
    }
}
