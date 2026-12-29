//! Explicit, versioned battery files. No file I/O during emulation or on Drop.
//!
//! V1: magic/version, ROM fingerprint, mapper RAM (one byte per MBC2 cell),
//! optional live RTC + divider + Unix seconds, then a checksum of all preceding
//! bytes. Integers are little-endian; lengths come from the ROM, never the save.

use crate::cartridge::Cartridge;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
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
        let previous = read_existing(path, length)?;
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

        // Exclusive sibling creation also serializes cooperating writers. Never
        // truncate or delete an existing temporary file (e.g. after a crash).
        let mut name = self.path.as_os_str().to_owned();
        name.push(".tmp");
        let tmp = PathBuf::from(name);
        let mut file = File::create_new(&tmp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            if read_existing(&self.path, bytes.len())? != self.previous {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "battery save changed since load",
                ));
            }
            if self.previous.is_some() {
                fs::rename(&tmp, &self.path)
            } else {
                // Unlike rename, this cannot replace a file created since load.
                fs::hard_link(&tmp, &self.path)
            }
        })();
        if result.is_err() || self.previous.is_none() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        self.previous = Some(bytes);
        Ok(())
    }
}

fn read_existing(path: &Path, length: usize) -> io::Result<Option<Vec<u8>>> {
    let metadata = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !metadata.is_file() || metadata.len() != length as u64 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "not a regular battery save of the expected length",
        ));
    }
    let mut bytes = Vec::with_capacity(length);
    File::open(path)?
        .take(length as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() != length {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "battery save changed while reading",
        ));
    }
    Ok(Some(bytes))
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
