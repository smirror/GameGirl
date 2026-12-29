use super::GameBoy;
use crate::cartridge;

#[path = "blargg.rs"]
mod blargg;

// blargg's common/shell.s stores text_out_addr in WRAM just after the
// three-byte test descriptor. Its verbose hex dump can run past $BFFF and
// overwrite the executing code at $C000. Consume full pages *only* after the
// producer wrote the character and terminator. Reuse the buffer by resetting
// the cursor high byte, never touching the ROM, CRC, result or CPU registers.
fn drain_text(gb: &mut GameBoy, output: &mut Vec<u8>) {
    const CURSOR: u16 = 0xD883;
    const START: u16 = 0xA004;
    const END: u16 = 0xBF04; // same low byte, headroom before the WRAM boundary
    if !output.is_empty() || gb.cpu().hl() != END - 1 || gb.bus().read8(END - 1) == 0 {
        return;
    }
    let cursor = u16::from_le_bytes([CURSOR, CURSOR + 1].map(|addr| gb.bus().read8(addr)));
    if cursor == END && gb.bus().read8(END) == 0 {
        assert_eq!(gb.bus().read8(0xA000), 0x80);
        let chunk = (START..END).map(|addr| gb.bus().read8(addr));
        output.extend(chunk);
        assert!(!output.contains(&0));
        gb.bus.write8(CURSOR + 1, START.to_le_bytes()[1]);
    }
}

#[test]
fn timing_effect() {
    // Only this single can recycle the log. Raw mode reproduces the overflow
    // without suppressing any checks on the independent combined cartridge.
    let raw = std::env::var_os("GAME_GIRL_BLARGG_RAW").is_some();
    blargg::check(
        "oam_bug",
        "rom_singles/7-timing_effect.gb",
        GameBoy::new_dmg,
        |gb, output| {
            if !raw {
                drain_text(gb, output);
            }
        },
    );
}

// All eight programs execute at $C000. Identify the seventh by matching its
// check_crc sequence against the original ROM block loaded from offset $A000.
// common/testing.s loads the complemented reference into BC:DE, then calls
// check_crc_ at this call site. common/crc.s keeps the running CRC in HRAM.
fn timing_crc_at_call(gb: &GameBoy) -> Option<(u32, u32)> {
    if gb.cpu().pc != 0xC09C {
        return None;
    }
    let check = &gb.bus().cartridge().rom_bytes()[0xA096..0xA09F];
    if !(0xC096..0xC09F)
        .map(|a| gb.bus().read8(a))
        .eq(check.iter().copied())
    {
        return None;
    }
    let &[0x01, c, b, 0x11, e, d, 0xCD, _, _] = check else {
        panic!("expected LD BC,nn; LD DE,nn; CALL check_crc_");
    };
    let expected = !u32::from_be_bytes([b, c, d, e]);
    let computed = !u32::from_le_bytes([0xFF80, 0xFF81, 0xFF82, 0xFF83].map(|a| gb.bus().read8(a)));
    Some((computed, expected))
}

#[test]
fn combined_without_output_intervention() {
    let mut crc = None;
    let text = blargg::check("oam_bug", "oam_bug.gb", GameBoy::new_dmg, |gb, _| {
        if let Some(pair) = timing_crc_at_call(gb) {
            assert!(crc.replace(pair).is_none(), "duplicate timing CRC check");
        }
    });
    let (computed, expected) = crc.expect("did not reach the timing CRC check");
    println!("07 CRC computed={computed:08X} ROM={expected:08X}\n{text}");
    assert_eq!(computed, expected, "timing CRC mismatch");
    for n in 1..=8 {
        let label = format!("{n:02}:ok");
        assert!(text.split_whitespace().any(|s| s == label), "{text}");
    }
}

// The dual-mode header would normally select CGB, which lacks this DMG bug.
blargg::singles!("oam_bug", new_dmg,
    lcd_sync => "1-lcd_sync.gb",
    causes => "2-causes.gb",
    non_causes => "3-non_causes.gb",
    scanline_timing => "4-scanline_timing.gb",
    timing_bug => "5-timing_bug.gb",
    timing_no_bug => "6-timing_no_bug.gb",
    instruction_effect => "8-instr_effect.gb",
);
