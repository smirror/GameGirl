const TILES: &[u8; 41 * 64] = include_bytes!("bg2.chr");
const MAP: &[u8; 32 * 32] = include_bytes!("bg2.map");
const STRIDE: usize = 240 * 3;
const PALETTES: &[u8; 138 * 46 * 2] = include_bytes!("palette.bin");

fn palette(frame: usize, alpha: u16) -> [[u8; 3]; 46] {
    // Use the supplied BGR555 values: floating-point contraction can change rounding.
    std::array::from_fn(|index| {
        let offset = (frame * 46 + index) * 2;
        let color = u16::from_le_bytes([PALETTES[offset], PALETTES[offset + 1]]);
        [0, 5, 10].map(|shift| {
            // Blend against black in five bits before expanding to RGB24.
            let value = (color >> shift) & 31;
            (value * alpha / 16 * 255 / 31) as u8
        })
    })
}

/// Draw BG2 over the already quantized 240×160 RGB24 frame.
#[allow(clippy::approx_constant)] // Keep render.cpp's literals before rounding the scanline steps.
pub(super) fn overlay(frame: usize, pixels: &mut [u8]) {
    let t = ((frame as f64 - 55.0) / 16.0).clamp(0.0, 1.0);
    let rise = (t * 1.570796327).sin();
    let height = (2.0 + 14.0 * rise).round() as usize;
    let bottom = (93.0 + 14.0 * rise).round() as usize;
    let alpha = (16.0 * (t * 2.4).min(1.0)).round() as u16;
    let colors = palette(frame, alpha);
    let rows = &mut pixels[(bottom - height) * STRIDE..bottom * STRIDE];
    for (line, row) in rows.as_chunks_mut::<STRIDE>().0.iter_mut().enumerate() {
        let v = (line as f64 + 0.5) / height as f64;
        let scale =
            0.48 + 0.52 * rise + 0.4 * (1.0 - rise) * (v - 0.5) + 0.09 * (t * 3.14159265).sin();
        // Center the 160-pixel source on the screen using 8.8 pixel-center sampling.
        let pa = (256.0 / scale).round() as i32;
        let origin = 80 * 256 - 120 * pa + pa / 2;
        let y = (v * 16.0) as usize;
        for (column, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let x = ((origin + column as i32 * pa) >> 8) as usize;
            if x >= 256 {
                continue;
            }
            let tile = MAP[y / 8 * 32 + x / 8] as usize;
            let index = TILES[tile * 64 + y % 8 * 8 + x % 8] as usize;
            if index != 0 {
                *pixel = colors[index];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_supplied_palette_rounding() {
        assert_eq!(palette(77, 16)[32], [156, 197, 238]);
    }

    #[test]
    fn compressed_letters_preserve_transparent_pixels() {
        let mut pixels = vec![123; STRIDE * 160];
        overlay(58, &mut pixels);
        let start = 95 * STRIDE + 63 * 3;
        assert_eq!(&pixels[start - 3..start], &[123; 3]);
        assert_eq!(&pixels[start..start + 3], &[98, 16, 57]);
        assert!(pixels[..91 * STRIDE].iter().all(|&byte| byte == 123));
    }

    #[test]
    fn white_sweep_reaches_the_left_edge_first() {
        let mut pixels = vec![0; STRIDE * 160];
        let left = 95 * STRIDE + 51 * 3;
        let right = 95 * STRIDE + 196 * 3;
        overlay(77, &mut pixels);
        assert_eq!(&pixels[left..left + 3], &[255; 3]);
        assert_eq!(&pixels[right..right + 3], &[41, 197, 255]);
        overlay(137, &mut pixels);
        assert_eq!(&pixels[right..right + 3], &[255; 3]);
    }
}
