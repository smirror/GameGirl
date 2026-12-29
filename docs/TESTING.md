# Tests and compatibility

[Getting started](GETTING-STARTED.md) · [Development and CI](DEVELOPMENT.md) · [日本語](ja/TESTING.md)

`cargo test --locked` runs the headless suite. `cargo test --locked --all-features` adds SDL2 tests. Neither requires personal ROMs or physical devices. A successful header check is not a passing test ROM, and a passing ROM is not a live desktop check.

## Serial diagnostics

```sh
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo run -- --test-rom roms/serial/timer_irq.gb 6000
cargo test --test serial_rom
```

The [runner](../src/rom_test.rs) reconstructs bits on the outgoing line. Only `PASS\n` as the first five completed bytes succeeds. `FAIL\n`, unexpected signals, unsupported opcodes and timeouts report PC and elapsed CPU M-cycles. The budget is checked after each `step()`; a late pass fails. [Link tests](../tests/link.rs) cover mixed CPU speeds and serial edges during long CGB DMA transfers.

`timer_irq.gb` waits in HALT and checks a marker after RETI. Stopping the timer causes a timeout; changing only the marker produces `FAIL\n`. **Do not use `--test-rom` to grade blargg or mooneye.**

## Focused checks

| Command | What counts as evidence |
| --- | --- |
| `cargo test --release blargg` | Full serial transcripts of `cpu_instrs` (11 subtests) and `instr_timing`. |
| `cargo test --test cpu_dmg --test lcd_rom` | STOP and wake, DMG boot state, interrupt handling, timer, bus timing, DMA, bank switching and LCD. |
| `cargo test --test lcd_rom mooneye_ppu` | All 12 PPU ROMs, including LCD restart reads and writes, STAT edges, scroll, sprites and OAM. |
| `cargo test --test joypad_rom` | The [input ROM](../roms/joypad/joypad.asm) inverts only the expected 8×8 keycaps and restores the frame on release. Right and A share one input line. |
| `cargo test --test cgb` | Model selection, banks, colors, priority, VRAM DMA and double-speed clocks. |
| `cargo test --test save --test states` | Battery data on eight board types, RTC, stale writers, in-flight device state and rejection of corrupt or mismatched data. |
| `cargo test --all-features --test cli` | CLI errors, restarting with edited controls, snapshots, battery saves and dummy SDL audio/video. |

[mooneye checks](../tests/lcd_rom.rs) inspect BC, DE and HL after `LD B,B` at the ROM's `quit@serial_dump` symbol. `0305 080D 1522` passes; `4242 4242 4242` fails. A modified input to `bits/reg_f` is a negative control. Mapper sweeps have a separate 7,000,000 M-cycle budget.

### Blargg OAM corruption and sound

**31/32 individual ROMs pass unassisted; 32/32 pass under the automated criteria below.** The [RAM checks](../tests/common/blargg.rs) require signature `DE B0 61`, status `$80` → `$00` at `$A000` and a `Passed` line within 32,000,000 M-cycles per ROM.

| Suite | Model | Baseline `cb6c81f` | Current unassisted | Automated tests |
| --- | --- | --- | --- | --- |
| `oam_bug` | `GameBoy::new_dmg` despite the dual-mode `$80` header | 3/8 (failed 2, 4, 5, 7, 8) | 7/8 (failed 7) | 8/8 (output collection for 7 only) |
| `cgb_sound` | `GameBoy::new_cgb` | 7/12 (failed 08–12) | 12/12 | 12/12 |
| `dmg_sound` | `GameBoy::new_dmg` | 12/12 | 12/12 | 12/12 |

```sh
cargo test --locked --release --lib gameboy::oam_bug -- --nocapture
cargo test --locked --release --test dmg_sound --test cgb_sound -- --nocapture
```

The first command runs both [required tests for OAM #7](../tests/common/oam_bug.rs). Count #7 only if **both** pass the RAM checks above:

- `7-timing_effect.gb` alone uses a test-only collector. It drains 7,936 bytes of text and restores only the output cursor’s high byte at `$D884`, leaving the ROM, CRC, CPU registers and result status untouched.
- The separate `oam_bug.gb` control runs without host writes. It must report all eight labels (`01:ok` through `08:ok`). At #7’s CRC check, the test automatically compares the computed CRC from HRAM with the value decoded from the ROM’s `LD BC` and `LD DE` operands. No expected CRC is hardcoded.

The [individual timing test](../roms/blargg-gb-tests/oam_bug/source/7-timing_effect.s) produces 10,525 log bytes starting at `$A004`. Only 8,188 bytes fit before `$C000`. At 13,576,609 M-cycles, the [output routine](../roms/blargg-gb-tests/oam_bug/source/common/shell.s) writes the string terminator over the start of the code in WRAM. The first altered instruction fetched is `$2D` instead of `$F5` at `$C052` (13,699,990 M-cycles). The CPU never reaches the checksum comparison.

A read-only trace showed that both binaries load identical code at `$C000–$C171`, including the timing loop. The first 8,171 bytes requested by that loop match up to the overwrite. The combined build discards verbose output, finishes 116 iterations and computes `7D792E7C`, matching the ROM's CRC.

To reproduce the **expected failure** without collection:

```sh
GAME_GIRL_BLARGG_RAW=1 cargo test --locked --release --lib gameboy::oam_bug::timing_effect -- --exact --nocapture
```

The same harness on the baseline reproduces the original ten failures. With the fixes, `cargo test --locked` passed 223 tests and `cargo test --locked --all-features` passed 256, none ignored. `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` also passed. These are emulator ROM results, not physical hardware measurements or proof of complete PPU or analog audio accuracy.

## Frame and window checks

`cargo test --test lcd_rom hello_world` checks both VRAM transfers, the blank restart frame and every subsequent background pixel against an [independent PGM](../tests/fixtures/hello-world.pgm). Decode the [assembly tiles](../roms/hello-world/hello-world.asm#L64-L158) MSB first, with the second byte supplying the high bit. BGP=`E4` maps colors 0–3 to 255, 170, 85, 0. Take the left 20 tiles of each 32-tile map row for 18 rows.

`cargo test --features window window` compares the 640×576 software surface against the scaled image and checks CLI exit with dummy video. Injected SDL events are not physical keyboard or OS focus tests.

## Local link

```sh
cargo test --features window --test link_window --test linked_save
cargo test --test device_roms link_roms
```

[Window tests](../tests/link_window.rs) check argument handling, byte exchange, paired resume and separate batteries when both players use the same ROM. [Paired save tests](../tests/linked_save.rs) restore midway through the last serial edge and reject swapped, mismatched or corrupt slots without overwriting them.

The [demo test](../tests/device_roms.rs) checks that each screen responds only to the peer's A button and recovers after reconnection. See the [link demo](CONFIGURATION.md#link-demo) to try it. These checks do not establish retail game link compatibility or verify live devices.

## Games and resume

The [game check](../examples/verify_games.rs) is separate from the regression suite. It needs the two specific, unbundled MIT games listed with [versions and hashes](ja/TESTING.md#実ゲームと再開).

```sh
cargo run --release --example verify_games -- path/to/Patrick.gb path/to/TicTacToe.gb
```

Both games responded to Start, Right and A in the core. After loading a snapshot in another process, continued execution matched the uninterrupted machine state and all 23,040 pixels. On a real Mac window, the browser recovered from an invalid ROM, opened both games and restored the CGB board after switching games. DMG gameplay beyond launch was checked in the core, not visually.

## Peripherals

```sh
cargo test --locked --release --all-features --test device_roms --test link --test cartridge_devices
cargo test --locked --release --all-features --bin game_girl window::
```

[Link tests](../tests/link.rs) check byte exchange and interrupts, printer packets, decompression and recovery after errors. The [diagnostic ROMs](../tests/device_roms.rs) check camera conversion, motor state and the transferred card. [Host tests](../tests/device_roms/host.rs) use dummy SDL and a private command path on Unix. They retry after a short frame (macOS) or rejected job and compare the full LCD or one-page PDF with expected pixels. Mock pad tests check reconnects and motor start/stop signals.

Physical rumble, capture and paper output are **unverified**. See [opt-in diagnostics](CONFIGURATION.md#physical-device-diagnostics). The separate [CoreAudio check](ja/TESTING.md#実デバイスの出力確認) established that a real playback queue drained, not that the speakers sounded correct. The [one-off CPU comparison](ja/TESTING.md#命令単体の独立照合) used a flat memory bus, not hardware.
