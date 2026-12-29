use std::sync::LazyLock;
use std::time::Duration;

use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::{Texture, WindowCanvas};

const LOGO: &[u8; 980 * 150 * 3] = include_bytes!("logo.rgb");

fn offset(elapsed: Duration) -> i32 {
    let i = elapsed.as_secs_f64() * 60.0;
    let t = ((i - 3.0) / 51.0).clamp(0.0, 1.0);
    (1140.0 * (1.0 - t).powi(2) * (1.0 + 1.4 * t)).round() as i32
}

// Tabulate boot.cpp's floating-point mix once, including its truncation to bytes.
static COLORS: LazyLock<Vec<[[u8; 3]; 256]>> = LazyLock::new(|| {
    let sample = |v: usize| ((v as f64 - 35.0) / 190.0).clamp(0.0, 1.0);
    (0..256)
        .map(|red| {
            std::array::from_fn(|blue| {
                let r = sample(red);
                let b = sample(blue);
                let w = r.min(b);
                [
                    (255.0 * r) as u8,
                    (24.0 * r + 170.0 * b + 61.0 * w) as u8,
                    (255.0 * b + 62.0 * (r - w)) as u8,
                ]
            })
        })
        .collect()
});

fn render_row(src: &[[u8; 3]], dst: &mut [[u8; 3]], dx: i32) {
    let colors = &*COLORS;
    for (x, pixel) in dst.iter_mut().enumerate() {
        let a = x as i32 - 150;
        let red = src.get((a + dx) as usize).map_or(0, |p| p[0]);
        let blue = src.get((a - dx) as usize).map_or(0, |p| p[2]);
        *pixel = colors[red as usize][blue as usize];
    }
}

fn destination((width, height): (u32, u32)) -> Rect {
    // Only the centered strip at y=285..435 of the 1280x720 frame is nonblack.
    let scale = (width as f64 / 1280.0).min(height as f64 / 720.0);
    let w = (1280.0 * scale).round() as u32;
    let h = (150.0 * scale).round() as u32;
    Rect::new(((width - w) / 2) as i32, ((height - h) / 2) as i32, w, h)
}

pub(super) fn draw(
    canvas: &mut WindowCanvas,
    texture: &mut Texture<'_>,
    elapsed: Duration,
) -> Result<(), String> {
    canvas.set_draw_color(Color::BLACK);
    canvas.clear();
    let dx = offset(elapsed);
    texture.with_lock(None, |pixels, pitch| {
        for (src, dst) in LOGO
            .as_chunks::<{ 980 * 3 }>()
            .0
            .iter()
            .zip(pixels.chunks_exact_mut(pitch))
        {
            render_row(
                src.as_chunks::<3>().0,
                dst[..1280 * 3].as_chunks_mut::<3>().0,
                dx,
            );
        }
    })?;
    canvas.copy(texture, None, destination(canvas.output_size()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_uses_fractional_frames_and_stops_at_center() {
        assert_eq!(offset(Duration::ZERO), 1140);
        assert_eq!(offset(Duration::from_millis(450)), 530);
        assert_eq!(offset(Duration::from_millis(475)), 485);
        assert_eq!(offset(Duration::from_millis(900)), 0);
        assert_eq!(offset(Duration::from_secs(2)), 0);
    }

    #[test]
    fn displaced_channels_clip_to_black_and_recombine() {
        let mut src = [[255; 3]; 980];
        src[0] = [130, 0, 225];
        let mut row = [[255; 3]; 1280];
        render_row(&src, &mut row, 1140);
        assert_eq!(row, [[0; 3]; 1280]);
        render_row(&src, &mut row, 530);
        assert_eq!(row[599], [255, 24, 62]);
        assert_eq!(row[600], [0; 3]);
        assert_eq!(row[679], [0; 3]);
        assert_eq!(row[680], [0, 170, 255]);
        render_row(&src, &mut row, 0);
        assert_eq!(row[149], [0; 3]);
        assert_eq!(row[150], [127, 212, 255]);
        assert_eq!(row[151], [255; 3]);
        assert_eq!(row[1130], [0; 3]);
    }

    #[test]
    fn strip_is_centered_in_the_fitted_reference_frame() {
        assert_eq!(destination((1280, 720)), Rect::new(0, 285, 1280, 150));
        assert_eq!(destination((640, 576)), Rect::new(0, 250, 640, 75));
        assert_eq!(destination((1600, 720)), Rect::new(160, 285, 1280, 150));
    }
}
