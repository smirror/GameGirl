use super::{Chooser, Pair, Session};
use crate::window::browser::{text, DIM, INK, MINT, TEXT};
use crate::window::{HEIGHT, WIDTH};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::{Canvas, RenderTarget};
use std::borrow::Cow;

const PANEL: Color = Color::RGB(25, 44, 60);
const AMBER: Color = Color::RGB(255, 200, 130);

pub(super) fn name(game: &Session) -> Cow<'_, str> {
    game.path.file_name().unwrap_or_default().to_string_lossy()
}

pub(super) fn library<T: RenderTarget>(
    canvas: &mut Canvas<T>,
    chooser: &Chooser,
) -> Result<(), String> {
    chooser.menu.draw(canvas, "ESC BACK   ENTER CHOOSE ROM")?;
    let x = WIDTH as i32 + 32;
    let first = chooser.first.as_ref();
    text(canvas, x, 23, 4, MINT, "LOCAL LINK")?;
    text(canvas, x, 65, 2, DIM, "TWO GAME BOYS / ONE CABLE")?;
    for (i, label, keys) in [
        (0, "P1  LEFT", "ARROWS   Z / X   BACKSPACE / ENTER"),
        (1, "P2  RIGHT", "WASD     J / K   U / I"),
    ] {
        let y = 98 + i * 156;
        let selected = i == i32::from(first.is_some());
        let color = if selected { MINT } else { DIM };
        canvas.set_draw_color(PANEL);
        canvas.fill_rect(Rect::new(x - 8, y, 592, 140))?;
        canvas.set_draw_color(color);
        canvas.fill_rect(Rect::new(x - 8, y, 4, 140))?;
        text(canvas, x + 12, y + 18, 3, color, label)?;
        let status = if selected {
            Cow::Borrowed("CHOOSE A ROM FROM THE LIBRARY")
        } else if let Some(game) = first {
            name(game)
        } else {
            Cow::Borrowed("WAITING FOR P1")
        };
        text(canvas, x + 12, y + 62, 2, TEXT, &format!("{status:.45}"))?;
        text(canvas, x + 12, y + 103, 2, DIM, &format!("DEFAULT: {keys}"))?;
    }
    text(canvas, x, 435, 2, MINT, "LINK STARTS CONNECTED")?;
    text(
        canvas,
        x,
        474,
        2,
        TEXT,
        "F1 NEW PAIR   F2 CONNECT / DISCONNECT",
    )?;
    text(canvas, x, 505, 2, TEXT, "F5 SAVE BOTH  F8 RESTORE BOTH")?;
    text(
        canvas,
        x,
        559,
        2,
        DIM,
        "P1 AND P2 USE SEPARATE BATTERY SAVES",
    )
}

// Mouse hit testing and drawing use the same geometry, between the two names.
const TOOLS: [(Keycode, i32, u32, &str); 4] = [
    (Keycode::F1, 320, 152, "F1 NEW PAIR"),
    (Keycode::F2, 480, 176, "F2 LINK ON"),
    (Keycode::F5, 664, 144, "F5 SAVE"),
    (Keycode::F8, 816, 144, "F8 LOAD"),
];

fn button(x: i32, width: u32) -> Rect {
    Rect::new(x, HEIGHT as i32 + 4, width, 40)
}

pub(super) fn click(event: &Event) -> Option<Keycode> {
    let Event::MouseButtonDown {
        x,
        y,
        mouse_btn: MouseButton::Left,
        ..
    } = *event
    else {
        return None;
    };
    TOOLS
        .into_iter()
        .find(|&(_, start, width, _)| button(start, width).contains_point((x, y)))
        .map(|tool| tool.0)
}

pub(super) fn toolbar<T: RenderTarget>(canvas: &mut Canvas<T>, pair: &Pair) -> Result<(), String> {
    canvas.set_draw_color(INK);
    canvas.fill_rect(Rect::new(0, HEIGHT as i32, WIDTH * 2, 48))?;
    let y = HEIGHT as i32 + 17;
    for (x, side, game) in [(12, "P1", &pair.left), (976, "P2", &pair.right)] {
        text(
            canvas,
            x,
            y,
            2,
            TEXT,
            &format!("{side}  {:.20}", name(game)),
        )?;
    }
    for (key, x, width, label) in TOOLS {
        let (bg, fg, label) = match key {
            Keycode::F2 if !pair.connected => (AMBER, INK, "F2 LINK OFF"),
            Keycode::F2 => (MINT, INK, label),
            _ => (PANEL, TEXT, label),
        };
        canvas.set_draw_color(bg);
        canvas.fill_rect(button(x, width))?;
        let center = x + width as i32 / 2;
        text(canvas, center - label.len() as i32 * 6, y, 2, fg, label)?;
    }
    Ok(())
}
