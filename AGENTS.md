# AGENTS.md

GameGirl is a Game Boy (DMG) and Game Boy Color (CGB) emulator in Rust. Hardware rules and known test ROMs decide what is correct, not a demo that happens to run.

This file is an index. Open only the documents the task needs, and trust the code and docs over old plans.

## Read on demand

| Task | Start here |
| --- | --- |
| Module boundaries, timing, accuracy limits | `docs/ARCHITECTURE.md` |
| Local checks, CI, documentation rules | `docs/DEVELOPMENT.md` |
| Test ROMs and what counts as evidence | `docs/TESTING.md` |
| Commands, cartridge types, save files | `docs/CONFIGURATION.md` |
| Hardware reference | `docs/gameboy_architecture_summary.md`, `docs/dmg_core_design.md` |
| Roadmap and current state | `.planning/ROADMAP.md`, `.planning/STATE.md` |

## Invariants

- Keep emulated behavior in the library (`src/lib.rs`), argument handling in `src/main.rs`, and pacing, windows and devices in the SDL frontend (`src/window.rs`). The library does not print or read the host clock for pacing.
- CPU accesses and waits already advance the shared clock. Never apply the same elapsed time again in a device or the frontend.
- ROMs, saves and snapshots are untrusted input. Check bounds, return `Result`, and leave the running machine unchanged when loading fails.
- The default build uses only the standard library. SDL2 stays behind the `window` feature.
- Do not commit private ROMs or saves.

## Verify

- For a bug fix, first reproduce it with a small case. Cite the hardware reference or test ROM behind the expected result.
- Run the nearest focused test, then the local checks in `docs/DEVELOPMENT.md`.
- A successful header check is not a passing ROM, and a passing ROM is not a live desktop check. Say which one you ran.
- Update the English guide in `docs/` and its counterpart in `docs/ja/` together.
