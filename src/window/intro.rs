//! Desktop startup only. The game clock and the LCD texture are not involved.
mod clock;
mod logo;
#[cfg(test)]
mod tests;

use super::Input;
use crate::audio::Output;
use clock::{Cue, END, MERGE};
use sdl2::controller::Button;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{ScaleMode, WindowCanvas};
use std::time::Duration;

const PCM: &[u8; 62_400 * 4] = include_bytes!("intro/Crystal-GB.pcm");
pub(super) const CRYSTAL_GB: Cue = Cue {
    pcm: PCM,
    to_merge: Duration::from_millis(167),
};

#[derive(Debug, PartialEq)]
enum Action {
    Continue,
    Skip,
    Quit,
}

// Consume the whole event batch, including the skip button. Only device and
// focus changes are retained; no held button or one-frame tap reaches the ROM.
fn poll(input: &mut Input, events: impl Iterator<Item = Event>) -> Action {
    let mut action = Action::Continue;
    for event in events {
        input.device_event(&event);
        match event {
            Event::Quit { .. }
            | Event::Window {
                win_event: WindowEvent::Close,
                ..
            }
            | Event::KeyDown {
                keycode: Some(Keycode::Escape),
                ..
            } => return Action::Quit,
            Event::KeyDown {
                keycode: Some(Keycode::Return | Keycode::KpEnter | Keycode::Z),
                repeat: false,
                ..
            } => action = Action::Skip,
            Event::ControllerButtonDown {
                which,
                button: Button::Start | Button::A,
                ..
            } if input.accepts_pad(which) => action = Action::Skip,
            _ => {}
        }
    }
    action
}

fn next_frame(elapsed: Duration) -> Option<Duration> {
    let (_, next) = clock::frame_at(elapsed)?;
    Some(if elapsed >= MERGE { END } else { next })
}

/// Returns true on shutdown, before entering the game or saving any state.
pub(super) fn play(
    canvas: &mut WindowCanvas,
    events: &mut sdl2::EventPump,
    input: &mut Input,
    output: Option<&mut Output>,
    cue: Cue,
) -> Result<bool, String> {
    let creator = canvas.texture_creator();
    let mut texture = creator
        .create_texture_streaming(PixelFormatEnum::RGB24, 1280, 150)
        .map_err(|e| e.to_string())?;
    texture.set_scale_mode(ScaleMode::Linear);
    logo::draw(canvas, &mut texture, Duration::ZERO)?;
    canvas.present();
    let start = cue.start(canvas.window_mut(), output.as_deref())?;
    let mut pending = None;
    let mut deadline = Duration::ZERO;
    loop {
        let batch = pending
            .into_iter()
            .chain(events.poll_iter())
            .inspect(|event| {
                if matches!(
                    event,
                    Event::Window {
                        win_event: WindowEvent::Exposed,
                        ..
                    }
                ) {
                    deadline = Duration::ZERO;
                }
            });
        let action = poll(input, batch);
        if action != Action::Continue {
            if let Some(device) = output {
                device.reset();
            }
            return Ok(action == Action::Quit);
        }
        let elapsed = start.elapsed();
        if elapsed >= deadline {
            let Some(next) = next_frame(elapsed) else {
                return Ok(false);
            };
            logo::draw(canvas, &mut texture, elapsed)?;
            canvas.present();
            deadline = next;
        }
        let wait = deadline.saturating_sub(start.elapsed());
        // Wait wakes on input even during the still, including skip and quit.
        pending = events.wait_event_timeout((wait.as_secs_f64() * 1000.0).ceil() as u32);
    }
}
