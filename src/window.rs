use std::thread;
use std::time::{Duration, Instant};

use game_girl::{Button, Frame, GameBoy, FRAME_M_CYCLES, SCREEN_HEIGHT, SCREEN_WIDTH};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{Canvas, RenderTarget, ScaleMode, Texture, TextureCreator};

const SCALE: u32 = 4;
const WIDTH: u32 = SCREEN_WIDTH as u32 * SCALE;
const HEIGHT: u32 = SCREEN_HEIGHT as u32 * SCALE;
const DMG_M_CYCLES_PER_SECOND: f64 = 1_048_576.0;
// Display tint is a host choice, not a PPU register.
const PALETTE: [[u8; 3]; 4] = [
    [0xE0, 0xF8, 0xD0],
    [0x88, 0xC0, 0x70],
    [0x34, 0x68, 0x56],
    [0x08, 0x18, 0x20],
];

fn screen_texture<T>(creator: &TextureCreator<T>) -> Result<Texture<'_>, String> {
    let mut texture = creator
        .create_texture_streaming(
            PixelFormatEnum::RGB24,
            SCREEN_WIDTH as u32,
            SCREEN_HEIGHT as u32,
        )
        .map_err(|e| e.to_string())?;
    texture.set_scale_mode(ScaleMode::Nearest);
    Ok(texture)
}

fn draw<T: RenderTarget>(
    canvas: &mut Canvas<T>,
    texture: &mut Texture<'_>,
    frame: &Frame,
) -> Result<(), String> {
    texture.with_lock(None, |pixels, pitch| {
        for (row, shades) in pixels.chunks_exact_mut(pitch).zip(frame) {
            let (rgb, _) = row.as_chunks_mut::<3>();
            for (pixel, &shade) in rgb.iter_mut().zip(shades) {
                *pixel = PALETTE[usize::from(shade)];
            }
        }
    })?;
    canvas.copy(texture, None, None)
}

const BINDINGS: [(Keycode, Button); 8] = [
    (Keycode::Right, Button::Right),
    (Keycode::Left, Button::Left),
    (Keycode::Up, Button::Up),
    (Keycode::Down, Button::Down),
    (Keycode::Z, Button::A),
    (Keycode::X, Button::B),
    (Keycode::Backspace, Button::Select),
    (Keycode::Return, Button::Start),
];

// Return true only when the frontend should close.
fn handle_event(gb: &mut GameBoy, event: Event) -> bool {
    let (key, down) = match event {
        Event::Quit { .. }
        | Event::Window {
            win_event: WindowEvent::Close,
            ..
        }
        | Event::KeyDown {
            keycode: Some(Keycode::Escape),
            ..
        } => return true,
        Event::Window {
            win_event: WindowEvent::FocusLost,
            ..
        } => {
            for (_, button) in BINDINGS {
                gb.set_button(button, false);
            }
            return false;
        }
        Event::KeyDown {
            keycode: Some(key),
            repeat: false,
            ..
        } => (key, true),
        Event::KeyUp {
            keycode: Some(key), ..
        } => (key, false),
        _ => return false,
    };
    if let Some(&(_, button)) = BINDINGS.iter().find(|(k, _)| *k == key) {
        gb.set_button(button, down);
    }
    false
}

pub fn run(gb: &mut GameBoy, limit: Option<u64>, audio: bool) -> Result<(), String> {
    let sdl = sdl2::init()?;
    let mut output = audio
        .then(|| crate::audio::Output::open(&sdl))
        .transpose()?;
    let video = sdl.video()?;
    let window = video
        .window("GameGirl", WIDTH, HEIGHT)
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut texture = screen_texture(&creator)?;
    let mut events = sdl.event_pump()?;
    let period = Duration::from_secs_f64(FRAME_M_CYCLES as f64 / DMG_M_CYCLES_PER_SECOND);
    let mut deadline = Instant::now();
    let mut target = gb.m_cycles();
    for _ in 0..limit.unwrap_or(u64::MAX) {
        if events.poll_iter().any(|event| handle_event(gb, event)) {
            break;
        }
        // Deadlines are cumulative so the final instruction's extra cycles
        // count towards the next period. Don't wait for LY when LCDC is off.
        target += FRAME_M_CYCLES;
        while gb.m_cycles() < target {
            gb.step()
                .map_err(|error| format!("{error} after {} M-cycles", gb.m_cycles()))?;
        }
        if let Some(output) = &mut output {
            output.submit(gb)?;
        }
        draw(&mut canvas, &mut texture, gb.frame())?;
        canvas.present();
        deadline += period;
        let now = Instant::now();
        if now.saturating_duration_since(deadline) > period {
            deadline = now; // Don't spend seconds catching up after suspension.
        }
        thread::sleep(deadline.saturating_duration_since(now));
    }
    if let Some(output) = output {
        output.finish()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_girl::cartridge::load_cartridge_file;
    use sdl2::surface::Surface;

    #[test]
    fn software_renderer_matches_every_scaled_hello_world_pixel() {
        let mut gb = GameBoy::new(load_cartridge_file("roms/hello-world/hello-world.gb").unwrap());
        while gb.m_cycles() < 5 * FRAME_M_CYCLES {
            gb.step().unwrap();
        }
        let surface = Surface::new(WIDTH, HEIGHT, PixelFormatEnum::RGB24).unwrap();
        let mut canvas = surface.into_canvas().unwrap();
        let creator = canvas.texture_creator();
        let mut texture = screen_texture(&creator).unwrap();
        draw(&mut canvas, &mut texture, gb.frame()).unwrap();
        let actual = canvas.read_pixels(None, PixelFormatEnum::RGB24).unwrap();
        let expected = include_bytes!("../tests/fixtures/hello-world.pgm")
            .strip_prefix(b"P5\n160 144\n255\n")
            .unwrap();
        assert_eq!(actual.len(), WIDTH as usize * HEIGHT as usize * 3);
        let (pixels, _) = actual.as_chunks::<3>();
        for (i, pixel) in pixels.iter().enumerate() {
            let x = i % WIDTH as usize / SCALE as usize;
            let y = i / WIDTH as usize / SCALE as usize;
            let shade = 3 - expected[y * SCREEN_WIDTH + x] / 85;
            assert_eq!(*pixel, PALETTE[usize::from(shade)], "source ({x}, {y})");
        }
    }

    #[test]
    fn keyboard_events_reach_the_rom_and_focus_loss_releases_every_key() {
        let mut gb = GameBoy::new(load_cartridge_file("roms/joypad/joypad.gb").unwrap());
        let advance = |gb: &mut GameBoy, periods| {
            let target = gb.m_cycles() + FRAME_M_CYCLES * periods;
            while gb.m_cycles() < target {
                gb.step().unwrap();
            }
        };
        let press = |key, repeat| Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(key),
            scancode: None,
            keymod: sdl2::keyboard::Mod::NOMOD,
            repeat,
        };
        advance(&mut gb, 8);
        let idle = *gb.frame();
        for key in [Keycode::Z, Keycode::Up, Keycode::Return] {
            assert!(!handle_event(&mut gb, press(key, false)));
        }
        assert!(!handle_event(&mut gb, press(Keycode::X, true)));
        advance(&mut gb, 2);
        assert_eq!(gb.bus().read8(0xC000), 0x94);
        assert_ne!(gb.frame()[56][128], idle[56][128]);
        assert!(!handle_event(
            &mut gb,
            Event::KeyUp {
                timestamp: 0,
                window_id: 0,
                keycode: Some(Keycode::Z),
                scancode: None,
                keymod: sdl2::keyboard::Mod::NOMOD,
                repeat: false,
            }
        ));
        advance(&mut gb, 2);
        assert_eq!(gb.bus().read8(0xC000), 0x84);
        assert_eq!(gb.frame()[56][128], idle[56][128]);
        assert!(!handle_event(
            &mut gb,
            Event::Window {
                timestamp: 0,
                window_id: 0,
                win_event: WindowEvent::FocusLost,
            }
        ));
        advance(&mut gb, 2);
        assert_eq!(gb.bus().read8(0xC000), 0);
        assert!(gb.frame() == &idle);
    }

    #[test]
    fn quit_and_escape_close_the_view() {
        let mut gb = GameBoy::new(load_cartridge_file("roms/hello-world/hello-world.gb").unwrap());
        assert!(handle_event(&mut gb, Event::Quit { timestamp: 0 }));
        assert!(handle_event(
            &mut gb,
            Event::KeyDown {
                timestamp: 0,
                window_id: 0,
                keycode: Some(Keycode::Escape),
                scancode: None,
                keymod: sdl2::keyboard::Mod::NOMOD,
                repeat: false,
            }
        ));
    }
}
