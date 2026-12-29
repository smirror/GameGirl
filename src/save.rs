//! Host persistence for versioned battery files and machine snapshots.
//! No file I/O during emulation or on Drop.
//!
//! Battery V1: magic/version, ROM fingerprint, mapper RAM (one byte per MBC2
//! cell), optional live RTC + divider + Unix seconds, then a checksum. Integers
//! are little-endian; lengths come from the ROM, never the save.

mod linked;
pub use linked::{linked_snapshot_path, load_linked_snapshot, save_linked_snapshot};

use crate::cartridge::Cartridge;
use crate::state::MAX_STATE_BYTES;
use crate::GameBoy;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"GGSAVE\0\x01";
const HEADER: usize = MAGIC.len() + 8;
const TRAILER: usize = 8;

/// A successful load authorizes replacement of just the bytes that were read.
#[derive(Debug)]
pub struct BatterySave {
    path: PathBuf,
    rom_id: [u8; 8],
    previous: Option<Vec<u8>>,
}

impl BatterySave {
    /// Load before starting the CPU. Missing files are normal; unrelated or
    /// corrupt files are errors and leave both the cartridge and file intact.
    pub fn load(
        path: impl AsRef<Path>,
        cart: &mut Cartridge,
        unix_seconds: u64,
    ) -> io::Result<Self> {
        if !cart.has_battery() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "cartridge has no battery",
            ));
        }
        let path = path.as_ref();
        let rom_id = checksum(cart.rom_bytes());
        let length = HEADER + cart.battery_len() + TRAILER;
        let previous = read_existing(path, length..=length)?;
        if let Some(bytes) = &previous {
            let (body, check) = bytes.split_at(length - TRAILER);
            if !body.starts_with(MAGIC)
                || body[MAGIC.len()..HEADER] != rom_id
                || checksum(body) != check
            {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "invalid battery save or wrong ROM",
                ));
            }
            cart.restore_battery(&body[HEADER..], unix_seconds)?;
        }
        Ok(Self {
            path: path.to_owned(),
            rom_id,
            previous,
        })
    }

    /// Commit only on a successful host exit or explicit save. A failed write
    /// never truncates the old file; a stale handle cannot overwrite a new save.
    pub fn flush(&mut self, cart: &Cartridge, unix_seconds: u64) -> io::Result<()> {
        if checksum(cart.rom_bytes()) != self.rom_id {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "save handle belongs to another ROM",
            ));
        }
        let mut bytes = Vec::with_capacity(HEADER + cart.battery_len() + TRAILER);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.rom_id);
        cart.append_battery(&mut bytes, unix_seconds);
        bytes.extend_from_slice(&checksum(&bytes));

        commit(&self.path, &bytes, bytes.len()..=bytes.len(), |existing| {
            if existing != self.previous.as_deref() {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "battery save changed since load",
                ));
            }
            Ok(())
        })?;
        self.previous = Some(bytes);
        Ok(())
    }
}

/// Restore a snapshot only after successfully decoding the entire file.
pub fn load_snapshot(path: impl AsRef<Path>, gb: &mut GameBoy) -> io::Result<()> {
    let bytes = read_existing(path.as_ref(), 0..=MAX_STATE_BYTES)?
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "snapshot not found"))?;
    gb.load_state(&bytes)
}

/// Create a slot or replace a valid snapshot belonging to this ROM.
pub fn save_snapshot(path: impl AsRef<Path>, gb: &GameBoy) -> io::Result<()> {
    let bytes = gb.save_state()?;
    commit(path.as_ref(), &bytes, 0..=MAX_STATE_BYTES, |existing| {
        if let Some(old) = existing {
            gb.decode_state(old)?;
        }
        Ok(())
    })
}

fn read_existing(path: &Path, sizes: RangeInclusive<usize>) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let max = *sizes.end() as u64;
    if !metadata.is_file() || metadata.len() > max || !sizes.contains(&(metadata.len() as usize)) {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "invalid save file or size",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "save changed while reading",
        ));
    }
    Ok(Some(bytes))
}

// Exclusive sibling creation serializes cooperating writers. Check the existing
// file while holding that slot, never deleting a pre-existing recovery file.
fn commit(
    path: &Path,
    bytes: &[u8],
    sizes: RangeInclusive<usize>,
    validate: impl FnOnce(Option<&[u8]>) -> io::Result<()>,
) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    let temp = PathBuf::from(name);
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let existing = read_existing(path, sizes)?;
        validate(existing.as_deref())?;
        if existing.is_some() {
            fs::rename(&temp, path)
        } else {
            // Unlike rename, this cannot clobber a concurrently created file.
            fs::hard_link(&temp, path)?;
            fs::remove_file(&temp)
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

// Stable FNV-1a for accidental corruption and wrong-game detection, not authentication.
pub(crate) fn checksum(bytes: &[u8]) -> [u8; 8] {
    bytes
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, &b| {
            (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
        .to_le_bytes()
}
