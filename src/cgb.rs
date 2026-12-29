//! Extra hardware present only in native CGB mode.
use crate::ppu::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// Row-major BGR555 pixels. Red occupies bits 0..4, blue bits 10..14.
pub type ColorFrame = [[u16; SCREEN_WIDTH]; SCREEN_HEIGHT];

pub(crate) struct Cgb {
    pub(crate) key1: u8,
    pub(crate) half_cycle: bool,
    pub(crate) svbk: u8,
    pub(crate) source: u16,
    pub(crate) destination: DmaDestination,
    pub(crate) hdma5: u8,
}

#[derive(Default)]
pub(crate) struct DmaDestination {
    pub(crate) offset: u16,
    // GDMA holds the CPU between blocks; HBlank DMA waits for the next edge.
    pub(crate) general: bool,
}

impl Cgb {
    pub(crate) fn after_boot() -> Self {
        Self {
            key1: 0,
            half_cycle: false,
            svbk: 0,
            source: 0,
            destination: DmaDestination::default(),
            hdma5: 0xFF,
        }
    }

    pub(crate) fn double_speed(&self) -> bool {
        self.key1 & 0x80 != 0
    }

    pub(crate) fn transferring(&self) -> bool {
        self.hdma5 & 0x80 == 0
    }

    pub(crate) fn hblank_dma(&self) -> bool {
        self.transferring() && !self.destination.general
    }

    pub(crate) fn general_dma(&self) -> bool {
        self.destination.general
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0xFF4D => 0x7E | self.key1,
            0xFF55 => self.hdma5,
            0xFF70 => 0xF8 | self.svbk,
            _ => 0xFF, // HDMA1..4 are write-only.
        }
    }

    /// Return the number of blocks to transfer immediately. A deferred HDMA
    /// uses HDMA5 itself as the countdown, including its active-low busy bit.
    pub(crate) fn write(&mut self, addr: u16, value: u8, lcd_on: bool, hblank: bool) -> u8 {
        let byte = u16::from(value);
        match addr {
            0xFF4D => self.key1 = (self.key1 & 0x80) | (value & 1),
            0xFF51 => self.source = (byte << 8) | (self.source & 0xF0),
            0xFF52 => self.source = (self.source & 0xFF00) | (byte & 0xF0),
            0xFF53 => {
                self.destination.offset = ((byte & 0x1F) << 8) | (self.destination.offset & 0xF0)
            }
            0xFF54 => self.destination.offset = (self.destination.offset & 0x1F00) | (byte & 0xF0),
            0xFF55 if self.hblank_dma() && value & 0x80 == 0 => self.hdma5 |= 0x80,
            0xFF55 => {
                self.hdma5 = value & 0x7F;
                self.destination.general = value & 0x80 == 0 || !lcd_on;
                if self.destination.general {
                    return self.hdma5 + 1;
                }
                return u8::from(hblank);
            }
            0xFF70 => self.svbk = value & 7,
            _ => {}
        }
        0
    }

    pub(crate) fn next_block(&mut self) -> Option<(u16, u16)> {
        if !self.transferring() {
            return None;
        }
        let block = (self.source, self.destination.offset);
        self.source = self.source.wrapping_add(16);
        self.destination.offset = (self.destination.offset + 16) & 0x1FF0;
        self.hdma5 = self.hdma5.wrapping_sub(1);
        if self.destination.offset == 0 {
            self.hdma5 = 0xFF; // Stop at the end of VRAM, rather than overwriting tiles.
        }
        if !self.transferring() {
            self.destination.general = false;
        }
        Some(block)
    }
}

pub(crate) struct ColorVideo {
    pub(crate) bank1: Box<[u8; 0x2000]>,
    pub(crate) vbk: u8,
    pub(crate) opri: u8,
    pub(crate) bg: Palette,
    pub(crate) obj: Palette,
    pub(crate) drawing: Box<ColorFrame>,
    pub(crate) displayed: Box<ColorFrame>,
}

impl ColorVideo {
    pub(crate) fn after_boot() -> Self {
        Self {
            bank1: Box::new([0; 0x2000]),
            vbk: 0,
            opri: 0,
            bg: Palette::white(),
            obj: Palette::white(),
            drawing: Box::new([[0x7FFF; SCREEN_WIDTH]; SCREEN_HEIGHT]),
            displayed: Box::new([[0x7FFF; SCREEN_WIDTH]; SCREEN_HEIGHT]),
        }
    }

    pub(crate) fn read(&self, addr: u16, blocked: bool) -> u8 {
        match addr {
            0xFF4F => 0xFE | self.vbk,
            0xFF68 => self.bg.index | 0x40,
            0xFF69 if !blocked => self.bg.read(),
            0xFF6A => self.obj.index | 0x40,
            0xFF6B if !blocked => self.obj.read(),
            0xFF6C => 0xFE | self.opri,
            _ => 0xFF,
        }
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8, blocked: bool) {
        match addr {
            0xFF4F => self.vbk = value & 1,
            0xFF68 => self.bg.index = value & 0xBF,
            0xFF69 => self.bg.write(value, blocked),
            0xFF6A => self.obj.index = value & 0xBF,
            0xFF6B => self.obj.write(value, blocked),
            0xFF6C => self.opri = value & 1,
            _ => {}
        }
    }
}

pub(crate) struct Palette {
    pub(crate) index: u8,
    pub(crate) data: [u8; 64],
}

impl Palette {
    fn white() -> Self {
        Self {
            index: 0,
            data: [0xFF; 64],
        }
    }

    fn read(&self) -> u8 {
        self.data[usize::from(self.index & 63)]
    }

    fn write(&mut self, value: u8, blocked: bool) {
        if !blocked {
            self.data[usize::from(self.index & 63)] = value;
        }
        // Even a write blocked during pixel transfer advances the index.
        if self.index & 0x80 != 0 {
            self.index = 0x80 | ((self.index + 1) & 63);
        }
    }

    pub(crate) fn pixel(&self, flags: u8, color: u8) -> u16 {
        let i = usize::from((flags & 7) * 8 + color * 2);
        u16::from_le_bytes([self.data[i], self.data[i + 1]]) & 0x7FFF
    }
}
