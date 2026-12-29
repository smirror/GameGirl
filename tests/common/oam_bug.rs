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
    if gb.cpu().hl() != END - 1 || gb.bus().read8(END - 1) == 0 {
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

// Independent control: the original combined cartridge runs the same eight
// checks with compact output, with no host writes to the machine at all.
#[test]
fn combined_without_output_intervention() {
    let text = blargg::check("oam_bug", "oam_bug.gb", GameBoy::new_dmg, |_, _| {});
    for n in 1..=8 {
        assert!(text.contains(&format!("{n:02}:ok")), "{text}");
    }
}

// The dual-mode header would normally select CGB, which lacks this DMG bug.
blargg::singles!("oam_bug", new_dmg, drain_text,
    lcd_sync => "1-lcd_sync.gb",
    causes => "2-causes.gb",
    non_causes => "3-non_causes.gb",
    scanline_timing => "4-scanline_timing.gb",
    timing_bug => "5-timing_bug.gb",
    timing_no_bug => "6-timing_no_bug.gb",
    timing_effect => "7-timing_effect.gb",
    instruction_effect => "8-instr_effect.gb",
);
