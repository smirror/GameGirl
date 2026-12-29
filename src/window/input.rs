use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use game_girl::{Button, GameBoy};
use sdl2::controller::Button as PadButton;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;

type Bindings = [(Button, Keycode, PadButton); 8];
const DEFAULTS: Bindings = [
    (Button::Right, Keycode::Right, PadButton::DPadRight),
    (Button::Left, Keycode::Left, PadButton::DPadLeft),
    (Button::Up, Keycode::Up, PadButton::DPadUp),
    (Button::Down, Keycode::Down, PadButton::DPadDown),
    (Button::A, Keycode::Z, PadButton::A),
    (Button::B, Keycode::X, PadButton::B),
    (Button::Select, Keycode::Backspace, PadButton::Back),
    (Button::Start, Keycode::Return, PadButton::Start),
];

fn template() -> String {
    let mut text = String::from(
        "# Game Boy button = SDL key name, SDL controller button\n\
         # Use each key and controller button once. Escape, F1, F5 and F8 are reserved.\n",
    );
    for (button, key, pad) in DEFAULTS {
        text.push_str(&format!("{button:?} = {}, {}\n", key.name(), pad.string()));
    }
    text
}

fn parse(text: &str) -> Result<Bindings, String> {
    let mut bindings = DEFAULTS;
    let mut seen = [false; 8];
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let error = |reason| format!("line {}: {reason}", i + 1);
        let (name, pair) = line.split_once('=').ok_or_else(|| error("expected ="))?;
        let (key, pad) = pair.rsplit_once(',').ok_or_else(|| error("expected ,"))?;
        let index = DEFAULTS
            .iter()
            .position(|(button, _, _)| name.trim().eq_ignore_ascii_case(&format!("{button:?}")))
            .ok_or_else(|| error("unknown Game Boy button"))?;
        let key = Keycode::from_name(key.trim()).ok_or_else(|| error("unknown key"))?;
        let pad =
            PadButton::from_string(pad.trim()).ok_or_else(|| error("unknown controller button"))?;
        if matches!(
            key,
            Keycode::Escape | Keycode::F1 | Keycode::F5 | Keycode::F8
        ) {
            return Err(error("reserved key"));
        }
        if seen[index]
            || bindings
                .iter()
                .enumerate()
                .any(|(j, &(_, k, p))| seen[j] && (k == key || p == pad))
        {
            return Err(error("duplicate binding"));
        }
        bindings[index] = (DEFAULTS[index].0, key, pad);
        seen[index] = true;
    }
    if seen.contains(&false) {
        return Err("expected all eight Game Boy buttons".into());
    }
    Ok(bindings)
}

fn load(path: &Path) -> Result<Bindings, String> {
    let io_error = |e| format!("Controls {}: {e}", path.display());
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            File::create_new(path)
                .and_then(|mut file| file.write_all(template().as_bytes()))
                .map_err(io_error)?;
            return Ok(DEFAULTS);
        }
        Err(e) => return Err(io_error(e)),
    };
    const MAX_BYTES: usize = 16 * 1024;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    let bindings = if bytes.len() > MAX_BYTES {
        Err("file exceeds 16 KiB".into())
    } else {
        std::str::from_utf8(&bytes)
            .map_err(|e| e.to_string())
            .and_then(parse)
    };
    Ok(bindings.unwrap_or_else(|e| {
        eprintln!("Controls {}: {e}; using defaults", path.display());
        DEFAULTS
    }))
}

// The closure owns the SDL handle for as long as this instance is connected.
struct Pad {
    held: [bool; 8],
    rumbling: bool,
    motor: Box<dyn FnMut(u16, u32)>,
}

impl Pad {
    fn new(motor: impl FnMut(u16, u32) + 'static) -> Self {
        Self {
            held: [false; 8],
            rumbling: false,
            motor: Box::new(motor),
        }
    }

    fn open(controllers: &sdl2::GameControllerSubsystem, index: u32) -> Option<(u32, Self)> {
        if !controllers.is_game_controller(index) {
            return None;
        }
        let mut controller = controllers
            .open(index)
            .map_err(|e| eprintln!("Controller {index}: {e}"))
            .ok()?;
        let id = controller.instance_id();
        let supported = controller.has_rumble();
        eprintln!("Gamepad {id} connected (rumble: {supported})");
        let mut failed = false;
        let pad = Self::new(move |strength, ms| {
            // Stop even after a failed pulse, but don't retry that pulse every frame.
            if !supported || (failed && strength != 0) {
                return;
            }
            if let Err(e) = controller.set_rumble(strength, strength, ms) {
                eprintln!("Controller {id} rumble: {e}");
                failed = true;
            }
        });
        Some((id, pad))
    }

    fn rumble(&mut self, on: bool) {
        if on {
            // Renew a short pulse each frame so a stalled frontend can't leave it on.
            (self.motor)(0x6000, 200);
        } else if self.rumbling {
            (self.motor)(0, 0);
        }
        self.rumbling = on;
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        self.rumble(false);
    }
}

pub(super) struct Input {
    bindings: Bindings,
    focused: bool,
    keyboard: [bool; 8],
    // SDL can deliver a short tap entirely within one poll. Retain presses
    // for that emulated period so a ROM sampling P1 once per frame sees it.
    taps: Option<[bool; 8]>,
    pads: HashMap<u32, Pad>,
    // SDL adds by device index but sends input and removal by instance ID.
    open: Box<dyn Fn(u32) -> Option<(u32, Pad)>>,
}

impl Input {
    pub(super) fn new(sdl: &sdl2::Sdl, controls: Option<&Path>) -> Result<Self, String> {
        let bindings = controls.map(load).transpose()?.unwrap_or(DEFAULTS);
        let controllers = sdl
            .game_controller()
            .map_err(|e| eprintln!("Game controllers unavailable: {e}"))
            .ok();
        let count = controllers
            .as_ref()
            .and_then(|c| c.num_joysticks().ok())
            .unwrap_or(0);
        let mut input = Self::with_opener(bindings, move |index| {
            Pad::open(controllers.as_ref()?, index)
        });
        for index in 0..count {
            input.connect(index);
        }
        if !input.pads.is_empty() || controls.is_some() {
            eprintln!("Gamepads available: {}", input.pads.len());
        }
        Ok(input)
    }

    fn with_opener(bindings: Bindings, open: impl Fn(u32) -> Option<(u32, Pad)> + 'static) -> Self {
        Self {
            bindings,
            focused: true,
            keyboard: [false; 8],
            taps: None,
            pads: HashMap::new(),
            open: Box::new(open),
        }
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        Self::with_opener(DEFAULTS, |_| None)
    }

    fn connect(&mut self, index: u32) {
        if let Some((id, pad)) = (self.open)(index) {
            self.pads.entry(id).or_insert(pad);
        }
    }

    // Keep hotplug state current while the launcher has no active machine.
    pub(super) fn device_event(&mut self, event: &Event) {
        match *event {
            Event::Window {
                win_event: WindowEvent::FocusGained,
                ..
            } => self.focused = true,
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } => self.focused = false,
            Event::ControllerDeviceAdded { which, .. } => self.connect(which),
            Event::ControllerDeviceRemoved { which, .. } => {
                self.pads.remove(&which);
            }
            Event::ControllerDeviceRemapped { which, .. } => {
                if let Some(pad) = self.pads.get_mut(&which) {
                    pad.held.fill(false);
                }
            }
            _ => {}
        }
    }

    pub(super) fn begin_period(&mut self, gb: &mut GameBoy) {
        self.taps = Some([false; 8]);
        self.sync(gb);
    }

    fn sync(&self, gb: &mut GameBoy) {
        for (i, &(button, _, _)) in self.bindings.iter().enumerate() {
            gb.set_button(
                button,
                self.keyboard[i]
                    || self.taps.is_some_and(|t| t[i])
                    || self.pads.values().any(|pad| pad.held[i]),
            );
        }
    }

    pub(super) fn release(&mut self, gb: &mut GameBoy) {
        self.keyboard.fill(false);
        self.taps = None;
        for pad in self.pads.values_mut() {
            pad.held.fill(false);
            pad.rumble(false);
        }
        self.sync(gb);
    }

    pub(super) fn update_rumble(&mut self, gb: &GameBoy) {
        let on = self.focused && gb.bus().cartridge().rumble_on();
        for pad in self.pads.values_mut() {
            pad.rumble(on);
        }
    }

    pub(super) fn event(&mut self, gb: &mut GameBoy, event: Event) -> bool {
        match event {
            Event::Quit { .. }
            | Event::Window {
                win_event: WindowEvent::Close,
                ..
            }
            | Event::KeyDown {
                keycode: Some(Keycode::Escape),
                ..
            } => {
                self.release(gb);
                return true;
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } => {
                self.focused = false;
                self.release(gb);
            }
            Event::Window {
                win_event: WindowEvent::FocusGained,
                ..
            } => self.focused = true,
            Event::ControllerDeviceAdded { .. }
            | Event::ControllerDeviceRemoved { .. }
            | Event::ControllerDeviceRemapped { .. } => {
                self.device_event(&event);
                self.sync(gb);
            }
            Event::KeyDown {
                keycode: Some(key),
                repeat: false,
                ..
            }
            | Event::KeyUp {
                keycode: Some(key), ..
            } if self.focused => {
                if let Some(i) = self.bindings.iter().position(|&(_, k, _)| k == key) {
                    self.keyboard[i] = matches!(event, Event::KeyDown { .. });
                    if let Some(taps) = &mut self.taps {
                        taps[i] |= self.keyboard[i];
                    }
                    self.sync(gb);
                }
            }
            Event::ControllerButtonDown { which, button, .. }
            | Event::ControllerButtonUp { which, button, .. }
                if self.focused =>
            {
                if let (Some(pad), Some(i)) = (
                    self.pads.get_mut(&which),
                    self.bindings.iter().position(|&(_, _, p)| p == button),
                ) {
                    pad.held[i] = matches!(event, Event::ControllerButtonDown { .. });
                    self.sync(gb);
                }
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_girl::cartridge::Cartridge;
    use sdl2::keyboard::Mod;
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;

    fn with_pads() -> Input {
        Input::with_opener(DEFAULTS, |index| Some((index + 100, Pad::new(|_, _| {}))))
    }

    fn machine(code: &[u8]) -> GameBoy {
        let mut rom = vec![0; 0x8000];
        rom[0x147] = 0x1C; // MBC5 + rumble
        rom[0x100..0x100 + code.len()].copy_from_slice(code);
        GameBoy::new(Cartridge::from_bytes(rom).unwrap())
    }

    fn joypad() -> GameBoy {
        // Select each P1 row in turn, then jump back for the next sample.
        machine(&[0x3E, 0x20, 0xE0, 0, 0x3E, 0x10, 0xE0, 0, 0x18, 0xF6])
    }

    fn held(gb: &mut GameBoy) -> u8 {
        let mut row = || {
            gb.step().unwrap();
            gb.step().unwrap();
            !gb.bus().read8(0xFF00) & 15
        };
        let buttons = row() | row() << 4;
        gb.step().unwrap();
        buttons
    }

    fn press(key: Keycode, repeat: bool) -> Event {
        Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(key),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat,
        }
    }

    fn lift(key: Keycode) -> Event {
        Event::KeyUp {
            timestamp: 0,
            window_id: 0,
            keycode: Some(key),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
        }
    }

    fn add(which: u32) -> Event {
        Event::ControllerDeviceAdded {
            timestamp: 0,
            which,
        }
    }

    fn remove(which: u32) -> Event {
        Event::ControllerDeviceRemoved {
            timestamp: 0,
            which,
        }
    }

    fn down(which: u32, button: PadButton) -> Event {
        Event::ControllerButtonDown {
            timestamp: 0,
            which,
            button,
        }
    }

    fn window(win_event: WindowEvent) -> Event {
        Event::Window {
            timestamp: 0,
            window_id: 0,
            win_event,
        }
    }

    #[test]
    fn all_eight_keyboard_and_pad_controls_reach_both_p1_rows() {
        let mut gb = joypad();
        let mut input = with_pads();
        input.event(&mut gb, add(0));
        let expected = [
            (Keycode::Right, PadButton::DPadRight),
            (Keycode::Left, PadButton::DPadLeft),
            (Keycode::Up, PadButton::DPadUp),
            (Keycode::Down, PadButton::DPadDown),
            (Keycode::Z, PadButton::A),
            (Keycode::X, PadButton::B),
            (Keycode::Backspace, PadButton::Back),
            (Keycode::Return, PadButton::Start),
        ];
        for (i, (key, button)) in expected.into_iter().enumerate() {
            assert!(!input.event(&mut gb, press(key, false)));
            assert_eq!(held(&mut gb), 1 << i);
            input.event(&mut gb, lift(key));
            assert_eq!(held(&mut gb), 0);
            input.event(&mut gb, down(100, button));
            assert_eq!(held(&mut gb), 1 << i);
            input.event(
                &mut gb,
                Event::ControllerButtonUp {
                    timestamp: 0,
                    which: 100,
                    button,
                },
            );
            assert_eq!(held(&mut gb), 0);
        }
    }

    #[test]
    fn launcher_hotplug_is_effective_when_a_game_starts() {
        let mut input = with_pads();
        input.device_event(&add(0));
        input.device_event(&remove(100));
        input.device_event(&add(1));
        let mut gb = joypad();
        input.event(&mut gb, down(100, PadButton::B));
        input.event(&mut gb, down(101, PadButton::A));
        assert_eq!(held(&mut gb), 0x10);
        input.event(
            &mut gb,
            Event::ControllerDeviceRemapped {
                timestamp: 0,
                which: 101,
            },
        );
        assert_eq!(held(&mut gb), 0);
    }

    #[test]
    fn mixed_sources_release_independently_and_reconnect_by_instance_id() {
        let mut gb = joypad();
        let mut input = with_pads();
        for event in [
            add(1),
            add(2),
            press(Keycode::Z, false),
            down(101, PadButton::A),
            down(101, PadButton::B),
            down(102, PadButton::B),
            down(101, PadButton::DPadUp),
            add(1),
        ] {
            input.event(&mut gb, event);
        }
        assert_eq!(held(&mut gb), 0x34);
        input.event(&mut gb, lift(Keycode::Z));
        assert_eq!(held(&mut gb), 0x34);
        input.event(&mut gb, press(Keycode::Return, false));
        input.event(&mut gb, remove(101));
        input.event(&mut gb, down(101, PadButton::A)); // stale
        assert_eq!(held(&mut gb), 0xA0);
        input.event(&mut gb, add(3));
        input.event(&mut gb, down(103, PadButton::Back));
        assert_eq!(held(&mut gb), 0xE0);
        input.release(&mut gb);
        assert_eq!(held(&mut gb), 0);
    }

    #[test]
    fn focus_loss_clears_both_sources_and_blocks_repeats_and_background_input() {
        let mut gb = joypad();
        let mut input = with_pads();
        for event in [
            add(0),
            press(Keycode::Z, false),
            down(100, PadButton::B),
            window(WindowEvent::FocusLost),
            press(Keycode::Left, false),
            down(100, PadButton::Start),
            window(WindowEvent::FocusGained),
            press(Keycode::Z, true),
        ] {
            input.event(&mut gb, event);
        }
        assert_eq!(held(&mut gb), 0);
        input.event(&mut gb, down(100, PadButton::A));
        assert_eq!(held(&mut gb), 0x10);
        for close in [
            press(Keycode::Escape, false),
            window(WindowEvent::Close),
            Event::Quit { timestamp: 0 },
        ] {
            assert!(input.event(&mut gb, close));
            assert_eq!(held(&mut gb), 0);
        }
    }

    #[test]
    fn rumble_follows_cartridge_and_stops_on_focus_loss_release_removal_and_drop() {
        // LD A,8; LD [4000],A; XOR A; LD [4000],A
        let mut gb = machine(&[0x3E, 8, 0xEA, 0, 0x40, 0xAF, 0xEA, 0, 0x40]);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = calls.clone();
        let mut input = Input::with_opener(DEFAULTS, move |id| {
            let log = log.clone();
            Some((
                id,
                Pad::new(move |strength, ms| log.borrow_mut().push((strength, ms))),
            ))
        });
        input.event(&mut gb, add(0));
        input.update_rumble(&gb);
        assert!(calls.borrow().is_empty());
        gb.step().unwrap();
        gb.step().unwrap();
        input.update_rumble(&gb);
        input.event(&mut gb, window(WindowEvent::FocusLost));
        input.update_rumble(&gb);
        input.event(&mut gb, window(WindowEvent::FocusGained));
        input.update_rumble(&gb);
        input.release(&mut gb);
        input.update_rumble(&gb);
        input.event(&mut gb, remove(0));
        input.event(&mut gb, add(1));
        input.update_rumble(&gb);
        gb.step().unwrap();
        gb.step().unwrap();
        input.update_rumble(&gb);
        let mut on = machine(&[0x3E, 8, 0xEA, 0, 0x40]);
        on.step().unwrap();
        on.step().unwrap();
        input.update_rumble(&on);
        drop(input);
        assert_eq!(*calls.borrow(), [(0x6000, 200), (0, 0)].repeat(5));
    }

    #[test]
    fn template_persists_edits_and_invalid_files_recover_without_overwriting() {
        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                fs::remove_dir_all(&self.0).unwrap();
            }
        }
        let path = std::env::temp_dir().join(format!("gamegirl-controls-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let dir = TempDir(path);
        let file = dir.0.join("controls.txt");
        assert_eq!(load(&file).unwrap(), DEFAULTS);
        let original = fs::read_to_string(&file).unwrap();
        assert_eq!(parse(&original).unwrap(), DEFAULTS);
        let edited = original.replace("A = Z, a", "A = Space, y");
        fs::write(&file, &edited).unwrap();
        let saved = load(&file).unwrap();
        assert_eq!(saved[4], (Button::A, Keycode::Space, PadButton::Y));
        assert_eq!(fs::read_to_string(&file).unwrap(), edited);
        let mut input = with_pads();
        input.bindings = saved;
        let mut gb = joypad();
        for event in [add(0), press(Keycode::Z, false), down(100, PadButton::A)] {
            input.event(&mut gb, event);
        }
        assert_eq!(held(&mut gb), 0);
        input.event(&mut gb, press(Keycode::Space, false));
        assert_eq!(held(&mut gb), 0x10);
        input.event(&mut gb, lift(Keycode::Space));
        input.event(&mut gb, down(100, PadButton::Y));
        assert_eq!(held(&mut gb), 0x10);

        for bad in [
            "",
            "A = NotAKey, a",
            "A = Z, bogus",
            "A = Z, b",
            "A = X, a",
            "B = Z, a",
            "A = Escape, a",
            "A = F1, a",
            "A = F5, a",
            "A = F8, a",
            "A = Z a",
            "Extra = Z, a",
        ] {
            assert!(parse(&original.replace("A = Z, a", bad)).is_err(), "{bad}");
        }
        for bad in [
            edited.replace("B = X, b", "B = Space, b").into_bytes(),
            vec![0xFF],
            vec![b'#'; 16385],
        ] {
            fs::write(&file, &bad).unwrap();
            assert_eq!(load(&file).unwrap(), DEFAULTS);
            assert_eq!(fs::read(&file).unwrap(), bad);
        }
        fs::write(&file, edited).unwrap();
        assert_eq!(load(&file).unwrap(), saved);
    }
}
