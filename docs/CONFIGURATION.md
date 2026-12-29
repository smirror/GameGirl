<!-- generated-by: gsd-doc-writer -->
# Configuration

GameGirl currently has almost no runtime configuration. The emulator foundation is configured by Cargo metadata, repository tooling files, GitHub Actions workflow files, and the ROM path passed to the CLI.

## Environment Variables

No application environment variables are read by `src/main.rs`, `src/cartridge.rs`, or `src/bus.rs`.

| Variable | Required | Default | Description |
|----------|----------|---------|-------------|
| None | No | None | The current Rust code does not reference environment variables. |

## Config File Format

| File | Format | Purpose |
|------|--------|---------|
| `Cargo.toml` | TOML | Defines the Rust package name, version, edition, license metadata, repository, readme, keywords, and dependencies. |
| `Cargo.lock` | TOML-like Cargo lockfile | Pins the resolved dependencies, including the optional SDL2 frontend. |
| `.editorconfig` | EditorConfig | Sets UTF-8, LF endings, final newlines, four-space indentation by default, two-space YAML indentation, and Markdown trailing-space behavior. |
| `renovate.json` | JSON | Configures Renovate. |
| `.github/labeler.yml` | YAML | Maps changed files to repository labels. |
| `.github/dependabot.yml` | YAML | Configures weekly GitHub Actions and Go module dependency update checks. |
| `.github/auto_assign.yml` | YAML | Configures pull-request auto-assignment behavior. |
| `.github/workflows/rust.yml` | YAML | Runs formatting, clippy, and tests for Rust source changes on `main`. |
| `.github/workflows/rust-clippy.yml` | YAML | Runs a scheduled and PR/push clippy SARIF analysis workflow. |
| `.github/workflows/dependency-review.yml` | YAML | Runs dependency review on pull requests. |

`Cargo.toml` is the main project configuration file:

```toml
[package]
name = "game_girl"
version = "0.1.0"
edition = "2021"
license = "MIT"
description = "A GameBoy emulator written in Rust"

[features]
window = ["dep:sdl2"]

[dependencies]
sdl2 = { version = "0.38", optional = true, default-features = false }
```

## Desktop window

Only the `window` feature links SDL2. Install SDL2 development files first (Homebrew `sdl2` and `pkg-config` on macOS, `libsdl2-dev` on Debian/Ubuntu). On macOS Cargo uses pkg-config to locate the library.

```sh
cargo run --release --features window -- --window roms/hello-world/hello-world.gb
```

Try `roms/joypad/joypad.gb` instead of Hello World for a button display. Arrows control the D-pad, Z/X are A/B, Backspace is Select, and Enter is Start. Losing focus releases all buttons.

Escape or closing the window exits. An optional positive `[max-frames]` after the path bounds the run by frame periods (17,556 M-cycles each), even if the LCD is off. This is not a ROM pass/fail detector.

`--window --audio <rom.gb> [max-frames]` opens the default SDL audio device at 48 kHz stereo. Without `--audio` no audio output device is required. The emulated sound registers work in both modes.

Only window mode loads and saves battery-backed cartridges. A successful exit commits `<rom-path>.ggsav` next to the ROM. This is a versioned GameGirl file, not raw `.sav`. Missing saves start fresh. Corrupt, mismatched or concurrently modified files are not silently replaced. Keep the folder writable and preserve any `.ggsav.tmp` after an interrupted write for recovery.

## Required vs Optional Settings

Pass a ROM path to inspect its header, or `--test-rom <path> [max-m-cycles]` to [run a serial diagnostic](TESTING.md). The optional budget must be a positive integer and defaults to 1,000,000 M-cycles.

| Setting | Required | Validation | Failure behavior |
|---------|----------|------------|------------------|
| ROM path argument | Yes | Must be present as the first positional argument. | Prints `Usage: {program} <rom.gb|rom.gbc>` and exits with failure. |
| ROM path extension | Yes | Extension must be `.gb` or `.gbc`, case-insensitive. | Prints `File must be a .gb or .gbc file` and exits with failure. |
| ROM file readability | Yes | `std::fs::read` must successfully read the file. | Returns a `CartridgeError::Io` message. |
| ROM header length | Yes | ROM must be at least `MIN_CARTRIDGE_HEADER_LEN` bytes. | Returns a `CartridgeError::TooShort` message. |
| Cartridge type | Yes | `0x00` ROM-only, `0x01–03` MBC1, `0x05–06` MBC2, `0x0F–13` MBC3, `0x19–1E` MBC5, `0xFC` Camera. | Other type codes return `CartridgeError::UnsupportedCartridgeType`. |
| ROM size code | Yes | Codes `0x00` through `0x08` are supported. | Other codes return `CartridgeError::UnsupportedRomSize`. |
| RAM size code | Yes | Codes `0x00` through `0x05` are supported. | Other codes return `CartridgeError::UnsupportedRamSize`. |

## Defaults

| Area | Default | Location |
|------|---------|----------|
| Cargo edition | Rust 2021 | `Cargo.toml` |
| Runtime dependencies | Standard library by default; SDL2 with `--features window` | `Cargo.toml` |
| Bus WRAM | Zero-filled `[u8; 0x2000]` | `src/bus.rs` |
| Bus OAM | Zero-filled `[u8; 0xA0]` | `src/bus.rs` |
| Bus I/O registers | Zero-filled `[u8; 0x80]` | `src/bus.rs` |
| Bus HRAM | Zero-filled `[u8; 0x7F]` | `src/bus.rs` |
| Interrupt enable byte | `0` | `src/bus.rs` |
| Unusable and unmapped reads | `0xFF` | `src/bus.rs` |
| ROM-only writes | Ignored | `src/cartridge.rs` |

## Per-Environment Overrides

No development, staging, production, or test-specific application configuration files are present. The repository does not include `.env`, `.env.example`, `.env.development`, `.env.production`, Docker, or deployment-platform configuration files.

CI behavior is controlled separately by files under `.github/workflows/`.
