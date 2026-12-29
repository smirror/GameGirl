//! DMG and CGB scanlines with fetch delays calculated at the end of OAM search.
//! The CPU observes the resulting dot boundaries at M-cycle granularity.

use crate::cgb::{ColorFrame, ColorVideo};

mod background;
mod oam;
mod sprites;

pub(crate) use oam::OamAccess;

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
const OAM_DOTS: u16 = 80;
const TRANSFER_DOTS: u16 = 172;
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
    color: Option<ColorVideo>,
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
    coincidence: bool,
    lyc: u8,
    line: u8,
    dot: u16,
    hblank_dot: u16,
}

crate::state::fields!(Ppu {
    vram, oam, lcdc, scy, scx, bgp, obp, wx, wy, window_triggered, window_line,
    sprites, drawing, displayed, blank_first_frame, stat_enable, stat_line,
    coincidence, lyc, line, dot, hblank_dot; hardware: color
}, |p| p.line < LINES_PER_FRAME && p.dot.is_multiple_of(4)
    && p.dot < if p.startup_line() { DOTS_PER_LINE - 4 } else { DOTS_PER_LINE }
    && (250..=375).contains(&p.hblank_dot) && p.stat_enable & !0x78 == 0
    && (p.enabled() || (p.line == 0 && p.dot == 0))
    && p.window_line <= VISIBLE_LINES
    && ((p.line == 0 && p.dot == 0) || p.window_line <= p.line + 1)
    && (p.line >= VISIBLE_LINES || p.dot < p.transfer_start() || p.sprites.valid_for(p.line))
    && p.drawing.iter().chain(p.displayed.iter()).flatten().all(|&pixel| pixel < 4)
);

impl Ppu {
    pub(crate) fn after_boot() -> Self {
        Self {
            vram: [0; 0x2000],
            color: None,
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
            coincidence: true,
            lyc: 0,
            line: 0,
            dot: 0,
            hblank_dot: OAM_DOTS + TRANSFER_DOTS,
        }
    }

    pub(crate) fn frame(&self) -> &Frame {
        &self.displayed
    }

    pub(crate) fn after_cgb_boot() -> Self {
        Self {
            color: Some(ColorVideo::after_boot()),
            ..Self::after_boot()
        }
    }

    pub(crate) fn color_frame(&self) -> Option<&ColorFrame> {
        self.color.as_ref().map(|video| video.displayed.as_ref())
    }

    pub(crate) fn hblank(&self) -> bool {
        self.enabled() && self.line < VISIBLE_LINES && self.dot >= self.hblank_dot
    }

    pub(crate) fn enabled(&self) -> bool {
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

    // DMG skips the first OAM scan after LCD enable. The first line is
    // one M-cycle short, but the fetcher starts two dots late relative
    // to that shortened line (mooneye lcdon_timing-GS).
    fn startup_line(&self) -> bool {
        self.blank_first_frame && self.line == 0
    }

    fn transfer_start(&self) -> u16 {
        if self.startup_line() {
            OAM_DOTS - 4 + 2
        } else {
            OAM_DOTS
        }
    }

    fn mode(&self) -> Mode {
        self.mode_at(self.dot)
    }

    fn mode_at(&self, dot: u16) -> Mode {
        if !self.enabled() {
            Mode::HBlank
        } else if self.line >= VISIBLE_LINES {
            Mode::VBlank
        } else if dot < self.transfer_start() {
            if self.startup_line() {
                Mode::HBlank
            } else {
                Mode::OamScan
            }
        } else if dot < self.hblank_dot {
            Mode::Transfer
        } else {
            Mode::HBlank
        }
    }

    fn window_origin(&self) -> Option<i16> {
        (self.window_triggered
            && self.lcdc & 0x20 != 0
            && (self.color.is_some() || self.lcdc & 1 != 0)
            && self.wx <= 166)
            .then_some(i16::from(self.wx) - 7)
    }

    fn transfer_end(&self) -> u16 {
        // The initial coarse tile may have up to seven pixels to discard.
        // Starting the Window restarts the fetcher, costing another six dots.
        let window = self.window_origin();
        let mut end = self.transfer_start() + TRANSFER_DOTS + u16::from(self.scx & 7);
        if window.is_some() {
            end += 6;
        }
        if self.lcdc & 2 != 0 {
            end += self.sprites.fetch_dots(self.scx, window);
        }
        end
    }

    // All enabled sources drive a *single* IRQ line. A new source taking
    // over from an active one must not generate a second rising edge.
    fn update_stat(&mut self) -> u8 {
        if !self.enabled() {
            // Stopping the comparator freezes STAT.2 and its contribution
            // to an already high IRQ line, even though LY resets to zero.
            self.stat_line &= self.coincidence && self.stat_enable & 0x40 != 0;
            return 0;
        }
        self.coincidence = self.ly() == self.lyc;
        let mode_source = match self.mode() {
            // The initial mode bits are zero, but no HBlank has begun.
            Mode::HBlank if self.startup_line() && self.dot < self.transfer_start() => 0,
            Mode::HBlank => 0x08,
            // DMG pulses the OAM source at VBlank entry, without showing mode 2.
            Mode::VBlank if self.line == VISIBLE_LINES && self.dot == 0 && self.color.is_none() => {
                0x10 | 0x20
            }
            Mode::VBlank => 0x10,
            Mode::OamScan => 0x20,
            Mode::Transfer => 0,
        };
        let active = self.stat_enable & mode_source != 0
            || (self.coincidence && self.stat_enable & 0x40 != 0);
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
        if self.line < VISIBLE_LINES {
            let start = self.transfer_start();
            if self.dot >= start && self.dot - 4 < start {
                self.sprites.scan(&self.oam, self.line, self.lcdc);
                self.hblank_dot = self.transfer_end();
            } else if self.dot >= self.hblank_dot && self.dot - 4 < self.hblank_dot {
                let colors = self.draw_background_line();
                if self.lcdc & 2 != 0 {
                    self.draw_sprites(&colors);
                }
            }
        }
        let line_dots = if self.startup_line() {
            DOTS_PER_LINE - 4
        } else {
            DOTS_PER_LINE
        };
        if self.dot == line_dots {
            self.dot = 0;
            self.line = (self.line + 1) % LINES_PER_FRAME;
            if self.line == VISIBLE_LINES {
                if self.blank_first_frame {
                    self.blank_first_frame = false;
                } else {
                    std::mem::swap(&mut self.displayed, &mut self.drawing);
                    if let Some(video) = &mut self.color {
                        std::mem::swap(&mut video.displayed, &mut video.drawing);
                    }
                }
                requests |= VBLANK;
            }
        }
        requests | self.update_stat()
    }

    /// STAT samples the last dot before a mode change. At the end of a
    /// visible line LY has advanced but neither line compares equal yet.
    pub(crate) fn sample_read(&self, addr: u16) -> u8 {
        if addr == 0xFF41 && self.dot == 0 && (1..=VISIBLE_LINES).contains(&self.line) {
            return 0x80 | self.stat_enable | Mode::HBlank as u8;
        }
        // Reads lock as soon as the PPU claims a port, but only reopen
        // after the last dot of transfer has passed.
        let mut mode = self.mode_at(self.dot.saturating_sub(1));
        if addr != 0xFF41 && self.mode() == Mode::Transfer {
            mode = Mode::Transfer;
        }
        self.read_in_mode(addr, mode)
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        self.read_in_mode(addr, self.mode())
    }

    fn read_in_mode(&self, addr: u16, mode: Mode) -> u8 {
        match addr {
            0x8000..=0x9FFF if mode != Mode::Transfer => {
                self.vram_bank(self.vbk())[usize::from(addr - 0x8000)]
            }
            0xFE00..=0xFE9F if matches!(mode, Mode::HBlank | Mode::VBlank) => {
                self.oam[usize::from(addr - 0xFE00)]
            }
            0xFF40 => self.lcdc,
            0xFF41 => 0x80 | self.stat_enable | (u8::from(self.coincidence) << 2) | mode as u8,
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly(),
            0xFF45 => self.lyc,
            0xFF47 => self.bgp,
            0xFF48 => self.obp[0],
            0xFF49 => self.obp[1],
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            0xFF4F | 0xFF68..=0xFF6C => self
                .color
                .as_ref()
                .map_or(0xFF, |video| video.read(addr, mode == Mode::Transfer)),
            _ => 0xFF,
        }
    }

    // The DMG scanner reads two objects (one 8-byte row) per M-cycle.
    // Sample the row at the CPU bus boundary, not the low byte of its address.
    pub(crate) fn oam_conflict(&mut self, access: OamAccess) {
        if self.color.is_none() && self.mode() == Mode::OamScan {
            oam::corrupt(&mut self.oam, usize::from(self.dot / 4), access);
        }
    }

    // Only the CPU's OAM port is gated by modes 2 and 3.
    pub(crate) fn dma_write(&mut self, offset: u8, value: u8) {
        self.oam[usize::from(offset)] = value;
    }

    fn vbk(&self) -> u8 {
        self.color.as_ref().map_or(0, |video| video.vbk)
    }

    fn vram_bank(&self, bank: u8) -> &[u8; 0x2000] {
        match &self.color {
            Some(video) if bank & 1 != 0 => &video.bank1,
            _ => &self.vram,
        }
    }

    pub(crate) fn write_vram(&mut self, offset: u16, value: u8) {
        let bank = match &mut self.color {
            Some(video) if video.vbk != 0 => &mut *video.bank1,
            _ => &mut self.vram,
        };
        bank[usize::from(offset)] = value;
    }

    // Both BG/Window and OBJ store a row as two bitplanes, MSB first.
    fn tile_color(&self, tile: usize, x: usize, y: usize, flags: u8) -> u8 {
        let vram = self.vram_bank(flags >> 3);
        let offset = tile * 16 + (y % 8) * 2;
        let bit = 7 - x % 8;
        ((vram[offset] >> bit) & 1) | (((vram[offset + 1] >> bit) & 1) << 1)
    }

    /// A CPU write can complete on the handover into OAM search or from
    /// OAM search to transfer, even though reads are already blocked.
    pub(crate) fn sample_write(&mut self, addr: u16, value: u8) -> u8 {
        let mode = if self.dot == 0 || self.dot == self.transfer_start() {
            Mode::HBlank
        } else {
            self.mode_at(self.dot - 1)
        };
        self.write_in_mode(addr, value, mode)
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) -> u8 {
        self.write_in_mode(addr, value, self.mode())
    }

    fn write_in_mode(&mut self, addr: u16, value: u8, mode: Mode) -> u8 {
        match addr {
            0x8000..=0x9FFF if mode != Mode::Transfer => {
                self.write_vram(addr - 0x8000, value);
                return 0;
            }
            0xFE00..=0xFE9F if matches!(mode, Mode::HBlank | Mode::VBlank) => {
                self.oam[usize::from(addr - 0xFE00)] = value;
                return 0;
            }
            0xFF40 => {
                if self.enabled() && value & 0x80 == 0 {
                    self.dot = 0;
                    self.line = 0;
                    self.displayed.fill([0; SCREEN_WIDTH]);
                    // DMG keeps the display blank for the first scan after restart.
                    self.blank_first_frame = self.color.is_none();
                    if let Some(video) = &mut self.color {
                        video.displayed.fill([0x7FFF; SCREEN_WIDTH]);
                    }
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
            0xFF4F | 0xFF68..=0xFF6C => {
                if let Some(video) = &mut self.color {
                    video.write(addr, value, mode == Mode::Transfer);
                }
                return 0;
            }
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
    fn fine_scroll_window_and_obj_delay_stat_and_memory_ports_not_ly() {
        // (fine scroll, Window X, sprite X positions, expected HBlank dot)
        for (scx, wx, objects, end) in [
            (0, 167, &[][..], 252),
            (7, 167, &[], 259),
            (1, 7, &[], 259),
            (0, 166, &[8], 269),
            (0, 167, &[8, 10], 269), // share a background fetch
            (0, 167, &[8, 16], 274),
            (0, 167, &[0, 168], 263), // left-hidden fetch, no right fetch
            (5, 87, &[8, 88], 280),   // Window has its own alignment
        ] {
            // Use a regular scanline, not the shortened LCD startup line.
            let mut ppu = Ppu::after_boot();
            ppu.write(0xFF43, scx);
            ppu.write(0xFF4B, wx);
            for (i, &x) in objects.iter().enumerate() {
                ppu.oam[i * 4] = 16;
                ppu.oam[i * 4 + 1] = x;
            }
            ppu.write(0xFF41, 8);
            ppu.write(0xFF40, 0xB3);
            while ppu.dot + 4 < end {
                assert_eq!(ppu.tick(), 0);
            }
            assert_eq!(ppu.hblank_dot, end);
            assert_eq!(ppu.read(0xFF41) & 3, 3);
            ppu.write(0x8000, 0x42);
            ppu.write(0xFE9F, 0x42);
            assert_eq!((ppu.read(0x8000), ppu.read(0xFE9F)), (255, 255));
            assert_eq!(ppu.tick(), STAT);
            assert_eq!(ppu.read(0xFF41) & 3, 0);
            assert_eq!((ppu.read(0x8000), ppu.read(0xFE9F)), (0, 0));
            assert_eq!(
                ppu.sample_read(0xFF41) & 3,
                if end % 4 == 0 { 3 } else { 0 }
            );
            while ppu.line == 0 {
                assert_eq!(ppu.tick(), 0);
            }
            assert_eq!((ppu.line, ppu.dot), (1, 0));
        }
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
        assert_eq!((ppu.read(0xFF44), ppu.read(0xFF41)), (0, 0xF8));
        assert_eq!(ppu.write(0xFF40, 0x80), STAT); // LY=LYC again.
        assert_eq!(ppu.read(0xFF41), 0xFC);
        for _ in 0..63 {
            ppu.tick();
        }
        assert_eq!((ppu.read(0x9FFF), ppu.read(0xFE9F)), (0xAB, 0xCD));
    }

    #[test]
    fn lcd_restart_only_requests_stat_for_a_new_coincidence() {
        for matched in [false, true] {
            for matches_after in [false, true] {
                let mut ppu = Ppu::after_boot();
                ppu.write(0xFF45, u8::from(!matched));
                ppu.write(0xFF41, 0x40);
                assert_eq!(ppu.write(0xFF40, 0), 0);
                assert_eq!(ppu.write(0xFF45, u8::from(!matches_after)), 0);
                assert_eq!(ppu.read(0xFF41) & 4 != 0, matched);
                let expected = if !matched && matches_after { STAT } else { 0 };
                assert_eq!(ppu.write(0xFF40, 0x80), expected);
                assert_eq!(ppu.read(0xFF41) & 4 != 0, matches_after);
                assert_eq!(ppu.tick(), 0);
            }
        }
    }

    #[test]
    fn vblank_oam_pulse_shares_the_stat_edge_detector() {
        for (sources, request) in [(0x20, STAT), (0x30, STAT), (0x28, 0)] {
            let mut ppu = Ppu::after_boot();
            ppu.line = VISIBLE_LINES - 1;
            ppu.dot = DOTS_PER_LINE - 4;
            ppu.write(0xFF41, sources);
            assert_eq!(ppu.tick(), VBLANK | request);
            assert_eq!(ppu.read(0xFF41) & 3, 1);
            assert_eq!(ppu.tick(), 0);
            assert_eq!(ppu.stat_line, sources & 0x10 != 0);
        }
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
