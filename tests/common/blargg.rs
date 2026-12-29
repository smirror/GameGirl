use super::{cartridge, GameBoy};
use std::path::Path;

// The RAM protocol in blargg's readmes is not the CLI's serial PASS protocol.
// Require the signature, an observed running state, success code *and* text.
pub(super) fn check(
    suite: &str,
    name: &str,
    boot: fn(cartridge::Cartridge) -> GameBoy,
    mut collect_output: impl FnMut(&mut GameBoy, &mut Vec<u8>),
) -> String {
    const LIMIT: u64 = 32_000_000;
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("roms/blargg-gb-tests")
        .join(suite)
        .join(name);
    let mut gb = boot(cartridge::load_cartridge_file(path).unwrap());
    let mut output = Vec::new();
    // Diagnostic reproduction switch: never changes the pass conditions.
    let raw = std::env::var_os("GAME_GIRL_BLARGG_RAW").is_some();
    let model = if gb.color_frame().is_some() {
        "CGB"
    } else {
        "DMG"
    };
    let mut running = false;
    loop {
        let target = (gb.m_cycles() + 1024).min(LIMIT);
        while gb.m_cycles() < target {
            gb.step()
                .unwrap_or_else(|e| panic!("{suite}/{name}: {e} at {} M-cycles", gb.m_cycles()));
            if running && !raw {
                collect_output(&mut gb, &mut output);
            }
        }
        let [status, a, b, c] = [0xA000, 0xA001, 0xA002, 0xA003].map(|addr| gb.bus().read8(addr));
        let signed = [a, b, c] == [0xDE, 0xB0, 0x61];
        running |= signed && status == 0x80;
        if (signed && status != 0x80) || gb.m_cycles() >= LIMIT {
            let drained = output.len();
            output.extend(
                (0xA004..=0xBFFF)
                    .map(|addr| gb.bus().read8(addr))
                    .take_while(|&byte| byte != 0),
            );
            let text = String::from_utf8_lossy(&output);
            let pass = running
                && signed
                && status == 0
                && text.lines().any(|line| line.trim() == "Passed")
                && gb.m_cycles() <= LIMIT;
            println!("{suite}/{name}: {model} {a:02X} {b:02X} {c:02X}, running={running} status={status:02X} at {} M-cycles: {} ({} bytes, {drained} drained)", gb.m_cycles(), if pass { "Passed" } else { "Failed" }, output.len());
            assert!(
                pass,
                "{suite}/{name}: PC={:04X}, {model} status={status:02X} after {} M-cycles\n{:.512}",
                gb.cpu().pc,
                gb.m_cycles(),
                text
            );
            return text.into_owned();
        }
    }
}

macro_rules! singles {
    ($suite:literal, $boot:ident, $collect:expr, $($test:ident => $name:literal),+ $(,)?) => {
        $(#[test]
        fn $test() {
            blargg::check($suite, concat!("rom_singles/", $name), GameBoy::$boot, $collect);
        })+
    };
}

pub(super) use singles;
