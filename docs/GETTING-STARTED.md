# GameGirl: getting started

[Documentation](README.md) · [Play guide](PLAY.md) · [日本語](ja/GETTING-STARTED.md)

GameGirl is a Game Boy (DMG) and Game Boy Color (CGB) emulator written in Rust.

## Inspect a bundled ROM

Install [stable Rust and Cargo](https://www.rust-lang.org/tools/install). If you already have a checkout, run the Cargo commands from its root.

```sh
git clone https://github.com/smirror/GameGirl.git
cd GameGirl
cargo run -- roms/hello-world/hello-world.gb
```

Look for `Loaded ROM: 32768 bytes` and `Header:`. A path alone inspects the header without running the game. You don't need an assembler, a display or SDL2 for this step.

## Play

Install SDL2 development files: `sdl2` and `pkg-config` via Homebrew on macOS, or `libsdl2-dev` on Debian/Ubuntu.

```sh
cargo run --release --features window -- --gui ./roms
```

Use ↑/↓ and Enter to open `hello-world/hello-world.gb` for the [example screen](images/hello-world.png), or `joypad/joypad.gb` for the [button display](images/joypad.png). Both are silent. To play your own games, point the browser at a writable folder of ROMs you have permission to use.

- Arrows: D-pad. Z/X: A/B. Backspace/Enter: Select/Start.
- F1: browse. F5/F8: save/load one state per ROM. Esc: cancel browsing or quit.
- For sound, add `--audio` after `--gui`. To skip the browser, use `--window` instead of `--gui` and pass a ROM file, not a directory.
- For [two-player local link play](PLAY.md#local-link), press F2 in the initial browser, then select the left and right ROMs. You can also try the two included diagnostic programs.

**Restoring a state can roll back in-game saves.** See [controls and saves](CONFIGURATION.md) before loading an older state.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| `Window support is disabled` | Pass `--features window` before Cargo's `--` separator and `--gui` or `--window` after it. |
| SDL2 link error | Check the development files. On macOS try `pkg-config --modversion sdl2`. |
| `could not read ROM` or `ROM is too short` | Check the working directory, permissions and file integrity. Use an uncompressed ROM. |
| `unsupported cartridge type` | Check the [header and board codes](CONFIGURATION.md#rom-support). |
| `State error` | Check stderr. Preserve the [existing saves and temporary files](CONFIGURATION.md#save-files) before investigating. |

## Developer guides

[Development and CI](DEVELOPMENT.md) · [Tests and compatibility](TESTING.md) · [Architecture and limitations](ARCHITECTURE.md) · [Contributing](../CONTRIBUTING.md)
