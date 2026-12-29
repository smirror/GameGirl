//! DMG LCD timing and scanline rendering. No pixel FIFO yet:
//! mode 3 takes a fixed 172 dots, without scroll, window or sprite penalties.

mod background;
mod sprites;

pub const SCREEN_WIDTH: usize = 160;
pub const SCREEN_HEIGHT: usize = 144;
/// Row-major LCD shades, from 0 (lightest) to 3 (darkest), after BGP mapping.
pub type Frame = [[u8; SCREEN_WIDTH]; SCREEN_HEIGHT];
/// Duration of a normal LCD frame, in DMG machine cycles.
pub const FRAME_M_CYCLES: u64 = DOTS_PER_LINE as u64 * LINES_PER_FRAME as u64 / 4;

pub(crate) const VBLANK: u8 = 1 << 0;
const STAT: u8 = 1 << 1;
const DOTS_PER_LINE: u16 = 456;
const VISIBLE_LINES: u8 = SCREEN_HEIGHT as u8;
const HBLANK_START: u16 = 80 + 172;
const LINES_PER_FRAME: u8 = 154;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    HBlank = 0,
    VBlank = 1,
    OamScan = 2,
    Transfer = 3,
}

pub(crate) struct Ppu {
    vram: [u8; 0x2000],
    oam: [u8; 0xA0],
    lcdc: u8,
    scy: u8,
    scx: u8,
    bgp: u8,
    obp: [u8; 2],
    wx: u8,
    wy: u8,
    window_triggered: bool,
    window_line: u8,
    sprites: sprites::LineSprites,
    drawing: Box<Frame>,
    displayed: Box<Frame>,
    blank_first_frame: bool,
    stat_enable: u8,
    stat_line: bool,
    lyc: u8,
    line: u8,
    dot: u16,
}

impl Ppu {
    pub(crate) fn after_boot() -> Self {
        Self {
            vram: [0; 0x2000],
            oam: [0; 0xA0],
            lcdc: 0x91,
            scy: 0,
            scx: 0,
            bgp: 0xFC,
            obp: [0xFF; 2],
            wx: 0,
            wy: 0,
            window_triggered: false,
            window_line: 0,
            sprites: sprites::LineSprites::default(),
            drawing: Box::new([[0; SCREEN_WIDTH]; SCREEN_HEIGHT]),
            displayed: Box::new([[0; SCREEN_WIDTH]; SCREEN_HEIGHT]),
            blank_first_frame: false,
            stat_enable: 0,
            stat_line: false,
            lyc: 0,
            line: 0,
            dot: 0,
        }
    }

    pub(crate) fn frame(&self) -> &Frame {
        &self.displayed
    }

    fn enabled(&self) -> bool {
        self.lcdc & 0x80 != 0
    }

    fn ly(&self) -> u8 {
        // LY returns to zero early on the last VBlank line, not at mode 2.
        if self.line == 153 && self.dot >= 4 {
            0
        } else {
            self.line
        }
    }

    fn mode(&self) -> Mode {
        if !self.enabled() {
            Mode::HBlank
        } else if self.line >= VISIBLE_LINES {
            Mode::VBlank
        } else if self.dot < 80 {
            Mode::OamScan
        } else if self.dot < HBLANK_START {
            Mode::Transfer
        } else {
            Mode::HBlank
        }
    }

    // All enabled sources drive a *single* IRQ line. A new source taking
    // over from an active one must not generate a second rising edge.
    fn update_stat(&mut self) -> u8 {
        let mode_source = match self.mode() {
            Mode::HBlank => 0x08,
            Mode::VBlank => 0x10,
            Mode::OamScan => 0x20,
            Mode::Transfer => 0,
        };
        let coincidence = self.ly() == self.lyc && self.stat_enable & 0x40 != 0;
        let active = self.enabled() && (self.stat_enable & mode_source != 0 || coincidence);
        let rising = active && !self.stat_line;
        self.stat_line = active;
        if rising {
            STAT
        } else {
            0
        }
    }

    /// Advance one M-cycle. Return only newly requested IF bits.
    pub(crate) fn tick(&mut self) -> u8 {
        if !self.enabled() {
            return 0;
        }
        let mut requests = 0;
        if self.dot == 0 && self.line < VISIBLE_LINES {
            if self.line == 0 {
                self.window_triggered = false;
                self.window_line = 0;
            }
            // WY is compared at the start of a scanline, independently of WX.
            self.window_triggered |= self.line == self.wy;
        }
        self.dot += 4;
        if self.line < VISIBLE_LINES && !self.blank_first_frame {
            if self.dot == 80 {
                self.sprites.scan(&self.oam, self.line, self.lcdc);
            } else if self.dot == HBLANK_START {
                let colors = self.draw_background_line();
                if self.lcdc & 2 != 0 {
                    self.draw_sprites(&colors);
                }
            }
        }
        if self.dot == DOTS_PER_LINE {
            self.dot = 0;
            self.line = (self.line + 1) % LINES_PER_FRAME;
            if self.line == VISIBLE_LINES {
                if self.blank_first_frame {
                    self.blank_first_frame = false;
                } else {
                    std::mem::swap(&mut self.displayed, &mut self.drawing);
                }
                requests |= VBLANK;
            }
        }
        requests | self.update_stat()
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0x8000..=0x9FFF if self.mode() != Mode::Transfer => {
                self.vram[usize::from(addr - 0x8000)]
            }
            0xFE00..=0xFE9F if self.oam_accessible() => self.oam[usize::from(addr - 0xFE00)],
            0xFF40 => self.lcdc,
            0xFF41 => {
                0x80 | self.stat_enable | (u8::from(self.ly() == self.lyc) << 2) | self.mode() as u8
            }
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly(),
            0xFF45 => self.lyc,
            0xFF47 => self.bgp,
            0xFF48 => self.obp[0],
            0xFF49 => self.obp[1],
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            _ => 0xFF,
        }
    }

    // Only the CPU's OAM port is gated by modes 2 and 3.
    pub(crate) fn dma_write(&mut self, offset: u8, value: u8) {
        self.oam[usize::from(offset)] = value;
    }

    // Both BG/Window and OBJ store a row as two bitplanes, MSB first.
    fn tile_color(&self, tile: usize, x: usize, y: usize) -> u8 {
        let offset = tile * 16 + (y % 8) * 2;
        let bit = 7 - x % 8;
        ((self.vram[offset] >> bit) & 1) | (((self.vram[offset + 1] >> bit) & 1) << 1)
    }

    fn oam_accessible(&self) -> bool {
        matches!(self.mode(), Mode::HBlank | Mode::VBlank)
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) -> u8 {
        match addr {
            0x8000..=0x9FFF if self.mode() != Mode::Transfer => {
                self.vram[usize::from(addr - 0x8000)] = value;
                return 0;
            }
            0xFE00..=0xFE9F if self.oam_accessible() => {
                self.oam[usize::from(addr - 0xFE00)] = value;
                return 0;
            }
            0xFF40 => {
                if self.enabled() && value & 0x80 == 0 {
                    self.dot = 0;
                    self.line = 0;
                    self.displayed.fill([0; SCREEN_WIDTH]);
                    // DMG keeps the display blank for the first scan after restart.
                    self.blank_first_frame = true;
                }
                self.lcdc = value;
            }
            0xFF41 => self.stat_enable = value & 0x78,
            0xFF42 => self.scy = value,
            0xFF43 => self.scx = value,
            0xFF45 => self.lyc = value,
            0xFF47 => self.bgp = value,
            0xFF48 => self.obp[0] = value,
            0xFF49 => self.obp[1] = value,
            0xFF4A => self.wy = value,
            0xFF4B => self.wx = value,
            _ => return 0, // Blocked memory access or read-only LY.
        }
        self.update_stat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_has_154_lines_and_one_vblank_edge() {
        let mut ppu = Ppu::after_boot();
        assert_eq!(ppu.read(0xFF40), 0x91);
        for m in 0..(114 * 154) {
            let line = m / 114;
            let cycle = m % 114;
            let ly = if line == 153 && cycle >= 1 {
                0
            } else {
                line as u8
            };
            let mode = match (line, cycle) {
                (144.., _) => 1,
                (_, 0..=19) => 2,
                (_, 20..=62) => 3,
                _ => 0,
            };
            assert_eq!((ppu.read(0xFF44), ppu.read(0xFF41) & 3), (ly, mode));
            assert_eq!(ppu.tick(), if m + 1 == 114 * 144 { VBLANK } else { 0 });
        }
        assert_eq!((ppu.read(0xFF44), ppu.read(0xFF41)), (0, 0x86));
    }

    #[test]
    fn lcd_off_resets_the_scan_and_preserves_memory_until_restart() {
        let mut ppu = Ppu::after_boot();
        for _ in 0..140 {
            ppu.tick();
        }
        ppu.write(0xFF44, 0);
        assert_eq!(ppu.read(0xFF44), 1);
        ppu.write(0xFF40, 0);
        ppu.write(0xFF41, 0xFF);
        ppu.write(0x9FFF, 0xAB);
        ppu.write(0xFE9F, 0xCD);
        for _ in 0..(114 * 154) {
            assert_eq!(ppu.tick(), 0);
        }
        assert_eq!((ppu.read(0xFF44), ppu.read(0xFF41)), (0, 0xFC));
        assert_eq!(ppu.write(0xFF40, 0x80), STAT);
        assert_eq!(ppu.read(0xFF41) & 3, 2);
        for _ in 0..63 {
            ppu.tick();
        }
        assert_eq!((ppu.read(0x9FFF), ppu.read(0xFE9F)), (0xAB, 0xCD));
    }

    #[test]
    fn stat_sources_share_one_edge_and_register_writes_recompute_it() {
        let mut ppu = Ppu::after_boot();
        assert_eq!(ppu.write(0xFF41, 0x60), STAT); // OAM and coincidence active.
        assert_eq!(ppu.write(0xFF45, 1), 0); // OAM still active.
        for _ in 0..113 {
            assert_eq!(ppu.tick(), 0);
        }
        assert_eq!(ppu.tick(), STAT); // LY becomes 1; mode 2 and coincidence.
        for _ in 0..20 {
            assert_eq!(ppu.tick(), 0);
        }
        assert_eq!(ppu.write(0xFF45, 2), 0); // Mode 3, not coincident.
        assert_eq!(ppu.read(0xFF41) & 4, 0);
        assert_eq!(ppu.write(0xFF45, 1), STAT);
        assert_eq!(ppu.write(0xFF45, 1), 0);
        assert_eq!(ppu.write(0xFF41, 0x28), 0); // HBlank and OAM enabled.
        for _ in 0..42 {
            assert_eq!(ppu.tick(), 0);
        }
        assert_eq!(ppu.tick(), STAT);
        for _ in 0..51 {
            assert_eq!(ppu.tick(), 0);
        } // HBlank -> OAM stays high.
        assert_eq!(ppu.read(0xFF41) & 3, 2);
    }
}
