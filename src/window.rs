mod browser;
mod devices;
mod input;
mod session;

use browser::Browser;
use input::Input;
use session::Session;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use game_girl::{GameBoy, FRAME_M_CYCLES, SCREEN_HEIGHT, SCREEN_WIDTH};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::{Keycode, Mod};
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
    gb: &GameBoy,
) -> Result<(), String> {
    texture.with_lock(None, |pixels, pitch| {
        for (y, row) in pixels
            .chunks_exact_mut(pitch)
            .take(SCREEN_HEIGHT)
            .enumerate()
        {
            let (rgb, _) = row.as_chunks_mut::<3>();
            if let Some(colors) = gb.color_frame() {
                for (pixel, &color) in rgb.iter_mut().zip(&colors[y]) {
                    *pixel = [0, 5, 10].map(|shift| {
                        let c = ((color >> shift) & 31u16) as u8;
                        (c << 3) | (c >> 2)
                    });
                }
            } else {
                for (pixel, &shade) in rgb.iter_mut().zip(&gb.frame()[y]) {
                    *pixel = PALETTE[usize::from(shade)];
                }
            }
        }
    })?;
    canvas.copy(texture, None, sdl2::rect::Rect::new(0, 0, WIDTH, HEIGHT))
}

fn switch(active: &mut Option<Session>, path: &Path) -> Result<(), String> {
    if active.as_ref().is_some_and(|game| game.path == path) {
        return Ok(());
    }
    let next = Session::open(path, None)?;
    if let Some(previous) = active {
        previous.flush()?;
    }
    *active = Some(next);
    Ok(())
}

fn shortcut(event: &Event) -> Option<Keycode> {
    match event {
        Event::KeyDown {
            keycode,
            keymod,
            repeat: false,
            ..
        } => {
            let command =
                keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD | Mod::LGUIMOD | Mod::RGUIMOD);
            match (*keycode, command) {
                (Some(Keycode::O), true) => Some(Keycode::F1),
                (Some(Keycode::S), true) => Some(Keycode::F5),
                (Some(Keycode::L), true) => Some(Keycode::F8),
                _ => *keycode,
            }
        }
        _ => None,
    }
}

pub fn run(path: &Path, gui: bool, options: crate::Desktop<'_>) -> Result<(), String> {
    let mut printer = options.printer.map(devices::PrintJob::new).transpose()?;
    let mut browser = gui.then(|| Browser::open(path)).transpose()?;
    let mut active = if gui {
        None
    } else {
        let mut game = Session::open(path, options.camera)?;
        if options.resume {
            game.restore()?;
        }
        Some(game)
    };
    let sdl = sdl2::init()?;
    let mut input = Input::new(&sdl, options.controls)?;
    let mut output = options
        .audio
        .then(|| crate::audio::Output::open(&sdl))
        .transpose()?;
    let video = sdl.video()?;
    let window = video
        .window("GameGirl", WIDTH, HEIGHT + if gui { 48 } else { 0 })
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut texture = screen_texture(&creator)?;
    let mut events = sdl.event_pump()?;
    let period = Duration::from_secs_f64(FRAME_M_CYCLES as f64 / DMG_M_CYCLES_PER_SECOND);
    let mut deadline = Instant::now();
    let mut target = active.as_ref().map_or(0, |s| s.gb.base_m_cycles());
    let mut title = active.as_ref().map_or_else(String::new, Session::title);
    let mut shown = String::new();
    'app: for _ in 0..options.limit.unwrap_or(u64::MAX) {
        if let Some(game) = &mut active {
            input.begin_period(&mut game.gb);
        }
        for event in events.poll_iter() {
            if matches!(
                event,
                Event::Quit { .. }
                    | Event::Window {
                        win_event: WindowEvent::Close,
                        ..
                    }
            ) {
                break 'app;
            }
            if let Some(menu) = &mut browser {
                input.device_event(&event);
                if shortcut(&event) == Some(Keycode::Escape) {
                    let Some(game) = &active else {
                        break 'app;
                    };
                    title = game.title();
                    browser = None;
                    eprintln!("Library: cancelled");
                } else if let Some(file) = menu.event(event) {
                    match switch(&mut active, &file) {
                        Ok(()) => {
                            if let Some(game) = &active {
                                target = game.gb.base_m_cycles();
                                title = game.title();
                                eprintln!("Library: playing {title}");
                            }
                            browser = None;
                        }
                        Err(e) => {
                            eprintln!("Library: {e}");
                            menu.error = Some(e);
                        }
                    }
                }
                continue;
            }
            let Some(game) = &mut active else { continue };
            let action =
                shortcut(&event).or_else(|| gui.then(|| browser::toolbar_click(&event)).flatten());
            match action {
                Some(Keycode::F1) if gui => {
                    input.release(&mut game.gb);
                    browser = Some(Browser::open(game.path.parent().unwrap_or(path))?);
                }
                Some(key @ (Keycode::F5 | Keycode::F8)) => {
                    let notice = if key == Keycode::F5 {
                        game.snapshot().map(|()| "State saved")
                    } else {
                        options
                            .check_restore()
                            .and_then(|()| game.restore())
                            .map(|()| {
                                input.release(&mut game.gb);
                                if let Some(output) = &mut output {
                                    output.reset();
                                }
                                target = game.gb.base_m_cycles();
                                "State restored"
                            })
                    };
                    title = format!(
                        "{}  |  {}",
                        game.title(),
                        notice.unwrap_or_else(|e| {
                            eprintln!("{e}");
                            "State error"
                        })
                    );
                    eprintln!("{title}");
                }
                _ => {
                    if input.event(&mut game.gb, event) {
                        break 'app;
                    }
                }
            }
        }
        if let Some(menu) = &browser {
            title = menu.title();
            menu.draw(&mut canvas)?;
        } else if let Some(game) = &mut active {
            let gb = &mut game.gb;
            // Pace by the LCD's base clock, not the current CGB CPU speed.
            target += FRAME_M_CYCLES;
            while gb.base_m_cycles() < target {
                if let Some(job) = &mut printer {
                    job.step(gb)?;
                } else {
                    gb.step()
                        .map_err(|error| format!("{error} after {} M-cycles", gb.m_cycles()))?;
                }
            }
            input.update_rumble(gb);
            if let Some(output) = &mut output {
                output.submit(gb)?;
            }
            draw(&mut canvas, &mut texture, gb)?;
            if gui {
                browser::toolbar(&mut canvas)?;
            }
        }
        if title != shown {
            canvas
                .window_mut()
                .set_title(&title)
                .map_err(|e| e.to_string())?;
            shown.clone_from(&title);
        }
        canvas.present();
        deadline += period;
        let now = Instant::now();
        if now.saturating_duration_since(deadline) > period {
            deadline = now; // Don't spend seconds catching up after suspension.
        }
        thread::sleep(deadline.saturating_duration_since(now));
    }
    if let Some(game) = &mut active {
        input.release(&mut game.gb);
    }
    if let Some(output) = output {
        output.finish()?;
    }
    if let Some(mut game) = active {
        if options.save {
            game.snapshot()?;
        }
        game.flush()?;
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
        draw(&mut canvas, &mut texture, &gb).unwrap();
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
        let mut input = Input::for_test();
        let mut handle_event = |gb: &mut GameBoy, event| input.event(gb, event);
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
    fn device_sessions_reject_restore_even_without_the_resume_flag() {
        let mut options = crate::Desktop::default();
        assert!(options.check_restore().is_ok());
        options.printer = Some("TestQueue");
        assert!(options.check_restore().is_err());
        options.printer = None;
        options.camera = Some("TestCamera");
        assert!(options.check_restore().is_err());
    }

    #[test]
    fn tap_between_polls_reaches_one_frame_then_releases() {
        let mut gb = GameBoy::new(load_cartridge_file("roms/joypad/joypad.gb").unwrap());
        let mut input = Input::for_test();
        input.begin_period(&mut gb);
        for event in [
            Event::KeyDown {
                timestamp: 0,
                window_id: 0,
                keycode: Some(Keycode::Z),
                scancode: None,
                keymod: Mod::NOMOD,
                repeat: false,
            },
            Event::KeyUp {
                timestamp: 1,
                window_id: 0,
                keycode: Some(Keycode::Z),
                scancode: None,
                keymod: Mod::NOMOD,
                repeat: false,
            },
        ] {
            input.event(&mut gb, event);
        }
        assert_eq!(gb.bus().read8(0xFF00) & 1, 0);
        input.begin_period(&mut gb);
        assert_eq!(gb.bus().read8(0xFF00) & 1, 1);
    }

    #[test]
    fn quit_and_escape_close_the_view() {
        let mut input = Input::for_test();
        let mut handle_event = |gb: &mut GameBoy, event| input.event(gb, event);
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
