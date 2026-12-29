//! Desktop startup only. The game clock and the LCD texture are not involved.
mod logo;
#[cfg(test)]
mod tests;

use super::Input;
use crate::audio::Output;
use game_girl::AUDIO_SAMPLE_RATE;
use sdl2::controller::Button;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::pixels::PixelFormatEnum;
use sdl2::render::{ScaleMode, WindowCanvas};
use std::time::{Duration, Instant};

const MERGE: Duration = Duration::from_millis(900);
const END: Duration = Duration::from_millis(2300);

// Each cue is a complete mix, never an overlay. Raw stereo s16le, 48 kHz.
const _: () = assert!(AUDIO_SAMPLE_RATE == 48_000);
pub(super) struct Cue {
    pcm: &'static [u8],
    to_merge: Duration,
}

const PCM: &[u8; 62_400 * 4] = include_bytes!("intro/Crystal-GB.pcm");
pub(super) const CRYSTAL_GB: Cue = Cue {
    pcm: PCM,
    to_merge: Duration::from_millis(167),
};

impl Cue {
    // Schedule on the device's sample clock, not the first poll after 733 ms.
    fn track(&self, first_audible: Duration) -> Vec<i16> {
        let onset = MERGE - self.to_merge;
        let frames =
            |d: Duration| (d.as_secs_f64() * f64::from(AUDIO_SAMPLE_RATE)).round() as usize;
        let silence = frames(onset.saturating_sub(first_audible));
        // If the clock jumped while opening the window, don't restart a late cue.
        let skip = frames(first_audible.saturating_sub(onset)).min(self.pcm.len() / 4);
        let pcm = &self.pcm[skip * 4..];
        let mut samples = Vec::with_capacity(silence * 2 + pcm.len() / 2);
        samples.resize(silence * 2, 0);
        samples.extend(
            pcm.as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes),
        );
        samples
    }
}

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

// Absolute deadlines: dropped frames are not replayed after a slow draw.
fn next_frame(elapsed: Duration) -> Option<Duration> {
    if elapsed >= END {
        return None;
    }
    if elapsed >= MERGE {
        return Some(END);
    }
    let frame = elapsed.as_nanos() as u64 * 60 / 1_000_000_000 + 1;
    Some(Duration::from_nanos((frame * 1_000_000_000).div_ceil(60)))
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
    // The compositor can expose the black window partway through SDL_ShowWindow.
    // SDL has no presentation timestamp; bracket the call on the monotonic clock.
    let showing = Instant::now();
    canvas.window_mut().show();
    let start = showing + showing.elapsed() / 2;
    if let Some(device) = &output {
        let samples = cue.track(start.elapsed() + device.intro_latency());
        if !samples.is_empty() {
            device.start_intro(&samples)?;
        }
    }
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
