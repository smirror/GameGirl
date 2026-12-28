use std::process::{Command, Output};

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
