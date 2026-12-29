use super::*;
use crate::window::{HEIGHT, PALETTE};
use sdl2::keyboard::Mod;
use sdl2::mouse::MouseButton;
use sdl2::pixels::PixelFormatEnum;
use sdl2::surface::Surface;
use std::fs;

fn key(keycode: Keycode) -> Event {
    Event::KeyDown {
        timestamp: 0,
        window_id: 0,
        scancode: None,
        keycode: Some(keycode),
        keymod: Mod::NOMOD,
        repeat: false,
    }
}

fn click(x: i32) -> Event {
    Event::MouseButtonDown {
        timestamp: 0,
        window_id: 0,
        which: 0,
        mouse_btn: MouseButton::Left,
        clicks: 1,
        x,
        y: HEIGHT as i32 + 20,
    }
}

#[test]
fn both_lcds_render_distinct_scaled_frames_into_the_same_canvas() {
    let mut player = LinkedPlayer::open(
        Path::new("roms/hello-world/hello-world.gb"),
        Path::new("roms/joypad/joypad.gb"),
        LinkedInput::for_test(),
        None,
        false,
    )
    .unwrap();
    let mut canvas = Surface::new(WIDTH * 2, HEIGHT + 48, PixelFormatEnum::RGB24)
        .unwrap()
        .into_canvas()
        .unwrap();
    let creator = canvas.texture_creator();
    let mut texture = super::super::screen_texture(&creator).unwrap();
    for _ in 0..5 {
        player.begin_period();
        player.render(&mut canvas, &mut texture).unwrap();
    }
    let pair = player.active.as_ref().unwrap();
    assert!(pair.left.gb.frame() != pair.right.gb.frame());
    let bytes = canvas.read_pixels(None, PixelFormatEnum::RGB24).unwrap();
    for (side, gb) in [&pair.left.gb, &pair.right.gb].into_iter().enumerate() {
        for (y, row) in gb.frame().iter().enumerate() {
            for (x, &pixel) in row.iter().enumerate() {
                let i = (y * 2 * WIDTH as usize + x) * super::super::SCALE as usize
                    + side * WIDTH as usize;
                assert_eq!(bytes[i * 3..i * 3 + 3], PALETTE[pixel as usize]);
            }
        }
    }
}

#[test]
fn chooser_preserves_pending_and_active_games_and_restores_cable_and_clocks() {
    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    let path = std::env::temp_dir().join(format!("gg-dual-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let dir = Dir(path);
    fs::write(dir.0.join("bad.gb"), [0]).unwrap();
    fs::copy("roms/hello-world/hello-world.gb", dir.0.join("first.gb")).unwrap();
    fs::copy("roms/joypad/joypad.gb", dir.0.join("second.gb")).unwrap();
    let mut player = LinkedPlayer::library(
        Browser::open(&dir.0).unwrap(),
        LinkedInput::for_test(),
        None,
    );
    let mut canvas = Surface::new(WIDTH * 2, HEIGHT + 48, PixelFormatEnum::RGB24)
        .unwrap()
        .into_canvas()
        .unwrap();
    let creator = canvas.texture_creator();
    let mut texture = super::super::screen_texture(&creator).unwrap();
    assert!(!player.event(key(Keycode::Down)));
    assert!(!player.event(key(Keycode::Return)));
    let mut held = key(Keycode::Return);
    if let Event::KeyDown { repeat, .. } = &mut held {
        *repeat = true;
    }
    assert!(!player.event(held));
    assert!(player.active.is_none());
    assert!(!player.event(key(Keycode::Up)));
    assert!(!player.event(key(Keycode::Return)));
    let chooser = player.chooser.as_ref().unwrap();
    assert!(chooser.menu.error.is_some());
    assert_eq!(
        chooser.first.as_ref().unwrap().path.file_name().unwrap(),
        "first.gb"
    );
    assert!(player.active.is_none());
    player.render(&mut canvas, &mut texture).unwrap();
    for k in [Keycode::Down, Keycode::Down, Keycode::Return] {
        assert!(!player.event(key(k)));
    }
    assert!(player.active.as_ref().unwrap().connected);
    assert!(!player.event(click(510)));
    player.render(&mut canvas, &mut texture).unwrap();
    let clocks = |p: &LinkedPlayer| {
        let pair = p.active.as_ref().unwrap();
        [pair.left.gb.base_m_cycles(), pair.right.gb.base_m_cycles()]
    };
    let saved = clocks(&player);
    assert!(saved.iter().all(|&c| c >= FRAME_M_CYCLES));
    assert!(!player.event(key(Keycode::F5)));
    assert!(player.title.ends_with("Pair saved"));
    assert!(!player.event(key(Keycode::F2)));
    assert!(player.active.as_ref().unwrap().connected);
    player.render(&mut canvas, &mut texture).unwrap();
    let later = clocks(&player);
    assert!(later[0] > saved[0] && later[1] > saved[1]);
    assert!(!player.event(click(830)));
    assert!(player.title.ends_with("Pair restored"));
    assert!(!player.active.as_ref().unwrap().connected);
    assert_eq!(clocks(&player), saved);
    player.render(&mut canvas, &mut texture).unwrap();
    assert_eq!(clocks(&player), later);
    for k in [Keycode::F1, Keycode::Down, Keycode::Return, Keycode::Escape] {
        assert!(!player.event(key(k)));
    }
    assert!(player.chooser.as_ref().unwrap().first.is_none());
    player.render(&mut canvas, &mut texture).unwrap();
    assert_eq!(clocks(&player), later);
    assert!(!player.event(key(Keycode::Escape)));
    assert!(player.chooser.is_none());
    assert_eq!(clocks(&player), later);
    fs::write(&player.active.as_ref().unwrap().slot, b"corrupt").unwrap();
    assert!(!player.event(key(Keycode::F2)));
    assert!(!player.event(key(Keycode::F8)));
    assert!(player.title.ends_with("Link error"));
    assert!(player.active.as_ref().unwrap().connected);
    assert_eq!(clocks(&player), later);
    assert!(player.event(key(Keycode::Escape)));
}
