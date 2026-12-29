use game_girl::cartridge::load_cartridge_file;
use game_girl::GameBoy;
use std::path::Path;

// blargg dmg_sound/readme.txt: the status and text in cartridge RAM are
// meaningful only together with the three-byte signature at $A001.
fn check_single(name: &str) {
    const LIMIT: u64 = 32_000_000;
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("roms/blargg-gb-tests/dmg_sound/rom_singles")
        .join(name);
    let mut gb = GameBoy::new(load_cartridge_file(path).unwrap());
    let mut running = false;
    loop {
        let target = (gb.m_cycles() + 1024).min(LIMIT);
        while gb.m_cycles() < target {
            gb.step()
                .unwrap_or_else(|e| panic!("{name}: {e} at {} M-cycles", gb.m_cycles()));
        }
        let [status, a, b, c] = [0xA000, 0xA001, 0xA002, 0xA003].map(|addr| gb.bus().read8(addr));
        let signed = [a, b, c] == [0xDE, 0xB0, 0x61];
        running |= signed && status == 0x80;
        if (signed && status != 0x80) || gb.m_cycles() >= LIMIT {
            let text: Vec<_> = (0xA004..=0xBFFF)
                .map(|addr| gb.bus().read8(addr))
                .take_while(|&byte| byte != 0)
                .collect();
            let text = String::from_utf8_lossy(&text);
            assert!(
                running && signed && status == 0 && text.contains("Passed") && gb.m_cycles() <= LIMIT,
                "{name}: PC={:04X}, {} M-cycles, running={running}, $A000={status:02X} {a:02X} {b:02X} {c:02X}\n{text}",
                gb.cpu().pc, gb.m_cycles()
            );
            println!(
                "{name}: DE B0 61, $A000=80 -> 00, Passed at {} M-cycles",
                gb.m_cycles()
            );
            return;
        }
    }
}

macro_rules! single {
    ($test:ident, $name:literal) => {
        #[test]
        fn $test() {
            check_single($name);
        }
    };
}

single!(registers, "01-registers.gb");
single!(length_counter, "02-len ctr.gb");
single!(trigger, "03-trigger.gb");
single!(sweep, "04-sweep.gb");
single!(sweep_details, "05-sweep details.gb");
single!(overflow_on_trigger, "06-overflow on trigger.gb");
single!(length_sweep_sync, "07-len sweep period sync.gb");
single!(length_during_power, "08-len ctr during power.gb");
single!(wave_read, "09-wave read while on.gb");
single!(wave_trigger, "10-wave trigger while on.gb");
single!(registers_after_power, "11-regs after power.gb");
single!(wave_write, "12-wave write while on.gb");
