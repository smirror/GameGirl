# GameGirl

![GameGirl logo](docs/images/gamegirl.png)

GameGirl is a Game Boy (DMG) and Game Boy Color (CGB) emulator written in Rust. Play a game, connect two emulated systems on one computer, or run diagnostics without a display.

[日本語](docs/ja/README.md) · [Documentation](docs/README.md) · [Development and CI](docs/DEVELOPMENT.md)

## Play a game

[Install Rust and SDL2](docs/GETTING-STARTED.md), then run this from the repository root:

```sh
cargo run --release --features window -- --gui ./roms
```

Use ↑/↓ and Enter to open `hello-world/hello-world.gb`. To check your controls, open `joypad/joypad.gb` instead. To play your own games, replace `./roms` with a directory of ROMs you have permission to use.

![The bundled Hello World ROM running in GameGirl](docs/images/hello-world.png)

Use the arrow keys for the D-pad, Z/X for A/B, and Backspace/Enter for Select/Start. F1 opens the ROM browser. Esc cancels browsing or quits the game. See the [play guide](docs/PLAY.md#controls) for gamepad controls and custom bindings.

## Connect two systems

Press F2 in the initial ROM browser or start directly in link mode:

```sh
cargo run --release --features window -- --link ./roms
```

Choose a ROM for P1 (left), then P2 (right). The virtual cable starts connected. F2 toggles the connection during play. F5 and F8 save and restore both systems together, separately from single-player saves. Try the [two-player link demo](docs/PLAY.md#link-demo) to see each screen react to the other player's input.

## Sound and saves

- For sound, add `--audio` after `--gui`, `--window` or `--link`. The Hello World and joypad examples are silent.
- **F5 saves a snapshot. F8 restores it.** Each solo ROM has one slot (`.ggstate`); each linked pair shares one slot (`.gglink`).
- Battery-backed games also use a separate `.ggsav` file. Restoring an old snapshot and then quitting can roll back your in-game save. See [save files](docs/CONFIGURATION.md#save-files) before restoring.

## Run without a display

These commands need Rust and Cargo, but not SDL2. A ROM path alone prints its header without executing the game.

```sh
cargo run -- roms/hello-world/hello-world.gb
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo test --locked
```

`--test-rom` expects the first five serial bytes to be `PASS\n`. Use the [dedicated tests](docs/TESTING.md) for blargg and mooneye ROMs.

[CLI and supported cartridges](docs/CONFIGURATION.md) · [Games and resume](docs/TESTING.md#games-and-resume) · [Architecture and limitations](docs/ARCHITECTURE.md) · [Roadmap](.planning/ROADMAP.md)
