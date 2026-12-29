//! Reproduce the interactive DMG/CGB compatibility checks with local copies
//! of Patrick's Pocket Challenge and GB Tic-Tac-Toe. No ROMs or saves written.
use game_girl::cartridge::load_cartridge_file;
use game_girl::{Button, GameBoy, FRAME_M_CYCLES};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn run(gb: &mut GameBoy, key: Option<Button>, periods: u64) {
    if let Some(key) = key {
        gb.set_button(key, true);
    }
    let end = gb.base_m_cycles() + periods * FRAME_M_CYCLES;
    while gb.base_m_cycles() < end {
        gb.step().unwrap();
    }
    if let Some(key) = key {
        gb.set_button(key, false);
    }
}

fn pixels(gb: &GameBoy) -> Vec<u16> {
    match gb.color_frame() {
        Some(frame) => frame.as_flattened().to_vec(),
        None => gb
            .frame()
            .as_flattened()
            .iter()
            .copied()
            .map(u16::from)
            .collect(),
    }
}

fn finish(gb: &mut GameBoy, press: bool) {
    run(gb, press.then_some(Button::A), 3);
    run(gb, None, 70);
}

fn check(path: &Path) {
    let machine = || GameBoy::new(load_cartridge_file(path).unwrap());
    let mut gb = machine();
    let color = gb.color_frame().is_some();
    run(&mut gb, None, 300);
    run(&mut gb, color.then_some(Button::Down), 2);
    run(&mut gb, None, 12);
    let title = pixels(&gb);
    run(&mut gb, Some(Button::Start), 4);
    run(&mut gb, None, 120);
    let board = pixels(&gb);
    assert!(board != title, "no title transition");
    if color {
        assert!(board
            .iter()
            .any(|&c| (c & 31) != ((c >> 5) & 31) || (c & 31) != ((c >> 10) & 31)));
    } else {
        // A stuck all-zero random seed used to generate 28 identical tiles.
        let tile = |x: usize, y: usize| {
            (y..y + 16)
                .flat_map(|r| board[r * 160 + x..r * 160 + x + 16].iter().copied())
                .collect::<Vec<_>>()
        };
        let mut tiles = std::collections::HashSet::new();
        for y in [48, 64, 80] {
            for x in (24..136).step_by(16) {
                tiles.insert(tile(x, y));
            }
        }
        println!(
            "DMG: {} distinct puzzle tiles outside the start row",
            tiles.len()
        );
        assert!(tiles.len() > 1, "degenerate board");
    }
    run(&mut gb, Some(Button::Right), 3);
    run(&mut gb, None, 15);
    let moved = pixels(&gb);
    let changed = board.iter().zip(&moved).filter(|(a, b)| a != b).count();
    assert!(changed > 0, "cursor did not move");
    let snapshot = gb.save_state().unwrap();
    let mut idle = machine();
    idle.load_state(&snapshot).unwrap();
    finish(&mut idle, false);
    finish(&mut gb, true);
    let after = pixels(&gb);
    let change_on_press = after
        .iter()
        .zip(pixels(&idle))
        .filter(|(a, b)| **a != *b)
        .count();
    assert!(
        change_on_press > 0,
        "action did not change board vs idle control"
    );
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--continue")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&snapshot).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let state = gb.save_state().unwrap();
    assert!(result.stdout == state, "resumed machine diverged");
    let mut restored = machine();
    restored.load_state(&result.stdout).unwrap();
    assert!(pixels(&restored) == after, "resumed frame diverged");
    println!("{}: title -> board, cursor delta {changed}, action vs idle {change_on_press} pixels; 529 periods, separate process identical {} bytes and 23040 pixels",if color {"CGB"} else {"DMG"},state.len());
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [mode, path] if mode == "--continue" => {
            let mut gb = GameBoy::new(load_cartridge_file(path).unwrap());
            let mut bytes = Vec::new();
            std::io::stdin()
                .take(game_girl::state::MAX_STATE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .unwrap();
            gb.load_state(&bytes).unwrap();
            finish(&mut gb, true);
            std::io::stdout()
                .write_all(&gb.save_state().unwrap())
                .unwrap();
        }
        [] => panic!("pass Patrick.gb and/or TicTacToe.gb"),
        paths => {
            for path in paths {
                check(Path::new(path));
            }
        }
    }
}
