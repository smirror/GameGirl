//! Shared 60 Hz startup timeline; no machine, logo or soundtrack selection here.
use crate::audio::Output;
use game_girl::AUDIO_SAMPLE_RATE;
use std::time::{Duration, Instant};

pub(crate) const MERGE: Duration = Duration::from_millis(900);
pub(crate) const END: Duration = Duration::from_millis(2300);

// Each cue is a complete mix, never an overlay. Raw stereo s16le, 48 kHz.
const _: () = assert!(AUDIO_SAMPLE_RATE == 48_000);
pub(crate) struct Cue {
    pub(crate) pcm: &'static [u8],
    pub(crate) to_merge: Duration,
}

impl Cue {
    // Schedule on the device's sample clock, not the first poll after 733 ms.
    pub(super) fn track(&self, first_audible: Duration) -> Vec<i16> {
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

    pub(super) fn start(
        self,
        window: &mut sdl2::video::Window,
        output: Option<&Output>,
    ) -> Result<Instant, String> {
        // The compositor can expose the black window partway through SDL_ShowWindow.
        // SDL has no presentation timestamp; bracket the call on the monotonic clock.
        let showing = Instant::now();
        window.show();
        let start = showing + showing.elapsed() / 2;
        if let Some(device) = output {
            let samples = self.track(start.elapsed() + device.intro_latency());
            if !samples.is_empty() {
                device.start_intro(&samples)?;
            }
        }
        Ok(start)
    }
}

// Absolute deadlines: dropped frames are not replayed after a slow draw.
pub(super) fn frame_at(elapsed: Duration) -> Option<(usize, Duration)> {
    if elapsed >= END {
        return None;
    }
    let frame = elapsed.as_nanos() as u64 * 60 / 1_000_000_000;
    let next = Duration::from_nanos(((frame + 1) * 1_000_000_000).div_ceil(60));
    Some((frame as usize, next))
}
