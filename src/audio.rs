//! Optional host audio. Queuing and wall-clock waits never change device time.
use game_girl::{GameBoy, AUDIO_SAMPLE_RATE};
use sdl2::audio::{AudioQueue, AudioSpecDesired, AudioStatus};
use std::thread;
use std::time::{Duration, Instant};

const FRAME_BYTES: u32 = 4; // stereo i16

pub(crate) struct Output {
    queue: AudioQueue<i16>,
    samples: Vec<i16>,
    peer: Vec<i16>,
}

impl Output {
    pub(crate) fn open(sdl: &sdl2::Sdl) -> Result<Self, String> {
        let audio = sdl.audio()?;
        let spec = AudioSpecDesired {
            freq: Some(AUDIO_SAMPLE_RATE as i32),
            channels: Some(2),
            samples: Some(512),
        };
        let queue = audio.open_queue(None, &spec)?;
        eprintln!(
            "Audio: {} ({} Hz, stereo)",
            audio.current_audio_driver(),
            queue.spec().freq
        );
        Ok(Self {
            queue,
            samples: Vec::new(),
            peer: Vec::new(),
        })
    }

    pub(crate) fn submit(&mut self, gb: &mut GameBoy) -> Result<(), String> {
        self.samples.clear();
        gb.drain_audio(&mut self.samples);
        self.enqueue(self.samples.len())
    }

    pub(crate) fn submit_pair(
        &mut self,
        left: &mut GameBoy,
        right: &mut GameBoy,
    ) -> Result<(), String> {
        left.drain_audio(&mut self.samples);
        right.drain_audio(&mut self.peer);
        // Instructions can overshoot the frame boundary by different amounts.
        // Keep the unmatched tail for the next period rather than losing sync.
        let count = self.samples.len().min(self.peer.len());
        for (a, &b) in self.samples.iter_mut().zip(&self.peer) {
            *a = ((i32::from(*a) + i32::from(b)) / 2) as i16;
        }
        self.enqueue(count)?;
        self.samples.drain(..count);
        self.peer.drain(..count);
        Ok(())
    }

    fn enqueue(&self, count: usize) -> Result<(), String> {
        // Do not replay an unbounded backlog after a suspend or slow device.
        if self.queue.size() > FRAME_BYTES * AUDIO_SAMPLE_RATE / 10 {
            self.queue.clear();
        }
        if count > 0 {
            self.queue.queue_audio(&self.samples[..count])?;
            if self.queue.status() == AudioStatus::Paused {
                self.queue.resume();
            }
        }
        Ok(())
    }

    pub(crate) fn reset(&mut self) {
        self.queue.clear();
        self.samples.clear();
        self.peer.clear();
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        // The last queued block may still be in the driver's callback buffer.
        // Fail explicitly rather than hanging the CLI on a detached device.
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.queue.size() != 0 {
            if self.queue.status() != AudioStatus::Playing || Instant::now() >= deadline {
                return Err("audio device did not drain the playback queue".into());
            }
            thread::sleep(Duration::from_millis(2));
        }
        if self.queue.status() == AudioStatus::Playing {
            let block = f64::from(self.queue.spec().samples) / f64::from(AUDIO_SAMPLE_RATE);
            thread::sleep(Duration::from_secs_f64(block));
        }
        self.queue.pause();
        Ok(())
    }
}
