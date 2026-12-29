mod browser;
mod devices;
mod input;
mod intro;
mod linked;
mod session;

use crate::{Desktop, Launch};
use browser::Browser;
use input::{Input, LinkedInput};
use linked::LinkedPlayer;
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
    x: i32,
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
    canvas.copy(texture, None, sdl2::rect::Rect::new(x, 0, WIDTH, HEIGHT))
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

// Keep the current session alive while browsing. A cancel or failed switch
// must return to the same machine, not reload it from the battery file.
struct Player {
    active: Option<Session>,
    browser: Option<Browser>,
    input: Input,
    output: Option<crate::audio::Output>,
    title: String,
    target: u64,
}

impl Player {
    fn open(
        path: &Path,
        gui: bool,
        options: &crate::Desktop<'_>,
        sdl: &sdl2::Sdl,
    ) -> Result<Self, String> {
        let (active, browser) = if gui {
            (None, Some(Browser::open(path)?))
        } else {
            let mut game = Session::open(path, options.camera)?;
            if options.resume {
                game.restore()?;
            }
            (Some(game), None)
        };
        Ok(Self {
            target: active.as_ref().map_or(0, |game| game.gb.base_m_cycles()),
            title: active.as_ref().map_or_else(String::new, Session::title),
            active,
            browser,
            input: Input::new(sdl, options.controls)?,
            output: options
                .audio
                .then(|| crate::audio::Output::open(sdl))
                .transpose()?,
        })
    }

    // A true result from an event handler requests normal shutdown.
    fn event(&mut self, event: Event, gui: bool, options: &crate::Desktop<'_>) -> bool {
        if matches!(
            event,
            Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::Close,
                    ..
                }
        ) {
            return true;
        }
        if self.browser.is_some() {
            return self.browse(event);
        }
        let Some(game) = &mut self.active else {
            return false;
        };
        let action =
            shortcut(&event).or_else(|| gui.then(|| browser::toolbar_click(&event)).flatten());
        match action {
            Some(Keycode::F1) if gui => {
                let dir = game.path.parent().unwrap_or(Path::new("."));
                match Browser::open(dir) {
                    Ok(menu) => {
                        self.input.release(&mut game.gb);
                        self.browser = Some(menu);
                    }
                    Err(e) => {
                        eprintln!("Library: {e}");
                        self.title = format!("{}  |  Library error", game.title());
                    }
                }
            }
            Some(key @ (Keycode::F5 | Keycode::F8)) => self.state_action(key, options),
            _ => return self.input.event(&mut game.gb, event),
        }
        false
    }

    fn browse(&mut self, event: Event) -> bool {
        self.input.device_event(&event);
        if shortcut(&event) == Some(Keycode::Escape) {
            let Some(game) = &self.active else {
                return true;
            };
            self.title = game.title();
            self.browser = None;
            eprintln!("Library: cancelled");
        } else if let Some(menu) = &mut self.browser {
            let Some(file) = menu.event(event) else {
                return false;
            };
            if let Err(e) = switch(&mut self.active, &file) {
                eprintln!("Library: {e}");
                menu.error = Some(e);
                return false;
            }
            if let Some(game) = &self.active {
                self.target = game.gb.base_m_cycles();
                self.title = game.title();
                eprintln!("Library: playing {}", self.title);
            }
            self.browser = None;
        }
        false
    }

    fn state_action(&mut self, key: Keycode, options: &crate::Desktop<'_>) {
        let Some(game) = &mut self.active else { return };
        let result = if key == Keycode::F5 {
            game.snapshot().map(|()| "State saved")
        } else {
            options
                .check_restore()
                .and_then(|()| game.restore())
                .map(|()| {
                    self.input.release(&mut game.gb);
                    if let Some(output) = &mut self.output {
                        output.reset();
                    }
                    self.target = game.gb.base_m_cycles();
                    "State restored"
                })
        };
        let notice = result.unwrap_or_else(|e| {
            eprintln!("{e}");
            "State error"
        });
        self.title = format!("{}  |  {notice}", game.title());
        eprintln!("{}", self.title);
    }

    fn render(
        &mut self,
        canvas: &mut Canvas<sdl2::video::Window>,
        texture: &mut Texture<'_>,
        gui: bool,
        printer: &mut Option<devices::PrintJob<'_>>,
    ) -> Result<(), String> {
        if let Some(menu) = &self.browser {
            self.title = menu.title();
            let shortcuts = if self.active.is_none() {
                "F2 LOCAL LINK   ENTER SINGLE PLAYER   ESC QUIT"
            } else {
                "ESC BACK   F1 LIBRARY   F5 SAVE   F8 LOAD"
            };
            return menu.draw(canvas, shortcuts);
        }
        let Some(game) = &mut self.active else {
            return Ok(());
        };
        let gb = &mut game.gb;
        // Pace by the LCD's base clock, not the current CGB CPU speed.
        self.target += FRAME_M_CYCLES;
        while gb.base_m_cycles() < self.target {
            if let Some(job) = printer {
                job.step(gb)?;
            } else {
                gb.step()
                    .map_err(|e| format!("{e} after {} M-cycles", gb.m_cycles()))?;
            }
        }
        self.input.update_rumble(gb);
        if let Some(output) = &mut self.output {
            output.submit(gb)?;
        }
        draw(canvas, texture, gb, 0)?;
        if gui {
            browser::toolbar(canvas)?;
        }
        Ok(())
    }

    fn finish(mut self, save: bool) -> Result<(), String> {
        if let Some(game) = &mut self.active {
            self.input.release(&mut game.gb);
        }
        if let Some(output) = self.output {
            output.finish()?;
        }
        if let Some(mut game) = self.active {
            if save {
                game.snapshot()?;
            }
            game.flush()?;
        }
        Ok(())
    }
}

enum View {
    Solo(Box<Player>),
    Link(Box<LinkedPlayer>),
}

impl View {
    fn open(launch: Launch<'_>, options: &Desktop<'_>, sdl: &sdl2::Sdl) -> Result<Self, String> {
        let (path, peer) = match launch {
            Launch::Single(path) | Launch::Library(path) => {
                let gui = matches!(launch, Launch::Library(_));
                return Ok(Self::Solo(Box::new(Player::open(path, gui, options, sdl)?)));
            }
            Launch::LinkLibrary(dir) => (dir, None),
            Launch::Pair(a, b) => (a, Some(b)),
        };
        let input = LinkedInput::new(sdl, options.controls, options.controls2)?;
        let output = options
            .audio
            .then(|| crate::audio::Output::open(sdl))
            .transpose()?;
        let player = match peer {
            None => LinkedPlayer::library(Browser::open(path)?, input, output),
            Some(b) => LinkedPlayer::open(path, b, input, output, options.resume)?,
        };
        Ok(Self::Link(Box::new(player)))
    }

    fn begin_period(&mut self) {
        match self {
            Self::Solo(player) => {
                if let Some(game) = &mut player.active {
                    player.input.begin_period(&mut game.gb);
                }
            }
            Self::Link(player) => player.begin_period(),
        }
    }

    fn event(
        &mut self,
        event: Event,
        gui: bool,
        options: &Desktop<'_>,
        sdl: &sdl2::Sdl,
        window: &mut sdl2::video::Window,
    ) -> Result<bool, String> {
        let player = match self {
            Self::Link(player) => return Ok(player.event(event)),
            Self::Solo(player) => player,
        };
        // Only the startup library can change modes. Never discard an active ROM.
        if player.active.is_some() || shortcut(&event) != Some(Keycode::F2) {
            return Ok(player.event(event, gui, options));
        }
        let Some(mut menu) = player.browser.take() else {
            return Ok(false);
        };
        match LinkedInput::new(sdl, options.controls, options.controls2) {
            Ok(input) => {
                use sdl2::video::WindowPos::Centered;
                window
                    .set_size(WIDTH * 2, HEIGHT + 48)
                    .map_err(|e| e.to_string())?;
                window.set_position(Centered, Centered);
                *self = Self::Link(Box::new(LinkedPlayer::library(
                    menu,
                    input,
                    player.output.take(),
                )));
            }
            Err(e) => {
                menu.error = Some(e);
                player.browser = Some(menu);
            }
        }
        Ok(false)
    }
}

pub fn run(launch: Launch<'_>, options: Desktop<'_>) -> Result<(), String> {
    let mut printer = options.printer.map(devices::PrintJob::new).transpose()?;
    let sdl = sdl2::init()?;
    let mut view = View::open(launch, &options, &sdl)?;
    let gui = matches!(launch, Launch::Library(_));
    let width = if matches!(view, View::Link(_)) {
        WIDTH * 2
    } else {
        WIDTH
    };
    let height = if matches!(launch, Launch::Single(_)) {
        HEIGHT
    } else {
        HEIGHT + 48
    };
    let video = sdl.video()?;
    let show_intro = options.show_intro(launch);
    let mut builder = video.window("GameGirl", width, height);
    if show_intro {
        // Keep renderer setup out of the visible 2.3-second timeline.
        builder.hidden();
    }
    let window = builder
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().build().map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut texture = screen_texture(&creator)?;
    let mut events = sdl.event_pump()?;
    if let (true, View::Solo(player)) = (show_intro, &mut view) {
        if intro::play(
            &mut canvas,
            &mut events,
            &mut player.input,
            player.output.as_mut(),
            intro::CRYSTAL_GB,
        )? {
            return Ok(());
        }
    }
    let period = Duration::from_secs_f64(FRAME_M_CYCLES as f64 / DMG_M_CYCLES_PER_SECOND);
    let mut deadline = Instant::now();
    let mut shown = String::new();
    'app: for _ in 0..options.limit.unwrap_or(u64::MAX) {
        view.begin_period();
        for event in events.poll_iter() {
            if view.event(event, gui, &options, &sdl, canvas.window_mut())? {
                break 'app;
            }
        }
        let title = match &mut view {
            View::Solo(player) => {
                player.render(&mut canvas, &mut texture, gui, &mut printer)?;
                player.title.as_str()
            }
            View::Link(player) => player.render(&mut canvas, &mut texture)?,
        };
        if title != shown {
            canvas
                .window_mut()
                .set_title(title)
                .map_err(|e| e.to_string())?;
            title.clone_into(&mut shown);
        }
        canvas.present();
        deadline += period;
        let now = Instant::now();
        if now.saturating_duration_since(deadline) > period {
            deadline = now; // Don't spend seconds catching up after suspension.
        }
        thread::sleep(deadline.saturating_duration_since(now));
    }
    match view {
        View::Solo(player) => player.finish(options.save),
        View::Link(player) => player.finish(options.save),
    }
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
        draw(&mut canvas, &mut texture, &gb, 0).unwrap();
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
    fn library_and_state_events_preserve_the_active_game_on_errors() {
        use std::fs;
        struct Sandbox(std::path::PathBuf);
        impl Drop for Sandbox {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let path = std::env::temp_dir().join(format!("gamegirl-player-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = Sandbox(path);
        fs::write(dir.0.join("bad.gb"), [0]).unwrap();
        fs::copy("roms/joypad/joypad.gb", dir.0.join("good.gb")).unwrap();
        let mut player = Player {
            active: None,
            browser: Some(Browser::open(&dir.0).unwrap()),
            input: Input::for_test(),
            output: None,
            title: String::new(),
            target: 0,
        };
        let mut options = crate::Desktop::default();
        let key = |keycode| Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(keycode),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
        };
        assert!(!player.event(key(Keycode::Down), true, &options));
        assert!(!player.event(key(Keycode::Return), true, &options));
        assert!(player.browser.is_none());
        let clock = |p: &Player| p.active.as_ref().unwrap().gb.base_m_cycles();
        player.active.as_mut().unwrap().gb.step().unwrap();
        let saved = clock(&player);
        assert!(!player.event(key(Keycode::F5), true, &options));
        assert!(player.title.ends_with("State saved"));
        player.active.as_mut().unwrap().gb.step().unwrap();
        let later = clock(&player);
        assert!(later > saved);

        assert!(!player.event(key(Keycode::F1), true, &options));
        assert!(!player.event(key(Keycode::Return), true, &options)); // bad.gb
        assert!(player.browser.as_ref().unwrap().error.is_some());
        assert!(!player.event(key(Keycode::Escape), true, &options));
        assert!(player.browser.is_none());
        assert_eq!(clock(&player), later);

        options.printer = Some("TestQueue");
        assert!(!player.event(key(Keycode::F8), false, &options));
        assert!(player.title.ends_with("State error"));
        assert_eq!(clock(&player), later);
        options.printer = None;
        player.target = later;
        assert!(!player.event(key(Keycode::F8), true, &options));
        assert!(player.title.ends_with("State restored"));
        assert_eq!(clock(&player), saved);
        assert_eq!(player.target, saved);
        assert!(player.event(key(Keycode::Escape), true, &options));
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
