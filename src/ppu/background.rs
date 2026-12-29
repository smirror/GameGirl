use super::{Ppu, SCREEN_WIDTH};

impl Ppu {
    /// Sample VRAM and registers at the mode 3 -> 0 boundary. This preserves
    /// changes between lines, not changes partway through a tile fetch.
    pub(super) fn draw_background_line(&mut self) -> [u8; SCREEN_WIDTH] {
        let mut colors = [0; SCREEN_WIDTH];
        let line = usize::from(self.line);
        if self.lcdc & 1 == 0 && self.color.is_none() {
            self.drawing[line].fill(0); // Disables both BG and Window on DMG.
            return colors;
        }

        let window = self.window_origin().is_some();
        for (screen_x, color) in colors.iter_mut().enumerate() {
            let (x, y, map_bit) = if window && screen_x + 7 >= usize::from(self.wx) {
                (
                    screen_x + 7 - usize::from(self.wx),
                    usize::from(self.window_line),
                    0x40,
                )
            } else {
                (
                    usize::from(self.scx.wrapping_add(screen_x as u8)),
                    usize::from(self.scy.wrapping_add(self.line)),
                    0x08,
                )
            };
            let map = if self.lcdc & map_bit == 0 {
                0x1800
            } else {
                0x1C00
            };
            let entry = map + (y / 8) * 32 + x / 8;
            let id = self.vram[entry];
            let flags = self.color.as_ref().map_or(0, |video| video.bank1[entry]);
            let x = if flags & 0x20 != 0 { x ^ 7 } else { x };
            let y = if flags & 0x40 != 0 { y ^ 7 } else { y };
            // LCDC.4 selects unsigned indices from $8000 or signed indices
            // relative to $9000. Both modes share the tiles at $8800-$8FFF.
            let tile = if self.lcdc & 0x10 != 0 {
                usize::from(id)
            } else {
                (256 + i16::from(id as i8)) as usize
            };
            *color = self.tile_color(tile, x, y, flags);
            self.drawing[line][screen_x] = (self.bgp >> (*color * 2)) & 3;
            if let Some(video) = &mut self.color {
                video.drawing[line][screen_x] = video.bg.pixel(flags, *color);
                // Preserve the unpaletted index and tile priority for OBJ mixing.
                *color |= flags & 0x80;
            }
        }
        // Only lines containing visible Window pixels consume a map row.
        if window {
            self.window_line += 1;
        }
        colors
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
    fn window_origin_clips_at_both_edges_and_ignores_bg_scroll() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF40, 0xF1);
        ppu.write(0xFF47, 0xE4);
        ppu.write(0xFF42, 31);
        ppu.write(0xFF43, 128);
        ppu.write(0x9C00, 1);
        ppu.write(0x8010, 0x81);
        ppu.window_triggered = true;
        for (wx, x) in [(0, 0), (7, 0), (10, 3), (166, 159)] {
            ppu.window_line = 0;
            ppu.write(0xFF4B, wx);
            let colors = ppu.draw_background_line();
            assert_eq!(colors[x], 1);
            assert!(colors[..x].iter().all(|&c| c == 0));
        }
        ppu.window_line = 0;
        ppu.write(0xFF4B, 167);
        assert_eq!(ppu.draw_background_line(), [0; SCREEN_WIDTH]);
        assert_eq!(ppu.window_line, 0);
    }

    #[test]
    fn window_latches_wy_pauses_when_hidden_and_resets_next_frame() {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF40, 0xB9); // Low Window map, high BG map.
        ppu.write(0xFF4A, 1);
        ppu.write(0xFF4B, 7);
        ppu.write(0xFF47, 0xE4);
        ppu.write(0x9800, 1);
        ppu.write(0x8010, 0x80);
        ppu.write(0x8013, 0x80);
        for _ in 0..(2 * 114) {
            ppu.tick();
        }
        assert_eq!(ppu.drawing[0][0], 0);
        assert_eq!(ppu.drawing[1][0], 1);
        ppu.write(0xFF4A, 100); // Changing WY does not cancel the latch.
        ppu.write(0xFF40, 0x99);
        for _ in 0..114 {
            ppu.tick();
        }
        assert_eq!(ppu.window_line, 1);
        ppu.write(0xFF40, 0xB9);
        for _ in 0..114 {
            ppu.tick();
        }
        assert_eq!(ppu.drawing[3][0], 2);
        for _ in 4 * 114..FRAME_M_CYCLES + 63 {
            ppu.tick();
        }
        assert_eq!(ppu.window_line, 0);
        assert_eq!(ppu.drawing[0][0], 0);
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
