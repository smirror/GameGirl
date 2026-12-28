use std::path::Path;
use std::process::{Command, Output};

use game_girl::cartridge::load_cartridge_file;
use game_girl::GameBoy;

fn serial_cli(limit: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_game_girl"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["--test-rom", "roms/serial/pass.gb", limit])
        .output()
        .unwrap()
}

#[test]
fn cli_runs_the_fixture_but_rejects_a_late_pass() {
    let output = serial_cli("6000");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.starts_with(b"PASS (PC=0x"));

    let output = serial_cli("100");
    assert!(!output.status.success());
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("timeout") && error.contains("PC=0x") && error.contains("M-cycles"));
}

#[test]
fn cli_rejects_invalid_cycle_budgets() {
    for limit in ["0", "-1", "abc"] {
        let output = serial_cli(limit);
        assert!(!output.status.success());
        assert!(String::from_utf8(output.stderr)
            .unwrap()
            .contains("positive integer"));
    }
}

#[test]
fn hello_world_reaches_the_lcd_wait_without_bypassing_the_bus() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("roms/hello-world/hello-world.gb");
    let mut gb = GameBoy::new(load_cartridge_file(path).unwrap());
    // JP EntryPoint; LD A,0; LD (NR52),A; LD A,(LY). No simulated VBlank.
    for cycles in [4, 2, 4] {
        assert_eq!(gb.step().unwrap().m_cycles, cycles);
    }
    assert_eq!((gb.cpu().pc, gb.m_cycles()), (0x0155, 10));
    assert_eq!(gb.step().unwrap().m_cycles, 4);
    assert_eq!(gb.cpu().a, gb.bus().read8(0xFF44));
}
