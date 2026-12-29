const WIDTH: usize = 128;
const HEIGHT: usize = 112;
const TILE_BYTES: usize = WIDTH * HEIGHT / 4;

/// Fixed input substitutes for the analog sensor (gain, optics and edge filters).
/// Conversion to 2bpp and capture timing still belong to the cartridge.
#[derive(Debug, Clone)]
pub(super) struct Camera {
    registers: [u8; 0x36],
    frame: [u8; WIDTH * HEIGHT],
    tiles: [u8; TILE_BYTES],
    remaining: u32,
}

crate::state::fields!(
    Camera {
        registers,
        frame,
        tiles,
        remaining
    },
    |c| c.registers[0] <= 7
        && (!c.busy() || c.remaining != 0)
        && c.remaining <= 32_446 + 512 + 16 * u32::from(u16::MAX)
);

impl Default for Camera {
    fn default() -> Self {
        Self {
            registers: [0; 0x36],
            frame: [0; WIDTH * HEIGHT],
            tiles: [0; TILE_BYTES],
            remaining: 0,
        }
    }
}

impl Camera {
    pub(super) fn set_frame(&mut self, frame: &[u8; WIDTH * HEIGHT]) {
        self.frame.copy_from_slice(frame);
    }

    pub(super) fn busy(&self) -> bool {
        self.registers[0] & 1 != 0
    }

    pub(super) fn read(&self, address: u16) -> u8 {
        if address & 0x7F == 0 {
            self.registers[0]
        } else {
            0
        }
    }

    pub(super) fn write(&mut self, address: u16, value: u8) {
        let register = usize::from(address & 0x7F);
        if register == 0 {
            self.registers[0] = value & 7;
            // Clearing the trigger suspends the current exposure. Setting it
            // again resumes the old one, not a capture with new settings.
            if self.busy() && self.remaining == 0 {
                let exposure = u16::from_be_bytes([self.registers[2], self.registers[3]]);
                let extra = if self.registers[1] & 0x80 == 0 {
                    512
                } else {
                    0
                };
                self.remaining = 32_446 + extra + 16 * u32::from(exposure);
                self.convert();
            }
        } else if let Some(r) = self.registers.get_mut(register) {
            *r = value;
        }
    }

    pub(super) fn tick(&mut self, ram: &mut [u8]) {
        if self.busy() {
            self.remaining -= 1;
            if self.remaining == 0 {
                ram[0x100..0x100 + TILE_BYTES].copy_from_slice(&self.tiles);
                self.registers[0] &= !1;
            }
        }
    }

    fn convert(&mut self) {
        self.tiles.fill(0);
        for (index, &pixel) in self.frame.iter().enumerate() {
            let (x, y) = (index % WIDTH, index / WIDTH);
            let luma = if self.registers[4] & 8 != 0 {
                !pixel
            } else {
                pixel
            };
            // Each cell of the repeating 4x4 dither matrix has three thresholds.
            let base = 6 + 3 * ((y % 4) * 4 + x % 4);
            let shade = if luma < self.registers[base] {
                3
            } else if luma < self.registers[base + 1] {
                2
            } else if luma < self.registers[base + 2] {
                1
            } else {
                0
            };
            let tile = (y / 8) * (WIDTH / 8) + x / 8;
            let row = tile * 16 + (y % 8) * 2;
            let bit = 7 - x % 8;
            self.tiles[row] |= (shade & 1) << bit;
            self.tiles[row + 1] |= (shade >> 1) << bit;
        }
    }
}
