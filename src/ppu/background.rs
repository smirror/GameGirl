use super::Ppu;

impl Ppu {
    /// Sample VRAM and registers at the mode 3 -> 0 boundary. This preserves
    /// changes between lines, not changes partway through a tile fetch.
    pub(super) fn draw_background_line(&mut self) {
        let pixels = &mut self.drawing[usize::from(self.line)];
        if self.lcdc & 1 == 0 {
            pixels.fill(0); // On DMG, disabling BG gives white regardless of BGP.
            return;
        }

        let y = usize::from(self.scy.wrapping_add(self.line));
        let map = if self.lcdc & 0x08 == 0 {
            0x1800
        } else {
            0x1C00
        };
        let map_row = map + (y / 8) * 32;
        let tile_row = (y % 8) * 2;
        for (x, pixel) in pixels.iter_mut().enumerate() {
            let x = usize::from(self.scx.wrapping_add(x as u8));
            let id = self.vram[map_row + x / 8];
            // LCDC.4 selects unsigned indices from $8000 or signed indices
            // relative to $9000. Both modes share the tiles at $8800-$8FFF.
            let tile = if self.lcdc & 0x10 != 0 {
                usize::from(id)
            } else {
                (256 + i16::from(id as i8)) as usize
            };
            let offset = tile * 16 + tile_row;
            let bit = 7 - x % 8;
            let lo = (self.vram[offset] >> bit) & 1;
            let hi = (self.vram[offset + 1] >> bit) & 1;
            let color = (hi << 1) | lo;
            *pixel = (self.bgp >> (color * 2)) & 3;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ppu::{FRAME_M_CYCLES, SCREEN_WIDTH, VBLANK};

    #[test]
    fn bitplanes_are_msb_first_and_bgp_maps_all_four_colors() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0x8000, 0b0101_1010);
        ppu.write(0x8001, 0b0011_1100);
        ppu.write(0xFF47, 0xE4);
        ppu.draw_background_line();
        assert_eq!(ppu.drawing[0][..8], [0, 1, 2, 3, 3, 2, 1, 0]);
        ppu.write(0xFF47, 0x1B);
        ppu.draw_background_line();
        assert_eq!(ppu.drawing[0][..8], [3, 2, 1, 0, 0, 1, 2, 3]);
        ppu.write(0xFF40, 0x90);
        ppu.draw_background_line();
        assert_eq!(ppu.drawing[0], [0; SCREEN_WIDTH]);
    }

    #[test]
    fn tile_data_addressing_selects_distinct_and_shared_regions() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF47, 0xE4);
        for (addr, color) in [
            (0x8000, 1),
            (0x8800, 2),
            (0x8FF0, 3),
            (0x9000, 2),
            (0x97F0, 3),
        ] {
            ppu.write(addr, (color & 1) << 7);
            ppu.write(addr + 1, (color >> 1) << 7);
        }
        for (id, unsigned, signed) in [(0, 1, 2), (127, 0, 3), (128, 2, 2), (255, 3, 3)] {
            ppu.write(0x9800, id);
            for (control, expected) in [(0x91, unsigned), (0x81, signed)] {
                ppu.write(0xFF40, control);
                ppu.draw_background_line();
                assert_eq!(ppu.drawing[0][0], expected);
            }
        }
    }

    #[test]
    fn high_map_and_fine_scroll_wrap_at_both_edges_of_the_map() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF40, 0x99);
        ppu.write(0xFF47, 0xE4);
        ppu.write(0xFF42, 255);
        ppu.write(0xFF43, 255);
        ppu.write(0x9FFF, 1);
        ppu.write(0x9FE0, 2);
        ppu.write(0x9C1F, 3);
        ppu.write(0x801E, 0x01);
        ppu.write(0x802F, 0x80);
        ppu.write(0x8030, 0x01);
        ppu.write(0x8031, 0x01);
        ppu.draw_background_line();
        ppu.line = 1;
        ppu.draw_background_line();
        assert_eq!(ppu.drawing[0][..2], [1, 2]);
        assert_eq!(ppu.drawing[1][..2], [3, 0]);
    }

    #[test]
    fn palette_changes_affect_future_lines_not_the_displayed_frame() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF47, 1);
        for _ in 0..63 {
            ppu.tick();
        }
        ppu.write(0xFF47, 2);
        for _ in 63..(144 * 114 - 1) {
            ppu.tick();
        }
        assert_eq!(ppu.frame()[0][0], 0);
        assert_eq!(ppu.tick(), VBLANK);
        assert_eq!(ppu.frame()[0], [1; SCREEN_WIDTH]);
        assert_eq!(ppu.frame()[1], [2; SCREEN_WIDTH]);
        ppu.write(0xFF47, 3);
        for _ in 1..FRAME_M_CYCLES {
            ppu.tick();
        }
        assert_eq!(ppu.frame()[0][0], 1);
        assert_eq!(ppu.tick(), VBLANK);
        assert_eq!(ppu.frame()[0][0], 3);
        ppu.write(0xFF40, 0);
        assert!(ppu.frame().iter().flatten().all(|&pixel| pixel == 0));
    }
}
