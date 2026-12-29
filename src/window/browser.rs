//! Small, keyboard- and mouse-driven directory chooser; no native dialog
//! process or font installation is required. The OS title shows the full name.
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use sdl2::render::{Canvas, RenderTarget};
use std::path::{Path, PathBuf};

const ROWS: usize = 9;
const TOP: i32 = 98;
const STEP: i32 = 42;
pub(super) const INK: Color = Color::RGB(13, 26, 38);
pub(super) const MINT: Color = Color::RGB(147, 248, 193);
pub(super) const DIM: Color = Color::RGB(141, 171, 192);
pub(super) const TEXT: Color = Color::RGB(227, 240, 249);

pub(super) struct Browser {
    dir: PathBuf,
    entries: Vec<PathBuf>,
    selected: usize,
    pub(super) error: Option<String>,
}

impl Browser {
    pub(super) fn open(dir: &Path) -> Result<Self, String> {
        let dir = dir.canonicalize().map_err(|e| e.to_string())?;
        let mut entries = vec![];
        for entry in dir.read_dir().map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() || (kind.is_file() && crate::is_supported_rom_path(entry.path())) {
                entries.push(entry.path());
            }
        }
        entries.sort_by_cached_key(|p| (p.is_dir(), p.to_string_lossy().to_lowercase()));
        Ok(Self {
            dir,
            entries,
            selected: 0,
            error: None,
        })
    }

    pub(super) fn title(&self) -> String {
        let path = self.entries.get(self.selected).unwrap_or(&self.dir);
        format!(
            "GameGirl  |  {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
    }

    fn first(&self) -> usize {
        self.selected / ROWS * ROWS
    }

    fn enter(&mut self, path: PathBuf) -> Option<PathBuf> {
        if !path.is_dir() {
            return Some(path);
        }
        match Self::open(&path) {
            Ok(next) => *self = next,
            Err(error) => self.error = Some(error),
        }
        None
    }

    pub(super) fn event(&mut self, event: Event) -> Option<PathBuf> {
        let last = self.entries.len().saturating_sub(1);
        match event {
            Event::KeyDown {
                keycode: Some(key),
                repeat,
                ..
            } => {
                self.error = None;
                match key {
                    Keycode::Up => self.selected = self.selected.saturating_sub(1),
                    Keycode::Down => self.selected = (self.selected + 1).min(last),
                    Keycode::PageUp => self.selected = self.selected.saturating_sub(ROWS),
                    Keycode::PageDown => self.selected = (self.selected + ROWS).min(last),
                    Keycode::Backspace | Keycode::Left => {
                        return self.enter(self.dir.parent()?.to_owned())
                    }
                    // Holding Enter to skip startup must not select a ROM.
                    Keycode::Return if repeat => return None,
                    Keycode::Return | Keycode::Right => {
                        return self.enter(self.entries.get(self.selected)?.clone())
                    }
                    _ => {}
                }
            }
            Event::MouseWheel { y, .. } => {
                self.selected = self.selected.saturating_add_signed(-(y as isize)).min(last);
            }
            Event::MouseButtonDown {
                x: 24..=615,
                y,
                mouse_btn: MouseButton::Left,
                ..
            } if (TOP..TOP + STEP * ROWS as i32).contains(&y) => {
                let i = self.first() + ((y - TOP) / STEP) as usize;
                let path = self.entries.get(i)?.clone();
                self.selected = i;
                return self.enter(path);
            }
            Event::DropFile { filename, .. } => return self.enter(filename.into()),
            _ => {}
        }
        None
    }

    pub(super) fn draw<T: RenderTarget>(
        &self,
        canvas: &mut Canvas<T>,
        shortcuts: &str,
    ) -> Result<(), String> {
        canvas.set_draw_color(INK);
        canvas.clear();
        text(canvas, 32, 23, 4, MINT, "GAMEGIRL")?;
        text(canvas, 472, 30, 2, DIM, "ROM LIBRARY")?;
        let folder = self.dir.file_name().unwrap_or_default().to_string_lossy();
        text(canvas, 32, 65, 2, DIM, &format!("/ {folder}"))?;
        if self.entries.is_empty() {
            text(
                canvas,
                32,
                TOP + 15,
                2,
                TEXT,
                "NO ROMS - DROP A GB OR GBC FILE HERE",
            )?;
        }
        for (index, path) in self
            .entries
            .iter()
            .enumerate()
            .skip(self.first())
            .take(ROWS)
        {
            let y = TOP + (index % ROWS) as i32 * STEP;
            let selected = self.selected == index;
            canvas.set_draw_color(if selected {
                MINT
            } else {
                Color::RGB(25, 44, 60)
            });
            canvas.fill_rect(Rect::new(24, y, 592, 38))?;
            let color = if selected { INK } else { TEXT };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let prefix = if path.is_dir() {
                "+"
            } else if selected {
                ">"
            } else {
                " "
            };
            text(canvas, 36, y + 12, 2, color, &format!("{prefix} {name}"))?;
        }
        if let Some(error) = &self.error {
            text(canvas, 32, 486, 2, Color::RGB(255, 156, 137), error)?;
        } else {
            text(
                canvas,
                32,
                486,
                2,
                DIM,
                "UP/DOWN SELECT   ENTER OPEN   LEFT PARENT",
            )?;
        }
        text(canvas, 32, 531, 2, TEXT, shortcuts)
    }
}

const TOOLS: [(Keycode, &str); 3] = [
    (Keycode::F1, "F1  LIBRARY"),
    (Keycode::F5, "F5  SAVE"),
    (Keycode::F8, "F8  LOAD"),
];

pub(super) fn toolbar_click(event: &Event) -> Option<Keycode> {
    if let Event::MouseButtonDown {
        mouse_btn: MouseButton::Left,
        x: x @ 0..=639,
        y: 576..=623,
        ..
    } = *event
    {
        return Some(TOOLS[x as usize * 3 / 640].0);
    }
    None
}

pub(super) fn toolbar<T: RenderTarget>(canvas: &mut Canvas<T>) -> Result<(), String> {
    canvas.set_draw_color(INK);
    canvas.fill_rect(Rect::new(0, 576, 640, 48))?;
    for (i, (_, label)) in TOOLS.iter().enumerate() {
        let x = (i * 640 / 3) as i32;
        canvas.set_draw_color(Color::RGB(25, 44, 60));
        canvas.fill_rect(Rect::new(x + 4, 580, 205, 40))?;
        text(canvas, x + 30, 593, 2, MINT, label)?;
    }
    Ok(())
}

// Five columns per character, top bit at the top of the 7-pixel line.
fn glyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        'A' => [63, 72, 72, 72, 63],
        'B' => [127, 73, 73, 73, 54],
        'C' => [62, 65, 65, 65, 34],
        'D' => [127, 65, 65, 34, 28],
        'E' => [127, 73, 73, 73, 65],
        'F' => [127, 72, 72, 72, 64],
        'G' => [62, 65, 65, 69, 38],
        'H' => [127, 8, 8, 8, 127],
        'I' => [65, 65, 127, 65, 65],
        'J' => [2, 1, 65, 126, 64],
        'K' => [127, 8, 20, 34, 65],
        'L' => [127, 1, 1, 1, 1],
        'M' => [127, 32, 24, 32, 127],
        'N' => [127, 32, 16, 8, 127],
        'O' => [62, 65, 65, 65, 62],
        'P' => [127, 72, 72, 72, 48],
        'Q' => [62, 65, 69, 66, 61],
        'R' => [127, 72, 76, 74, 49],
        'S' => [49, 73, 73, 73, 70],
        'T' => [64, 64, 127, 64, 64],
        'U' => [126, 1, 1, 1, 126],
        'V' => [124, 2, 1, 2, 124],
        'W' => [126, 1, 14, 1, 126],
        'X' => [99, 20, 8, 20, 99],
        'Y' => [96, 16, 15, 16, 96],
        'Z' => [67, 69, 73, 81, 97],
        '0' => [62, 69, 73, 81, 62],
        '1' => [0, 33, 127, 1, 0],
        '2' => [33, 67, 69, 73, 49],
        '3' => [34, 65, 73, 73, 54],
        '4' => [12, 20, 36, 127, 4],
        '5' => [114, 81, 81, 81, 78],
        '6' => [62, 73, 73, 73, 6],
        '7' => [64, 71, 72, 80, 96],
        '8' => [54, 73, 73, 73, 54],
        '9' => [48, 73, 73, 73, 62],
        ' ' => [0; 5],
        '.' => [0, 0, 3, 0, 0],
        '-' => [8; 5],
        '_' => [1; 5],
        '/' => [2, 4, 8, 16, 32],
        ':' => [0, 0, 34, 0, 0],
        '+' => [8, 8, 62, 8, 8],
        '>' => [0, 34, 20, 8, 0],
        _ => [32, 64, 69, 72, 48],
    }
}

pub(super) fn text<T: RenderTarget>(
    canvas: &mut Canvas<T>,
    x: i32,
    y: i32,
    size: i32,
    color: Color,
    value: &str,
) -> Result<(), String> {
    canvas.set_draw_color(color);
    let mut dots = Vec::new();
    for (i, ch) in value.chars().take(48).enumerate() {
        for (column, data) in glyph(ch).into_iter().enumerate() {
            for row in 0..7 {
                if data & (64 >> row) != 0 {
                    dots.push(Rect::new(
                        x + (i * 6 + column) as i32 * size,
                        y + row * size,
                        size as u32,
                        size as u32,
                    ));
                }
            }
        }
    }
    if dots.is_empty() {
        Ok(())
    } else {
        canvas.fill_rects(&dots)
    }
}
