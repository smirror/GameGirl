# Tests and compatibility

[Documentation](README.md) · [Getting started](GETTING-STARTED.md) · [Development and CI](DEVELOPMENT.md) · [日本語](ja/TESTING.md)

`cargo test --locked` runs the headless suite. `cargo test --locked --all-features` adds SDL2 tests. Neither requires personal ROMs or physical devices. A successful header check is not a passing test ROM, and a passing ROM is not a live desktop check.

## Serial diagnostics

```sh
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo run -- --test-rom roms/serial/timer_irq.gb 6000
cargo test --test serial_rom
```

The [runner](../src/rom_test.rs) reconstructs bits on the outgoing line. Only `PASS\n` as the first five completed bytes succeeds. `FAIL\n`, unexpected signals, unsupported opcodes and timeouts report PC and elapsed CPU M-cycles. The budget is checked after each `step()`; a late pass fails. [Link tests](../tests/link.rs) cover mixed CPU speeds and serial edges during long CGB DMA transfers.

The tests compare every byte of `pass.gb` with its generator's output. `timer_irq.gb` waits in HALT for a timer interrupt and checks a WRAM marker after RETI. Stopping the timer causes a timeout; changing only the marker produces `FAIL\n`. **Do not use `--test-rom` to grade blargg or mooneye.**

## Focused checks

The [one-off CPU comparison](#independent-cpu-comparison) used a flat memory bus, not hardware. It is separate from these regression tests.

| Command | What counts as evidence |
| --- | --- |
| `cargo test --release blargg` | Full serial transcripts of `cpu_instrs` (11 subtests) and `instr_timing`. |
| `cargo test --test cpu_dmg --test lcd_rom` | STOP and wake, DMG boot registers, DIV phase, interrupt cancellation, timer, bus timing, DMA, bank switching and LCD. |
| `cargo test --test lcd_rom mooneye_ppu` | All 12 PPU ROMs, including LCD restart reads and writes, LYC, STAT edges, SCX, sprites and OAM. |
| `cargo test --lib ppu::` | PPU timing at dot boundaries. |
| `cargo test --lib ppu::oam::` and `cargo test --lib apu::` | OAM row corruption rules and model differences in power, wave RAM and retriggering. See the [32 ROM checks](#blargg-oam-corruption-and-sound). |
| `cargo test --test joypad_rom` | The [input ROM](../roms/joypad/joypad.asm) inverts only the expected 8×8 keycaps and restores the frame on release. Right and A share one input line. |
| `cargo test --test cgb` | Model selection, banks, colors, priority, GDMA, HDMA, KEY1 and double-speed timer, video and audio timing. |
| `cargo test --test save` | Cross-process battery saves on eight board types, RTC, stale writers, corruption and ROM mismatches. |
| `cargo test --test states` | Matching execution after resuming mid-DMA or mid-transfer. Rejected corrupt, wrong-ROM or unsupported-version states leave the machine unchanged. |
| `cargo test --all-features --test cli` | CLI errors, restarting with edited controls, snapshots, battery saves and preservation of existing files with dummy SDL audio/video. |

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

Timeouts never count as passes. The sound ROMs check CPU-visible behavior, not analog output. For a separate playback test, see the [CoreAudio check](#coreaudio-check).

To reproduce the **expected failure** without collection:

```sh
GAME_GIRL_BLARGG_RAW=1 cargo test --locked --release --lib gameboy::oam_bug::timing_effect -- --exact --nocapture
```

The same harness on the baseline reproduces the original ten failures. With the fixes, `cargo test --locked` passed 223 tests and `cargo test --locked --all-features` passed 256, none ignored. `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` also passed. These are emulator ROM results, not physical hardware measurements or proof of complete PPU or analog audio accuracy.

## Independent CPU comparison

A one-off comparison ran [src/cpu.rs](../src/cpu.rs) against [SingleStepTests/sm83 v1](https://github.com/SingleStepTests/sm83/tree/f9c30210245dd691661db39f5ace022c465ecc2f/v1) on a flat 64 KiB bus. It covered 1,000 cases each for 242 base and 256 CB-prefixed instructions, excluding HALT, STOP and invalid opcodes. PC, SP, AF, BC, DE, HL, the specified memory locations and each M-cycle's read, write or idle action matched.

The reference data came from another emulator, not hardware. This comparison did not check IME, IE or peripherals. The regular suite does not use the external data.

## Frame and window checks

`cargo test --test lcd_rom hello_world` checks both VRAM transfers (1,120 tile bytes and 576 map bytes), the white LCD restart frame and all 23,040 pixels of the next background against an [independent PGM](../tests/fixtures/hello-world.pgm) (P5, 160×144, maximum 255). Decode the [assembly tiles](../roms/hello-world/hello-world.asm#L64-L158) MSB first, with the second byte supplying the high bit. BGP=`E4` maps colors 0–3 to 255, 170, 85, 0. Take the left 20 tiles of each 32-tile map row for 18 rows.

`cargo test --features window window` compares the 640×576 software surface against the scaled image and checks CLI exit with dummy video. This does not test monitor output, physical keyboards, OS event delivery or focus changes.

## Local link

```sh
cargo test --test link
cargo test --all-features --test link_window --test linked_save --test device_roms
cargo test --features window --test link_window --test linked_save
cargo test --test device_roms link_roms
```

[Link tests](../tests/link.rs) check eight-bit exchange with either the normal-speed or double-speed machine supplying the clock, IF.3 interrupts, disconnected input, transfers during long GDMA, mid-transfer restore and printer replies.

[Window tests](../tests/link_window.rs) check argument handling and paired resume with dummy SDL video. Synthetic DMG and CGB ROMs exchange `0xA5` and `0x3C`; each battery save retains the peer's byte. Opening the same ROM twice keeps the saves separate across restarts. [Paired save tests](../tests/linked_save.rs) restore after only one side has processed the final bit and compare execution from the next step. They reject swapped, corrupt or time-mismatched slots without overwriting them.

The [demo test](../tests/device_roms.rs) checks that each screen responds only to the peer's A button and recovers after reconnection. See the [link demo](CONFIGURATION.md#link-demo) to try it. These checks do not establish retail game battle or trade compatibility or verify two physical controllers.

Synthetic ROMs reproduced two regressions:

| Scenario | Before (`4eba09c`) | After |
| --- | --- | --- |
| Double-speed CGB and DMG exchange a byte, then loop for a total of 30,000 `step_linked` calls | Base clocks differed by 21,979 M-cycles. | Difference of 1 M-cycle; zero with both machines at normal speed or both at double speed. |
| Start 128-block GDMA immediately after starting each byte of `PASS\n` | Only 5 of 40 bits observed; timed out. | All 40 bits observed; passed in 5,255 M-cycles. The one-block control took 5,122 M-cycles. |

## Games and resume

The [game check](../examples/verify_games.rs) is separate from the regression suite. Check your local copies against the [game versions and hashes](#game-versions-and-hashes) below. Neither MIT-licensed ROM is bundled.

### Game versions and hashes

| Game | ROM SHA-256 | Pixels changed by Right | Pixels differing between A and idle |
| --- | --- | ---: | ---: |
| [Patrick’s Pocket Challenge v1.1](https://github.com/tobiasvl/pocket-patrick/releases/tag/v1.1) (DMG) | `12311025217904b6a69068062519595e487945199e6260e0aa29328e80cc5655` | 135 | 283 |
| [GB Tic-Tac-Toe d20409c](https://github.com/colortelevision/gb-tictactoe/tree/d20409c58e4fa4a25ce5f07dbfd51de64d864c3c) (CGB) | `252009cb20347028974fa64a1796946141a1d8f4600ea110185ece238555ae45` | 56 | 174 |

The CGB build used only assembler syntax changes for RGBDS 1.0.5.

```sh
cargo run --release --example verify_games -- path/to/Patrick.gb path/to/TicTacToe.gb
```

**Core:** After 300 frame periods, the check selects two-player mode with Down on CGB. Both games follow Start → Right → save → A. The DMG board showed four distinct puzzle tiles outside the start row; the CGB board contained non-gray pixels. After loading the snapshot in another process, holding A for three periods and releasing it for 70 produced the same machine state (87,705 bytes on DMG, 204,578 on CGB) and all 23,040 pixels as uninterrupted execution.

**Mac window:** In `--gui`, the browser recovered from a too-short ROM, opened the DMG game and allowed cancellation of the game list. After switching to CGB and saving, the tester reopened DMG, relaunched CGB, restored the board and exited with Esc. The saved and restored CGB screens matched pixel for pixel. DMG gameplay beyond launch was checked in the core, not visually.

## Peripherals

```sh
cargo test --locked --release --all-features --test device_roms --test link --test cartridge_devices
cargo test --locked --release --all-features --bin game_girl window::
```

[Link tests](../tests/link.rs) check printer initialization, packet decompression, palettes and recovery after malformed packets. The [diagnostic ROMs](../tests/device_roms.rs) check camera conversion, motor state and the transferred card. On Unix, [host tests](../tests/device_roms/host.rs) restrict `PATH` to a temporary directory of mock commands and use dummy SDL video and saved machine state for pixel comparisons.

| Device | Simulated operation and result |
| --- | --- |
| Controller | SDL events simulate presses, releases, disconnects and reconnects. All five pairs of rumble `(0x6000, 200 ms)` and stop `(0, 0)` commands matched. A inverted the diagnostic display; releasing it restored the image. |
| Camera (macOS only) | After a short frame caused a failure, the restarted program received a synthetic 128×112 image from mock `ffmpeg`. The cartridge converted it to four shades. All 23,040 LCD pixels matched, including the margins. |
| Printer | After mock `lp` rejected a job, the test restarted the program and checked the destination and copy count. All 10,240 pixels of the one-page PDF matched the ROM's 160×64 card. |

Physical rumble, capture and paper output are **unverified**. See [opt-in diagnostics](CONFIGURATION.md#physical-device-diagnostics).

## CoreAudio check

On macOS, dummy video and real CoreAudio playback (48 kHz stereo) let a short pulse play through the queue. The queue drained and the program exited normally. Over six frame periods the core produced 4,821 stereo frames with identical channels and a peak of 64/32768. This did not measure speaker volume or sound quality.

`pulse.gb` is not bundled. Start with a zero-filled 32 KiB ROM. At offset `$0100`, encode each hexadecimal pair `(register low byte, value)` below as `3E value E0 low`, then append `18 FE` to loop forever.

```text
(26,00) (26,80) (24,00) (25,22) (16,80) (17,10) (18,E0) (19,86)
```

**Turn down the volume before running:**

```sh
SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software SDL_AUDIODRIVER=coreaudio cargo run --release --features window -- --window --audio pulse.gb 6
```
