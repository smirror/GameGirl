#[derive(Debug, Clone, Copy)]
pub(crate) enum OamAccess {
    Read,
    // Includes a 16-bit increment/decrement alone or alongside a write.
    Write,
    ReadIncDec,
}

/// Apply the DMG corruption pattern for the row scanned during one M-cycle.
pub(super) fn corrupt(oam: &mut [u8; 0xA0], row: usize, access: OamAccess) {
    if !(1..20).contains(&row) {
        return;
    }
    let current = row * 8;
    let prev = current - 8;

    // Pan Docs: the combined access has an extra stage before the normal read.
    // The bitwise word operations act independently on each byte lane.
    if matches!(access, OamAccess::ReadIncDec) && (4..19).contains(&row) {
        for i in 0..2 {
            let a = oam[prev - 8 + i];
            let b = oam[prev + i];
            let c = oam[current + i];
            let d = oam[prev + 4 + i];
            oam[prev + i] = (b & (a | c | d)) | (a & c & d);
        }
        oam.copy_within(prev..current, prev - 8);
        oam.copy_within(prev..current, current);
    }

    for i in 0..2 {
        let a = oam[current + i];
        let b = oam[prev + i];
        let c = oam[prev + 4 + i];
        oam[current + i] = match access {
            OamAccess::Write => ((a ^ c) & (b ^ c)) ^ c,
            OamAccess::Read | OamAccess::ReadIncDec => b | (a & c),
        };
    }
    oam.copy_within(prev + 2..current, current + 2);
}

#[cfg(test)]
mod tests {
    use super::{corrupt, OamAccess::*};

    fn fixture(row: usize) -> [u8; 0xA0] {
        let mut oam = [0x55; 0xA0];
        let start = row * 8;
        if row >= 2 {
            oam[start - 16..start - 14].copy_from_slice(&[0, 0xff]);
        }
        oam[start - 8..start].copy_from_slice(&[0xcc, 0x0c, 1, 2, 0xaa, 0xaa, 3, 4]);
        oam[start..start + 2].copy_from_slice(&[0xf0, 0xf0]);
        oam
    }

    #[test]
    fn first_row_is_immune() {
        let original = std::array::from_fn(|i| i as u8);
        for access in [Read, Write, ReadIncDec] {
            let mut oam = original;
            corrupt(&mut oam, 0, access);
            assert_eq!(oam, original);
        }
    }

    #[test]
    fn ordinary_access_only_changes_the_scanned_row() {
        for (access, lo, hi) in [(Read, 0xec, 0xac), (Write, 0xe8, 0xa8)] {
            let mut oam = fixture(4);
            let mut expected = oam;
            expected[32..40].copy_from_slice(&[lo, hi, 1, 2, 0xaa, 0xaa, 3, 4]);
            corrupt(&mut oam, 4, access);
            assert_eq!(oam, expected);
        }
    }

    #[test]
    fn combined_access_spreads_the_modified_previous_row_only_for_rows_4_to_18() {
        for row in 1..20 {
            let mut oam = fixture(row);
            let mut expected = oam;
            let start = row * 8;
            if matches!(row, 1..=3 | 19) {
                expected[start..start + 8].copy_from_slice(&[0xec, 0xac, 1, 2, 0xaa, 0xaa, 3, 4]);
            } else {
                for dest in expected[start - 16..start + 8].as_chunks_mut::<8>().0 {
                    dest.copy_from_slice(&[0xc8, 0xac, 1, 2, 0xaa, 0xaa, 3, 4]);
                }
            }
            corrupt(&mut oam, row, ReadIncDec);
            assert_eq!(oam, expected, "row {row}");
        }
    }
}
