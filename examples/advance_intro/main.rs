//! Standalone preview, not a GBA emulator or a selectable GB boot ROM.
//! cargo run --release --features window --example advance_intro -- --audio
mod affine;
// Use the desktop's actual SDL output and clock but not its GameBoy sessions.
#[allow(dead_code)]
#[path = "../../src/audio.rs"]
mod audio;
#[path = "../../src/window/intro/clock.rs"]
mod clock;

use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::ScaleMode;
use std::time::Duration;

const WIDTH: usize = 240;
const HEIGHT: usize = 160;
const LOGO_ROWS: usize = 25;
const ADVANCE_PCM: &[u8; 62_400 * 4] = include_bytes!("Crystal-GBA.pcm");
const ADVANCE: clock::Cue = clock::Cue {
    pcm: ADVANCE_PCM,
    to_merge: Duration::from_millis(167),
};

fn render(frame: usize, pixels: &mut [u8]) {
    // base.mp4 scaled to 240x135 with area filtering, padded at y=3, then
    // quantized like render.cpp. Only y=58..83 contains nonblack pixels.
    // The first 138x25 little-endian row indices reference unique BGR555 rows.
    let (indices, rows) = include_bytes!("upper.bgr555").split_at(138 * LOGO_ROWS * 2);
    let indices = indices.as_chunks::<{ LOGO_ROWS * 2 }>().0;
    let rows = rows.as_chunks::<{ WIDTH * 2 }>().0;
    pixels.fill(0);
    let dst = &mut pixels[58 * WIDTH * 3..];
    for (index, row) in indices[frame]
        .as_chunks::<2>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<{ WIDTH * 3 }>().0)
    {
        let src = &rows[u16::from_le_bytes(*index) as usize];
        for (color, pixel) in src
            .as_chunks::<2>()
            .0
            .iter()
            .zip(row.as_chunks_mut::<3>().0)
        {
            let color = u16::from_le_bytes(*color);
            *pixel = [0, 5, 10].map(|shift| (((color >> shift) & 31) * 255 / 31) as u8);
        }
    }
    affine::overlay(frame, pixels);
}

fn main() -> Result<(), String> {
    let sound = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--audio" => true,
        _ => return Err("Usage: advance_intro [--audio]".into()),
    };
    let sdl = sdl2::init()?;
    let mut output = sound.then(|| audio::Output::open(&sdl)).transpose()?;
    let video = sdl.video()?;
    let window = video
        .window("GameGirl Advance", WIDTH as u32 * 5, HEIGHT as u32 * 5)
        .position_centered()
        .hidden()
        .build()
        .map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut texture = creator
        .create_texture_streaming(PixelFormatEnum::RGB24, WIDTH as u32, HEIGHT as u32)
        .map_err(|e| e.to_string())?;
    texture.set_scale_mode(ScaleMode::Nearest);
    let mut events = sdl.event_pump()?;
    let mut pixels = vec![0; WIDTH * HEIGHT * 3];
    canvas.set_draw_color(sdl2::pixels::Color::BLACK);
    canvas.clear();
    canvas.present();
    let start = ADVANCE.start(canvas.window_mut(), output.as_ref())?;
    let mut pending = None;
    let mut shown = None;
    while let Some((frame, next)) = clock::frame_at(start.elapsed()) {
        for event in pending.into_iter().chain(events.poll_iter()) {
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::Close,
                    ..
                }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape | Keycode::Return | Keycode::Z),
                    ..
                } => {
                    if let Some(device) = &mut output {
                        device.reset();
                    }
                    return Ok(());
                }
                Event::Window {
                    win_event: WindowEvent::Exposed,
                    ..
                } => shown = None,
                _ => {}
            }
        }
        if shown != Some(frame) {
            render(frame, &mut pixels);
            texture
                .update(None, &pixels, WIDTH * 3)
                .map_err(|e| e.to_string())?;
            canvas.copy(&texture, None, None)?;
            canvas.present();
            shown = Some(frame);
        }
        let wait = next.saturating_sub(start.elapsed());
        pending = events.wait_event_timeout((wait.as_secs_f64() * 1000.0).ceil() as u32);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_sequence_is_seekable_and_the_lower_word_arrives_after_merge() {
        let mut pixels = vec![0; WIDTH * HEIGHT * 3];
        let lower = 91 * WIDTH * 3;
        for i in 0..138 {
            let elapsed = Duration::from_nanos((i * 1_000_000_000_u64).div_ceil(60));
            let (frame, _) = clock::frame_at(elapsed).unwrap();
            assert_eq!(frame, i as usize);
            render(frame, &mut pixels);
            assert_eq!(pixels[lower..].iter().any(|&v| v != 0), frame > 55);
            if frame >= 54 {
                assert!(pixels[..lower].contains(&255));
            }
        }
        assert!(clock::frame_at(clock::END).is_none());
        render(0, &mut pixels);
        assert!(pixels.iter().all(|&v| v == 0));
    }
}
