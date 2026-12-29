# Command line and saves

[Getting started](GETTING-STARTED.md) · [日本語](ja/CONFIGURATION.md)

## Modes

Pass [GameGirl arguments](../src/main.rs) after Cargo's `--`. The default build needs neither SDL2 nor application settings.

```sh
cargo run -- roms/hello-world/hello-world.gb
cargo run -- --test-rom roms/serial/pass.gb 6000
cargo run --release --features window -- --gui ./roms
cargo run --release --features window -- --window roms/joypad/joypad.gb 180
```

| Arguments | Action |
| --- | --- |
| `ROM` | Inspect the header without executing the ROM. |
| `--test-rom ROM [max-m-cycles]` | Run a [serial diagnostic](TESTING.md#serial-diagnostics). Default: 1,000,000 CPU M-cycles. |
| `--gui [options] [directory]` | Browse from the given directory or the current one. |
| `--window [options] ROM [max-frames]` | Play until exit or for the given number of frame periods. |

Limits must be positive integers. A frame period is 17,556 base M-cycles (35,112 CPU M-cycles at double speed), even with the LCD off. Reaching the frame limit does not indicate a passing ROM.

## Window options

Put options after `--gui` or `--window` and before the path.

- `--audio`: play 48 kHz stereo on the default device. Sound registers work without playback.
- `--controls FILE`: load a key map or create a template if absent. Edit and restart with the same option.
- `--window` only: `--resume` loads a state at launch; `--save-state` writes one on normal exit. They can be combined.
- `--window` only: select **one** of `--camera NAME` and `--printer QUEUE` for [device diagnostics](#physical-device-diagnostics). Both disable state loading, including F8.

## Controls

In the browser, use ↑/↓ or Page Up/Down, Enter/→ to open, and Backspace/← for the parent directory. You can also click or drop a file. If a name contains `?`, check the window title. After a load error, select another ROM or cancel.

| During play | Keyboard | Controller |
| --- | --- | --- |
| Directions | Arrows | D-pad |
| A / B | Z / X | A / B |
| Select / Start | Backspace / Enter | Back / Start |

F1 (Ctrl/Cmd+O) pauses play and opens the browser in `--gui`. F5 (Ctrl/Cmd+S) saves a state and F8 (Ctrl/Cmd+L) restores it in either mode. Esc cancels browsing if a game is active, otherwise it exits the browser or the game. Losing focus releases buttons and stops rumble.

The controls file needs all eight assignments: `button = SDL key name, SDL controller button`, e.g. `A = Space, y`. Use each key and each controller button once. Escape, F1, F5 and F8 are reserved. Invalid or oversized files (over 16 KiB) fall back to defaults without rewriting the file. I/O errors stop startup.

## ROM support

- Use `.gb` or `.gbc` (case-insensitive). The header byte at `0x0143`, not the extension, selects CGB (`0x80` or `0xC0`) or DMG (other values).
- [Header parsing](../src/cartridge.rs) requires at least 336 bytes, ROM size codes `0x00`–`0x08` and RAM size codes `0x00`–`0x05`.
- Board codes (hex): ROM-only `00`, MBC1 `01`–`03`, MBC2 `05`–`06`, MBC3 `0F`–`13`, MBC5 `19`–`1E`, Camera `FC`. An unsupported board still fails after printing an otherwise readable header. Loading does not imply compatibility.

## Save files

Both desktop modes use the ROM directory. Inspection and `--test-rom` do not load or save progress.

| For `game.gb` | Contents | Written when |
| --- | --- | --- |
| `game.gb.ggsav` | Battery RAM and clock, separate from raw `.sav` files | Normal exit or switch to another ROM |
| `game.gb.ggstate` | One machine snapshot including cartridge RAM and clock, not the external peer or host devices (`GGSTATE` v1, up to 512 KiB) | Save shortcut or `--save-state` |

Reopen the same ROM and press F8 to resume. **An older state can roll back the battery save on exit or switch.** Back up important progress first. Avoid running two sessions with the same files. Check stderr on `State error`; preserve corrupt, mismatched or newer files and any interrupted `.ggsav.tmp` or `.ggstate.tmp` for recovery. Checksums detect accidental corruption only.

## Physical device diagnostics

The [automated tests](TESTING.md#peripherals) simulate the devices. Physical rumble, photography and paper output are **unverified**. To create [diagnostic ROMs](../examples/device_roms.rs), run `cargo run --example device_roms -- ./local-diagnostics` in a checkout with a fresh, private output directory. Launch `rumble.gb` with `--window` to check that A inverts the image and activates a supported motor until release, loss of focus or disconnection.

**Confirm the exact target and permission before capture or printing.** `--gui` does neither. Use the following `--window` arguments only for the intended diagnostic:

- `--camera "Camera name" ./local-diagnostics/camera.gb`: use the unique device name, starting with a letter, not an index or screen. FFmpeg/AVFoundation on macOS captures one silent frame. Aim only at a black-and-white test card and check the central 128×112 image. Keep the folder out of sync services; RAM and snapshots can retain the image.
- `--printer QueueName ./local-diagnostics/printer.gb`: `lp` submits one copy of a one-page PDF to the named CUPS queue. Check the 160×64 image and white-to-black strip on paper. A job ID only confirms submission; check the queue before retrying.
