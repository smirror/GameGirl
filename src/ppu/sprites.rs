use super::{Ppu, SCREEN_WIDTH};

#[derive(Default)]
pub(super) struct LineSprites {
    entries: [[u8; 4]; 10],
    len: usize,
    height: u8,
}

crate::state::fields!(
    LineSprites {
        entries,
        len,
        height
    },
    |s| s.len <= s.entries.len() && (matches!(s.height, 8 | 16) || (s.height == 0 && s.len == 0))
);

impl LineSprites {
    pub(super) fn valid_for(&self, line: u8) -> bool {
        self.entries[..self.len]
            .iter()
            .all(|entry| (line + 16).wrapping_sub(entry[0]) < self.height)
    }

    /// Each object fetch takes six dots. Only the first object to interrupt
    /// a given background or Window tile also waits for the fetcher to yield.
    pub(super) fn fetch_dots(&self, scx: u8, window: Option<i16>) -> u16 {
        let mut dots = 0;
        let mut previous = None;
        for &[_, x, _, _] in &self.x_order()[..self.len] {
            if x >= 168 {
                break; // Sorted; remaining objects never trigger a fetch.
            }
            let left = i16::from(x) - 8;
            let origin = window.filter(|&wx| left >= wx);
            let pos = left - origin.unwrap_or(-i16::from(scx));
            let tile = (origin, pos.div_euclid(8));
            if previous != Some(tile) {
                dots += 5u16.saturating_sub(pos.rem_euclid(8) as u16);
                previous = Some(tile);
            }
            dots += 6;
        }
        dots
    }

    /// Approximate mode 2 with one snapshot at its end. The scan tests Y
    /// only: even an object entirely outside the horizontal viewport counts.
    pub(super) fn scan(&mut self, oam: &[u8; 160], line: u8, lcdc: u8) {
        self.len = 0;
        self.height = if lcdc & 4 == 0 { 8 } else { 16 };
        for &entry in oam.as_chunks::<4>().0 {
            if (line + 16).wrapping_sub(entry[0]) < self.height {
                self.entries[self.len] = entry;
                self.len += 1;
                if self.len == self.entries.len() {
                    break;
                }
            }
        }
    }

    // Fetches follow X even when native CGB display priority follows OAM.
    fn x_order(&self) -> [[u8; 4]; 10] {
        let mut entries = self.entries;
        entries[..self.len].sort_by_key(|entry| entry[1]);
        entries
    }
}

impl Ppu {
    pub(super) fn draw_sprites(&mut self, background: &[u8; SCREEN_WIDTH]) {
        let mut claimed = [false; SCREEN_WIDTH];
        let height = self.sprites.height;
        let entries = if self.color.as_ref().is_some_and(|video| video.opri == 0) {
            self.sprites.entries
        } else {
            self.sprites.x_order()
        };
        for &[y, x, tile, flags] in &entries[..self.sprites.len] {
            let mut row = self.line + 16 - y;
            if flags & 0x40 != 0 {
                row = height - 1 - row;
            }
            let tile = if height == 16 {
                (tile & 0xFE) | (row >> 3)
            } else {
                tile
            };
            let palette = self.obp[usize::from((flags >> 4) & 1)];
            for col in 0..8 {
                let Some(screen_x) = (usize::from(x) + col).checked_sub(8) else {
                    continue;
                };
                if screen_x >= SCREEN_WIDTH || claimed[screen_x] {
                    continue;
                }
                let u = if flags & 0x20 == 0 { col } else { 7 - col };
                let color = self.tile_color(usize::from(tile), u, usize::from(row), flags);
                if color == 0 {
                    continue;
                }
                // Resolve OBJ vs OBJ first. A winner behind a nonzero BG or
                // Window pixel still prevents lower-priority objects showing.
                claimed[screen_x] = true;
                let bg = background[screen_x];
                if self.lcdc & 1 == 0 || bg & 3 == 0 || (flags | bg) & 0x80 == 0 {
                    let line = usize::from(self.line);
                    self.drawing[line][screen_x] = (palette >> (color * 2)) & 3;
                    if let Some(video) = &mut self.color {
                        video.drawing[line][screen_x] = video.obj.pixel(flags, color);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ppu() -> Ppu {
        let mut ppu = Ppu::after_boot();
        ppu.write(0xFF40, 0x93);
        ppu.write(0xFF48, 0xE4);
        ppu.write(0xFF49, 0x1B);
        ppu.write(0x8010, 0xFF); // Tile 1: color 1
        ppu.write(0x8021, 0xFF); // Tile 2: color 2
        ppu
    }

    fn render(ppu: &mut Ppu) -> [u8; SCREEN_WIDTH] {
        let line = usize::from(ppu.line);
        while ppu.line as usize == line {
            ppu.tick();
        }
        ppu.drawing[line]
    }

    #[test]
    fn first_ten_y_matches_win_even_when_hidden_horizontally() {
        let mut ppu = ppu();
        for i in 0..10 {
            ppu.oam[i * 4] = 16;
        }
        ppu.oam[40..44].copy_from_slice(&[16, 8, 1, 0]);
        assert_eq!(render(&mut ppu)[0], 0);
        ppu.oam[0] = 0;
        ppu.write(0x8012, 0xFF);
        assert_eq!(render(&mut ppu)[0], 1);
    }

    #[test]
    fn smaller_x_then_oam_order_and_transparency_decide_priority() {
        let mut ppu = ppu();
        ppu.oam[..12].copy_from_slice(&[16, 10, 1, 0, 16, 8, 2, 0, 16, 10, 2, 0]);
        ppu.write(0x8021, 0xEF); // transparent at x=3
        assert_eq!(&render(&mut ppu)[..10], &[2, 2, 2, 1, 2, 2, 2, 2, 1, 1]);
    }

    #[test]
    fn behind_window_uses_raw_colors_even_if_palette_maps_them_to_white() {
        let mut ppu = ppu();
        ppu.write(0xFF40, 0xF3);
        ppu.write(0xFF4B, 7);
        ppu.write(0xFF47, 0x03); // color 0 black, color 1 white
        ppu.write(0x9C00, 3);
        ppu.write(0x8030, 0x80);
        ppu.oam[..8].copy_from_slice(&[16, 8, 1, 0x80, 16, 8, 2, 0]);
        assert_eq!(&render(&mut ppu)[..2], &[0, 1]);
    }

    #[test]
    fn tall_sprite_masks_tile_bit_zero_and_flips_both_axes_before_palette_lookup() {
        let mut ppu = ppu();
        ppu.write(0xFF40, 0x96); // no background
        ppu.write(0x803E, 0x80); // bottom row of the pair, left edge
        ppu.oam[..8].copy_from_slice(&[16, 8, 3, 0x70, 16, 16, 3, 0]);
        let pixels = render(&mut ppu);
        assert_eq!(pixels[..7], [0; 7]);
        assert_eq!(pixels[7], 2); // OBP1 maps 1 to 2
        assert_eq!(pixels[8..16], [2; 8]); // OBP0, tile 2
    }

    #[test]
    fn partially_visible_sprites_clip_at_top_left_and_right() {
        let mut ppu = ppu();
        ppu.write(0x801E, 1);
        ppu.oam[..8].copy_from_slice(&[9, 1, 1, 0, 16, 167, 2, 0]);
        let pixels = render(&mut ppu);
        assert_eq!((pixels[0], pixels[159]), (1, 2));
        assert_eq!(pixels[1..159], [0; 158]);
    }
}
