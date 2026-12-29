//! Local link play. Both consoles advance on one host clock, with or without
//! the cable. A single state slot keeps the two serial ports together.
mod ui;

use super::input::LinkedInput;
use super::session::Seat;
use super::{draw, shortcut, Browser, Session, WIDTH};
use crate::audio::Output;
use game_girl::link::step_linked;
use game_girl::save::{linked_snapshot_path, load_linked_snapshot, save_linked_snapshot};
use game_girl::FRAME_M_CYCLES;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::render::{Canvas, RenderTarget, Texture};
use std::path::{Path, PathBuf};

struct Pair {
    left: Session,
    right: Session,
    slot: PathBuf,
    connected: bool,
    target: u64,
}

impl Pair {
    fn new(left: Session, right: Session) -> Self {
        Self {
            slot: linked_snapshot_path(&left.path, &right.gb),
            left,
            right,
            connected: true,
            target: 0,
        }
    }

    fn toggle(&mut self) {
        self.connected = !self.connected;
        // An edge seen while unplugged must not clock the newly attached peer.
        self.left.gb.clear_link_timing();
        self.right.gb.clear_link_timing();
    }

    fn advance(&mut self) -> Result<(), String> {
        self.target += FRAME_M_CYCLES;
        let (left, right) = (&mut self.left.gb, &mut self.right.gb);
        if self.connected {
            while left.base_m_cycles().min(right.base_m_cycles()) < self.target {
                step_linked(left, right).map_err(|e| format!("Link: {e}"))?;
            }
        } else {
            for (name, gb) in [("P1", left), ("P2", right)] {
                while gb.base_m_cycles() < self.target {
                    gb.step().map_err(|e| format!("{name}: {e}"))?;
                }
            }
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<(), String> {
        save_linked_snapshot(&self.slot, &self.left.gb, &self.right.gb, self.connected)
            .map_err(|e| format!("Cannot save pair '{}': {e}", self.slot.display()))
    }

    fn restore(&mut self) -> Result<(), String> {
        self.connected = load_linked_snapshot(&self.slot, &mut self.left.gb, &mut self.right.gb)
            .map_err(|e| format!("Cannot load pair '{}': {e}", self.slot.display()))?;
        // An instruction can overshoot the LCD deadline on either side. Resume
        // the same cadence instead of rounding both clocks up on each load.
        let earlier = self
            .left
            .gb
            .base_m_cycles()
            .min(self.right.gb.base_m_cycles());
        self.target = earlier - earlier % FRAME_M_CYCLES;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        let left = self.left.flush();
        let right = self.right.flush();
        match (left, right) {
            (Err(a), Err(b)) => Err(format!("{a}\n{b}")),
            (a, b) => a.and(b),
        }
    }

    fn title(&self, notice: &str) -> String {
        let cable = if self.connected { "ON" } else { "OFF" };
        format!(
            "GameGirl  |  P1: {}  |  LINK {cable}  |  P2: {}  {notice}",
            ui::name(&self.left),
            ui::name(&self.right)
        )
    }
}

struct Chooser {
    menu: Browser,
    first: Option<Session>,
}

impl Chooser {
    fn new(menu: Browser) -> Self {
        Self { menu, first: None }
    }

    fn choose(&mut self, file: &Path) -> Result<Option<Pair>, String> {
        if self.first.is_none() {
            self.first = Some(Session::linked(file, Seat::Left)?);
            return Ok(None);
        }
        let second = Session::linked(file, Seat::Right)?;
        Ok(self.first.take().map(|first| Pair::new(first, second)))
    }
}

pub(super) struct LinkedPlayer {
    input: LinkedInput,
    output: Option<Output>,
    chooser: Option<Chooser>,
    active: Option<Pair>,
    title: String,
}

impl LinkedPlayer {
    pub(super) fn library(menu: Browser, input: LinkedInput, output: Option<Output>) -> Self {
        Self {
            input,
            output,
            chooser: Some(Chooser::new(menu)),
            active: None,
            title: String::new(),
        }
    }

    pub(super) fn open(
        a: &Path,
        b: &Path,
        input: LinkedInput,
        output: Option<Output>,
        resume: bool,
    ) -> Result<Self, String> {
        let mut pair = Pair::new(
            Session::linked(a, Seat::Left)?,
            Session::linked(b, Seat::Right)?,
        );
        if resume {
            pair.restore()?;
        }
        Ok(Self {
            input,
            output,
            chooser: None,
            title: pair.title(""),
            active: Some(pair),
        })
    }

    pub(super) fn begin_period(&mut self) {
        if self.chooser.is_none() {
            if let Some(pair) = &mut self.active {
                self.input
                    .begin_period(&mut pair.left.gb, &mut pair.right.gb);
            }
        }
    }

    fn browse(&mut self, event: Event) -> bool {
        self.input.device_event(&event);
        let Some(chooser) = &mut self.chooser else {
            return false;
        };
        // Holding Enter for P1 must not also choose P2 on key repeat.
        if matches!(
            event,
            Event::KeyDown {
                keycode: Some(Keycode::Return | Keycode::Right),
                repeat: true,
                ..
            }
        ) {
            return false;
        }
        if shortcut(&event) == Some(Keycode::Escape) {
            chooser.menu.error = None;
            if chooser.first.take().is_none() {
                let Some(pair) = &self.active else {
                    return true;
                };
                self.title = pair.title("");
                self.chooser = None;
                self.begin_period();
            }
        } else if let Some(file) = chooser.menu.event(event) {
            match chooser.choose(&file) {
                Ok(Some(pair)) => {
                    self.title = pair.title("");
                    self.active = Some(pair);
                    self.chooser = None;
                    self.begin_period();
                }
                Ok(None) => chooser.menu.error = None,
                Err(e) => chooser.menu.error = Some(e),
            }
        }
        false
    }

    pub(super) fn event(&mut self, event: Event) -> bool {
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
        if self.chooser.is_some() {
            return self.browse(event);
        }
        let Some(pair) = &mut self.active else {
            return false;
        };
        let action = shortcut(&event).or_else(|| ui::click(&event));
        let result = match action {
            Some(Keycode::F1) => {
                // Commit before the chooser opens a potentially identical slot.
                // Keep both old machines paused until both new ROMs are valid.
                let parent = pair
                    .left
                    .path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                Browser::open(parent).and_then(|menu| {
                    pair.flush()?;
                    self.input.release(&mut pair.left.gb, &mut pair.right.gb);
                    if let Some(audio) = &mut self.output {
                        audio.reset();
                    }
                    self.chooser = Some(Chooser::new(menu));
                    Ok("")
                })
            }
            Some(Keycode::F2) => {
                pair.toggle();
                Ok("")
            }
            Some(Keycode::F5) => pair.snapshot().map(|()| "Pair saved"),
            Some(Keycode::F8) => pair.restore().map(|()| {
                self.input.release(&mut pair.left.gb, &mut pair.right.gb);
                if let Some(audio) = &mut self.output {
                    audio.reset();
                }
                "Pair restored"
            }),
            _ => {
                return self
                    .input
                    .event(&mut pair.left.gb, &mut pair.right.gb, event)
            }
        };
        let notice = result.unwrap_or_else(|e| {
            eprintln!("{e}");
            "Link error"
        });
        self.title = pair.title(notice);
        false
    }

    pub(super) fn render<T: RenderTarget>(
        &mut self,
        canvas: &mut Canvas<T>,
        texture: &mut Texture<'_>,
    ) -> Result<&str, String> {
        if let Some(chooser) = &self.chooser {
            self.title = chooser.menu.title();
            ui::library(canvas, chooser)?;
        } else if let Some(pair) = &mut self.active {
            pair.advance()?;
            let (left, right) = (&mut pair.left.gb, &mut pair.right.gb);
            self.input.update_rumble(left, right);
            if let Some(audio) = &mut self.output {
                audio.submit_pair(left, right)?;
            }
            draw(canvas, texture, left, 0)?;
            draw(canvas, texture, right, WIDTH as i32)?;
            ui::toolbar(canvas, pair)?;
        }
        Ok(&self.title)
    }

    pub(super) fn finish(mut self, save: bool) -> Result<(), String> {
        if let Some(pair) = &mut self.active {
            self.input.release(&mut pair.left.gb, &mut pair.right.gb);
        }
        if let Some(audio) = self.output {
            audio.finish()?;
        }
        if let Some(mut pair) = self.active {
            if save {
                pair.snapshot()?;
            }
            pair.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
