<!-- generated-by: gsd-doc-writer -->
# Testing

Cargo tests cover fixed and banked cartridges, Bus routing, instruction timing, serial transfers and the CLI.

## Test Framework And Setup

- Test framework: Cargo's built-in Rust test harness.
- Unit tests live alongside the implementation in `src/`.
- Integration tests live in `tests/cli.rs`, `tests/serial_rom.rs` and `tests/lcd_rom.rs`.
- No third-party test framework is configured in `Cargo.toml`.
- No global test setup file is required.

## Serial diagnostics

Run `cargo run -- --test-rom roms/serial/pass.gb 6000` to execute the [post-boot fixture](../src/rom_test.rs). Only a complete five-byte `PASS\n` on the serial output succeeds. The optional limit defaults to 1,000,000 M-cycles, checked at instruction boundaries. Late output, `FAIL\n`, unexpected signals and unsupported opcodes fail with a PC and cycle count. This protocol is not a blargg or mooneye result detector.

`cargo run -- --test-rom roms/serial/timer_irq.gb 6000` waits in HALT and checks a marker written by the timer interrupt handler after RETI. The controls in `src/rom_test.rs` stop the timer (timeout) or change only the marker (FAIL).

## Headless LCD and CPU checks

`cargo test --test lcd_rom` checks both complete VRAM transfers in Hello World and compares every background pixel after the blank restart frame. For each selected mooneye ROM it finds `quit@serial_dump` in the corresponding `.sym`, executes `LD B,B`, and verifies BC, DE and HL. A deliberately changed input to `bits/reg_f` must produce the failure signature. Host-side budgets are measured in M-cycles, not wall time. The [independent instruction comparison](ja/TESTING.md) used a flat memory bus, not hardware.

The 75 mooneye ROMs include `bits/reg_f`, 13 timer cases, 13 CPU/interrupt cases, 6 OAM DMA cases, 14 instruction bus timing cases and 28 mapper tests. The instruction timing tests use the point at which DMA releases OAM to distinguish neighboring CPU cycles. The mapper tests have a separate 7,000,000 M-cycle limit for register sweeps.

`cargo test --release blargg` compares the full serial transcript of the combined `cpu_instrs` (11 subtests) and `instr_timing` MBC1 ROMs. This is separate from the CLI's five-byte diagnostic protocol.

## Frame and window checks

The [reference image](../tests/fixtures/hello-world.pgm) was assembled independently from the `Tiles` and `Tilemap` data in [hello-world.asm](../roms/hello-world/hello-world.asm#L64-L158), not from a GameGirl frame. Decode each tile's eight pairs of bytes MSB first (second byte supplies the high bit). With BGP=`E4`, map colors 0–3 to gray values 255, 170, 85, 0. Join the first 20 tiles of each 32-tile map row for 18 rows. The result is a binary P5 image, 160×144, max value 255.

```sh
cargo test --test lcd_rom hello_world
cargo test --features window window
```

Only the second command needs SDL2. It checks all 640×576 RGB pixels using a software surface and runs the CLI for five periods using SDL's dummy driver. It does not need a desktop. For a visible window, see [configuration](CONFIGURATION.md).

## Joypad ROM

`cargo test --test joypad_rom` executes the bundled [ROM-only program](../roms/joypad/joypad.asm). Its Joypad ISR increments C001; its VBlank ISR reads both P1 rows into C000 and updates the OAM palette bits. Tests check the Window separator, all eight 8×8 keycaps and the complete frame after each press and release. Right and A share one line: both can be held while generating only one falling edge. The ROM starts after boot and is not a serial pass/fail test.

`cargo test --features window keyboard_events` injects SDL events, including repeat and focus loss, into the same frontend handler without a desktop. This does not test physical keys or OS focus delivery.

## DMG compatibility and peripherals

- `cargo test --test lcd_rom` runs the mooneye result checks, including eight PPU cases, DMG ABC boot registers, divider phase and interrupt cancellation. `cargo test --test cpu_dmg` checks STOP and button wake. `cargo test --release blargg` checks both CPU suites.
- `cargo test --test save` starts fresh processes for eight battery board codes and checks offline time, corruption and stale writers. `cargo test --features window --test cli window_audio` runs the real CLI twice with dummy SDL drivers and checks the saved counter, error handling and raw save preservation.
- `cargo test --test cartridge_devices` exercises MBC3 day carry, MBC5 motor state and a fixed camera frame. [Link diagnostics](../tests/link.rs) exercise two actual cores: `cargo test --test link` checks disconnected input, both directions and completion interrupts, and printer INIT (`81 00`) including recovery from a checksum error.
- `cargo test --lib apu::` checks channel logic, stereo mixing and silence. `cargo test --release --test dmg_sound -- --nocapture` requires all 12 singles to present the `DE B0 61` signature, transition from running (`80`) to success (`00`) and report `Passed` in RAM.

These checks do not require physical output. The separate [CoreAudio check and pulse fixture recipe](ja/TESTING.md#実デバイスの出力確認) used dummy video, a real 48 kHz stereo audio queue and six periods of a quiet synthetic pulse. Queue drain and normal exit verify playback submission, not acoustic quality.

## Running Tests

Run everything:

```bash
cargo test
```

Run cartridge-focused tests:

```bash
cargo test cartridge
```

Run Bus-focused tests:

```bash
cargo test bus
```

Run only the CLI integration test target:

```bash
cargo test --test cli
```

Run formatting and lint checks used during local verification:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
```

## Writing New Tests

- Put pure module tests inside the same source file under `#[cfg(test)] mod tests`.
- Put compiled binary behavior tests under `tests/`.
- Use descriptive snake_case test names such as `rejects_rom_shorter_than_header` or `reports_missing_rom_file`.
- Keep emulator fixtures small where possible. `tests/cli.rs` creates temporary ROM bytes in the test instead of depending on a large external fixture.
- Use checked-in ROM suites under `roms/` only when the emulator behavior being tested is implemented enough to make the result meaningful.

Current examples:

| Area | File | Coverage |
|------|------|----------|
| Cartridge validation and metadata | `src/cartridge.rs` | Header length, title parsing, ROM/RAM size codes, unsupported type codes, ROM-only reads/writes. |
| Bus routing | `src/bus.rs` | ROM delegation, WRAM/Echo RAM mirroring, OAM, I/O, HRAM, IE, unusable range, unmapped range behavior. |
| CLI behavior | `tests/cli.rs` | Valid ROM load, `.GBC` extension handling, missing argument, invalid suffix, missing file, too-short ROM. |

## Coverage Requirements

No coverage threshold is configured. There is no `tarpaulin`, `llvm-cov`, `grcov`, or coverage configuration file in the repository.

## CI Integration

| Workflow | Trigger | Test-related behavior |
|----------|---------|-----------------------|
| `.github/workflows/rust.yml` | Push or pull request to `main` when Rust source files under `src/` change | Runs `cargo fmt --all`, `cargo clippy`, and `cargo test --verbose`. |
| `.github/workflows/rust-clippy.yml` | Push, pull request, and a monthly schedule | Installs the stable Rust toolchain with clippy and uploads SARIF results. |
| `.github/workflows/dependency-review.yml` | Pull request to `main` | Runs `actions/dependency-review-action@v4`. |

CI also invokes the normal CLI on every `.gb` and `.gbc` in the repository. Successful loading does not imply successful execution. Only the named fixtures in the test sources are execution regressions.
