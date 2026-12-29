//! V1: magic/version, connected flag, two u64 latch times, u32 left length,
//! left and right solo snapshots (including ordered ROM IDs), then checksum.
//! Times are half base M-cycles; zero means no edge since the epoch.

use super::{checksum, commit, read_existing, TRAILER};
use crate::state::{invalid, require, State, MAX_STATE_BYTES};
use crate::{GameBoy, FRAME_M_CYCLES};
use std::io::{self, ErrorKind};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"GGLINK\0\x01";
const OVERHEAD: usize = MAGIC.len() + 1 + 2 * 8 + 4 + TRAILER;
const SIZES: RangeInclusive<usize> = OVERHEAD..=OVERHEAD + 2 * MAX_STATE_BYTES;

/// Append the right ROM fingerprint and linked slot suffix to the left path.
pub fn linked_snapshot_path(left_path: &Path, right: &GameBoy) -> PathBuf {
    let id = u64::from_le_bytes(checksum(right.bus().cartridge().rom_bytes()));
    let mut name = left_path.as_os_str().to_owned();
    name.push(format!(".{id:016x}.gglink"));
    name.into()
}

fn check_clocks(left: &GameBoy, right: &GameBoy) -> io::Result<()> {
    require(
        left.base_m_cycles().abs_diff(right.base_m_cycles()) < FRAME_M_CYCLES,
        "linked snapshot clocks too far apart",
    )
}

/// Create or replace a valid slot for this ordered pair of ROMs.
pub fn save_linked_snapshot(
    path: impl AsRef<Path>,
    left: &GameBoy,
    right: &GameBoy,
    connected: bool,
) -> io::Result<()> {
    check_clocks(left, right)?;
    let mut bytes = MAGIC.to_vec();
    connected.encode(&mut bytes);
    for gb in [left, right] {
        let at = gb.bus().serial.latched_at.unwrap_or(0);
        require(at <= gb.bus().link_time(), "future serial edge")?;
        u64::try_from(at)
            .map_err(|_| invalid("serial time out of range"))?
            .encode(&mut bytes);
    }
    let first = left.save_state()?;
    (first.len() as u32).encode(&mut bytes);
    bytes.extend_from_slice(&first);
    bytes.extend_from_slice(&right.save_state()?);
    bytes.extend_from_slice(&checksum(&bytes));
    commit(path.as_ref(), &bytes, SIZES, |existing| {
        if let Some(old) = existing {
            decode(old, left, right)?;
        }
        Ok(())
    })
}

/// Restore both machines atomically and return whether the cable was plugged in.
pub fn load_linked_snapshot(
    path: impl AsRef<Path>,
    left: &mut GameBoy,
    right: &mut GameBoy,
) -> io::Result<bool> {
    let bytes = read_existing(path.as_ref(), SIZES)?
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "linked snapshot not found"))?;
    let (a, b, connected) = decode(&bytes, left, right)?;
    *left = a;
    *right = b;
    Ok(connected)
}

fn decode(bytes: &[u8], left: &GameBoy, right: &GameBoy) -> io::Result<(GameBoy, GameBoy, bool)> {
    let (body, check) = bytes
        .split_last_chunk::<TRAILER>()
        .ok_or_else(|| invalid("truncated linked snapshot"))?;
    let mut input = body
        .strip_prefix(MAGIC)
        .ok_or_else(|| invalid("invalid linked snapshot or unsupported version"))?;
    require(
        checksum(body) == *check,
        "linked snapshot checksum mismatch",
    )?;
    let mut connected = false;
    let mut times = [0u64; 2];
    let mut length = 0u32;
    connected.decode(&mut input)?;
    times.decode(&mut input)?;
    length.decode(&mut input)?;
    let (first, second) = input
        .split_at_checked(length as usize)
        .ok_or_else(|| invalid("invalid linked snapshot length"))?;
    let mut a = left.decode_state(first)?;
    let mut b = right.decode_state(second)?;
    check_clocks(&a, &b)?;
    for (gb, time) in [&mut a, &mut b].into_iter().zip(times) {
        let at = u128::from(time);
        require(at <= gb.bus().link_time(), "future serial edge")?;
        gb.set_link_latch((at != 0).then_some(at));
    }
    Ok((a, b, connected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cartridge::Cartridge;

    #[test]
    fn valid_checksums_do_not_authorize_future_edges_or_peer_catch_up() {
        let cart = Cartridge::from_bytes(vec![0; 0x8000]).unwrap();
        let left = GameBoy::new(cart.clone());
        let mut right = GameBoy::new(cart);
        let first = left.save_state().unwrap();
        for (cycles, latch) in [(0, 1u64), (FRAME_M_CYCLES, 0)] {
            while right.base_m_cycles() < cycles {
                right.step().unwrap();
            }
            let mut bytes = MAGIC.to_vec();
            false.encode(&mut bytes);
            [0, latch].encode(&mut bytes);
            (first.len() as u32).encode(&mut bytes);
            bytes.extend_from_slice(&first);
            bytes.extend_from_slice(&right.save_state().unwrap());
            bytes.extend_from_slice(&checksum(&bytes));
            assert!(decode(&bytes, &left, &right).is_err());
        }
    }
}
