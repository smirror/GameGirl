use super::*;
use crate::window::{screen_texture, Browser, Player, Session, HEIGHT, WIDTH};
use sdl2::keyboard::{Keycode, Mod};
use std::path::Path;

fn key(code: Keycode, repeat: bool) -> Event {
    Event::KeyDown {
        timestamp: 0,
        window_id: 0,
        keycode: Some(code),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat,
    }
}

#[test]
fn sample_clock_contains_exactly_one_complete_cue_even_across_dropped_frames() {
    let track = CRYSTAL_GB.track(Duration::ZERO);
    let at = |ms: usize| ms * 48 * 2;
    assert!(track[..at(733)].iter().all(|&s| s == 0));
    for ms in [733, 900] {
        assert!(track[at(ms)..at(ms + 1)].iter().any(|s| s.abs() > 500));
        assert!(track[at(ms - 1)..at(ms)].iter().all(|s| s.abs() < 10));
    }
    let tail: Vec<_> = track[at(733)..]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    assert_eq!(tail, PCM);
    let early = CRYSTAL_GB.track(Duration::from_millis(40));
    assert_eq!(early, track[at(40)..]);
    assert_eq!(CRYSTAL_GB.track(MERGE), track[at(900)..]);
    assert!(CRYSTAL_GB.track(END).is_empty());

    let ms = Duration::from_millis;
    assert_eq!(
        next_frame(Duration::ZERO),
        Some(Duration::from_nanos(16_666_667))
    );
    assert_eq!(next_frame(ms(732)), next_frame(ms(733)));
    assert_eq!(next_frame(ms(734)), Some(ms(750)));
    assert_eq!(next_frame(ms(899)), Some(MERGE));
    assert_eq!(next_frame(MERGE), Some(END));
    assert_eq!(next_frame(ms(2299)), Some(END));
    assert_eq!(next_frame(END), None);
    assert_eq!(next_frame(ms(12_000)), None);
}

#[test]
fn replacement_is_a_single_mix_aligned_to_the_same_visual_merge() {
    let other = Cue {
        pcm: &[1, 0, 255, 255],
        to_merge: Duration::from_millis(250),
    };
    let samples = other.track(Duration::ZERO);
    let start = 650 * 48 * 2;
    assert!(samples[..start].iter().all(|&s| s == 0));
    assert_eq!(&samples[start..], &[1, -1]);
    assert_eq!(next_frame(MERGE), Some(END));
}

#[test]
fn skip_is_consumed_and_quit_wins_over_skip() {
    let mut input = Input::for_test();
    let mut menu = Browser::open(Path::new("roms/joypad")).unwrap();
    let mut game = Session::open(Path::new("roms/joypad/joypad.gb"), None).unwrap();
    input.begin_period(&mut game.gb);
    let before = game.gb.save_state().unwrap();
    for code in [Keycode::Return, Keycode::Z] {
        assert_eq!(
            poll(&mut input, [key(code, false)].into_iter()),
            Action::Skip
        );
        assert!(menu.event(key(code, true)).is_none());
        assert!(!input.event(&mut game.gb, key(code, true)));
    }
    let pad = |button| Event::ControllerButtonDown {
        timestamp: 0,
        which: 3,
        button,
    };
    assert_eq!(
        poll(&mut input, [pad(Button::A)].into_iter()),
        Action::Continue
    );
    input.device_event(&Event::ControllerDeviceAdded {
        timestamp: 0,
        which: 3,
    });
    for button in [Button::Start, Button::A] {
        assert_eq!(poll(&mut input, [pad(button)].into_iter()), Action::Skip);
    }
    input.begin_period(&mut game.gb);
    assert_eq!(game.gb.save_state().unwrap(), before);
    assert!(menu.event(key(Keycode::Return, false)).is_some());
    for exit in [
        key(Keycode::Escape, false),
        Event::Quit { timestamp: 0 },
        Event::Window {
            timestamp: 0,
            window_id: 0,
            win_event: WindowEvent::Close,
        },
    ] {
        assert_eq!(
            poll(&mut input, [key(Keycode::Z, false), exit].into_iter()),
            Action::Quit
        );
    }
}

#[test]
fn dummy_desktop_intro_preserves_the_first_game_frames_and_snapshot() {
    use sdl2::hint::{set_with_priority, Hint};
    for hint in ["SDL_VIDEODRIVER", "SDL_AUDIODRIVER"] {
        assert!(set_with_priority(hint, "dummy", &Hint::Override));
    }
    let sdl = sdl2::init().unwrap();
    let video = sdl.video().unwrap();
    assert_eq!(video.current_video_driver(), "dummy");
    let window = video
        .window("startup", WIDTH, HEIGHT)
        .hidden()
        .build()
        .unwrap();
    let mut canvas = window.into_canvas().software().build().unwrap();
    let mut events = sdl.event_pump().unwrap();
    let creator = canvas.texture_creator();
    let mut screen = screen_texture(&creator).unwrap();
    let mut run = |intro| {
        let mut player = Player {
            active: Some(Session::open(Path::new("roms/joypad/joypad.gb"), None).unwrap()),
            browser: None,
            input: Input::for_test(),
            output: None,
            title: String::new(),
            target: 0,
        };
        if intro {
            assert!(!play(
                &mut canvas,
                &mut events,
                &mut player.input,
                None,
                CRYSTAL_GB
            )
            .unwrap());
        }
        for frame in 0..8 {
            if frame == 4 {
                player.event(key(Keycode::Z, false), false, &crate::Desktop::default());
            }
            player
                .render(&mut canvas, &mut screen, false, &mut None)
                .unwrap();
        }
        let pixels = canvas.read_pixels(None, PixelFormatEnum::RGB24).unwrap();
        let state = player.active.unwrap().gb.save_state().unwrap();
        (pixels, state)
    };
    let (pixels, state) = run(false);
    let (after, saved) = run(true);
    assert!(pixels == after);
    assert!(state == saved);

    let mut device = Output::open(&sdl).unwrap();
    sdl.event()
        .unwrap()
        .push_event(key(Keycode::Return, false))
        .unwrap();
    assert!(!play(
        &mut canvas,
        &mut events,
        &mut Input::for_test(),
        Some(&mut device),
        CRYSTAL_GB
    )
    .unwrap());
    // finish would exceed its one-second drain bound if skip left the track queued.
    device.finish().unwrap();
}
