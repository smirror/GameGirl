//! Binary snapshots at CPU step boundaries, separate from battery saves.
//!
//! V1: magic/version, full-ROM fingerprint, model (0 DMG / 1 CGB), device
//! fields in declaration order in `fields!`, then a checksum of all preceding
//! bytes. Integers are little-endian. Hardware sizes and mapper variants come
//! from the model and cartridge, never from untrusted lengths. No ROM, host
//! paths, wall clock, external link peer or frontend state is serialized.

use crate::cgb::{Cgb, ColorVideo, DmaDestination, Palette};
use crate::save::checksum;
use crate::GameBoy;
use std::io::{self, ErrorKind, Read};

const MAGIC: &[u8; 8] = b"GGSTATE\x01";
// Leave headroom for host pacing deadlines after loading an untrusted file.
// Even at double speed this permits over 100,000 years of emulation.
const MAX_CYCLES: u64 = i64::MAX as u64;

/// Upper bound for a snapshot, including 128 KiB of mapper RAM, camera,
/// both LCD buffers in both formats, all CGB banks and the stereo queue.
pub const MAX_STATE_BYTES: usize = 512 * 1024;

impl GameBoy {
    /// Snapshot this machine without advancing time or draining audio.
    pub fn save_state(&self) -> io::Result<Vec<u8>> {
        require(
            self.m_cycles() <= MAX_CYCLES,
            "save state clock out of range",
        )?;
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&checksum(self.bus().cartridge().rom_bytes()));
        self.color_frame().is_some().encode(&mut out);
        self.encode(&mut out);
        out.extend_from_slice(&checksum(&out));
        require(out.len() <= MAX_STATE_BYTES, "save state too large")?;
        Ok(out)
    }

    /// Restore the saved hardware model and devices, or leave this machine
    /// untouched. The checksum detects mistakes; it is not authentication.
    pub fn load_state(&mut self, bytes: &[u8]) -> io::Result<()> {
        *self = self.decode_state(bytes)?;
        Ok(())
    }

    pub(crate) fn decode_state(&self, bytes: &[u8]) -> io::Result<Self> {
        require(bytes.len() <= MAX_STATE_BYTES, "save state too large")?;
        let (body, check) = bytes
            .split_last_chunk::<8>()
            .ok_or_else(|| invalid("truncated save state"))?;
        let mut input = body
            .strip_prefix(MAGIC)
            .ok_or_else(|| invalid("invalid save state or unsupported version"))?;
        require(checksum(body) == *check, "save state checksum mismatch")?;
        let cart = self.bus().cartridge();
        input = input
            .strip_prefix(&checksum(cart.rom_bytes()))
            .ok_or_else(|| invalid("save state belongs to a different ROM"))?;
        let mut color = false;
        color.decode(&mut input)?;
        // The candidate shares only immutable ROM bytes with the live machine.
        let mut candidate = if color {
            Self::new_cgb(cart.clone())
        } else {
            Self::new_dmg(cart.clone())
        };
        candidate.decode(&mut input)?;
        require(
            candidate.m_cycles() <= MAX_CYCLES,
            "save state clock out of range",
        )?;
        require(input.is_empty(), "trailing save state bytes")?;
        Ok(candidate)
    }
}

pub(crate) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

pub(crate) fn require(valid: bool, message: &'static str) -> io::Result<()> {
    if valid {
        Ok(())
    } else {
        Err(invalid(message))
    }
}

/// Decode into an isolated machine initialized with the right hardware.
/// Never invoke memory-mapped writes: those have side effects and cannot
/// restore internal latches or a transfer in progress.
pub(crate) trait State {
    fn encode(&self, out: &mut Vec<u8>);
    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()>;
}

// Keep one field list next to each private device. Exhaustive destructuring
// makes adding a device field without considering the format a compile error.
// `hardware` is an Option determined by the board/model, not a mutable latch.
// `skip` is immutable configuration supplied by the loaded ROM.
macro_rules! fields {
    ($ty:ident { $($field:ident),+ $(,)? $(; hardware: $hw:ident)? $(; skip: $($skip:ident),+)? }
        $(, |$v:ident| $valid:expr)? $(,)?) => {
        impl $crate::state::State for $ty {
            fn encode(&self, out: &mut Vec<u8>) {
                let Self { $($field,)+ $($hw,)? $($($skip: _,)+)? } = self;
                $($crate::state::State::encode($field, out);)+
                $(if let Some(device) = $hw {
                    $crate::state::State::encode(device, out);
                })?
            }

            fn decode(&mut self, input: &mut &[u8]) -> std::io::Result<()> {
                $($crate::state::State::decode(&mut self.$field, input)?;)+
                $(if let Some(device) = &mut self.$hw {
                    $crate::state::State::decode(device, input)?;
                })?
                $(let $v = &*self;
                  $crate::state::require($valid, concat!("invalid save state: ", stringify!($ty)))?;)?
                Ok(())
            }
        }
    };
}
pub(crate) use fields;

macro_rules! integers {
    ($($ty:ty),+) => {$(
        impl State for $ty {
            fn encode(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }

            fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
                let mut bytes = [0; size_of::<Self>()];
                input.read_exact(&mut bytes)?;
                *self = Self::from_le_bytes(bytes);
                Ok(())
            }
        }
    )+};
}
integers!(u8, u16, i16, u32, u64);

impl State for usize {
    fn encode(&self, out: &mut Vec<u8>) {
        (*self as u64).encode(out);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        let mut n = 0u64;
        n.decode(input)?;
        *self = n.try_into().map_err(|_| invalid("invalid index"))?;
        Ok(())
    }
}

impl State for bool {
    fn encode(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        let mut value = 0u8;
        value.decode(input)?;
        require(value <= 1, "invalid save state flag")?;
        *self = value != 0;
        Ok(())
    }
}

impl<T: State, const N: usize> State for [T; N] {
    fn encode(&self, out: &mut Vec<u8>) {
        for item in self {
            item.encode(out);
        }
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        for item in self {
            item.decode(input)?;
        }
        Ok(())
    }
}

impl<T: State + ?Sized> State for Box<T> {
    fn encode(&self, out: &mut Vec<u8>) {
        (**self).encode(out);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        (**self).decode(input)
    }
}

impl State for [u8] {
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(self);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        input.read_exact(self)
    }
}

impl State for Vec<u8> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.as_slice().encode(out);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        self.as_mut_slice().decode(input)
    }
}

impl<T: State + Default> State for Option<T> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.is_some().encode(out);
        if let Some(value) = self {
            value.encode(out);
        }
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        let mut present = false;
        present.decode(input)?;
        *self = present.then(T::default);
        if let Some(value) = self {
            value.decode(input)?;
        }
        Ok(())
    }
}

impl State for (u16, u8) {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out);
        self.1.encode(out);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        self.0.decode(input)?;
        self.1.decode(input)
    }
}

impl State for std::collections::VecDeque<[i16; 2]> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.len().encode(out);
        for frame in self {
            frame.encode(out);
        }
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        let mut len = 0usize;
        len.decode(input)?;
        require(len <= crate::apu::BUFFER_FRAMES, "invalid PCM queue length")?;
        self.clear();
        for _ in 0..len {
            let mut frame = [0i16; 2];
            frame.decode(input)?;
            require(
                frame
                    .iter()
                    .all(|v| v % 64 == 0 && v.unsigned_abs() <= 30_720),
                "invalid PCM sample",
            )?;
            self.push_back(frame);
        }
        Ok(())
    }
}

// V1 used only bits 4..12 of this word. Mark a suspended GDMA in bit 15.
// Older snapshots have it clear; older readers reject a suspended transfer
// instead of silently resuming the CPU in the middle of a copy.
impl State for DmaDestination {
    fn encode(&self, out: &mut Vec<u8>) {
        (self.offset | (u16::from(self.general) << 15)).encode(out);
    }

    fn decode(&mut self, input: &mut &[u8]) -> io::Result<()> {
        let mut word = 0u16;
        word.decode(input)?;
        require(word & !0x9FF0 == 0, "invalid VRAM DMA destination")?;
        self.offset = word & 0x1FF0;
        self.general = word & 0x8000 != 0;
        Ok(())
    }
}

fields!(
    Cgb {
        key1,
        half_cycle,
        svbk,
        source,
        destination,
        hdma5
    },
    |c| c.key1 & !0x81 == 0
        && c.svbk <= 7
        && c.source & 15 == 0
        && (!c.destination.general || c.transferring())
);
fields!(Palette { index, data }, |p| p.index & 0x40 == 0);
fields!(
    ColorVideo {
        bank1,
        vbk,
        opri,
        bg,
        obj,
        drawing,
        displayed
    },
    |v| v.vbk <= 1
        && v.opri <= 1
        && v.drawing
            .iter()
            .chain(v.displayed.iter())
            .flatten()
            .all(|&pixel| pixel <= 0x7FFF)
);
