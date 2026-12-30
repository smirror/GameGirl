# Implementing a Game Boy emulator

[Documentation](README.md) · [日本語](ja/hot_to_proceed.md)

The [development roadmap](../.planning/ROADMAP.md) tracks implementation order and completion criteria. This guide covers how to research hardware behavior and what to check when a test ROM fails to run.

## 1. What to read first

The [Game Boy architecture summary](./gameboy_architecture_summary.md) collects the findings from these sources.

### 1.1. Specifications and instruction set

- [Pan Docs](https://gbdev.io/pandocs/)
  - Start here for an overview of the memory map, registers, PPU, timer, and interrupts.
- [Gameboy CPU (LR35902) instruction set](http://www.pastraiser.com/cpu/gameboy/gameboy_opcodes.html)
  - Use this table when building the instruction decoder. Some cycle counts are incorrect, so cross-check them against other sources.
- [Game Boy CPU Manual](http://marc.rawer.de/Gameboy/Docs/GBCPUman.pdf)
  - Look up what each instruction does and when it updates the flags. For instructions the manual covers only briefly, such as `DAA`, compare other sources with test results from real hardware.
- [Game Boy Programming Manual](https://web.archive.org/web/20150513170240/http://www.chrisantonellis.com:80/files/gameboy/gb-programming-manual.pdf)
  - Consult this manual for a description of register and peripheral behavior close to the official specifications.
- [Game Boy: Complete Technical Reference](https://gekkio.fi/files/gb-docs/gbctr.pdf)
  - Use this reference for finer details of hardware behavior.

### 1.2. More resources

- [gbdev/awesome-gbdev](https://github.com/gbdev/awesome-gbdev)
  - Start here to find more documentation, tools, and test ROMs.
- [akatsuki105/gb-docs-ja](https://github.com/akatsuki105/gb-docs-ja)
  - These Japanese notes can help clarify difficult passages in the English documentation.

## 2. Reference implementations

The [DMG core design comparison](dmg_core_design.md) examines how emulators decode instructions, track time, and separate the serial port from attached peripherals. It lists the source revisions reviewed and explains how to reproduce the checks. The reference implementations below are grouped by language.

### 2.1. Rust

- [tanakh/tgbr](https://github.com/tanakh/tgbr)
- [keichi/gbr](https://github.com/keichi/gbr)

### 2.2. Go

- [akatsuki105/worldwide](https://github.com/akatsuki105/worldwide)
- [akashin/dwangb](https://github.com/akashin/dwangb)

### 2.3. Ruby

- [sacckey/rubyboy](https://github.com/sacckey/rubyboy)

## 3. Test ROMs and validation

- [roms](../roms/)
  - This directory contains the repository's collection of test ROMs.
- [blargg-gb-tests](../roms/blargg-gb-tests/)
  - Use these tests to check CPU instructions, timing, and basic peripheral behavior.
- [mooneye](../roms/mooneye/)
  - Use these tests for hardware subtleties that blargg alone doesn't cover.

If a test ROM stalls, work through these checks before assuming an instruction is at fault:

1. **Can the ROM boot?** Check the target model and the cartridge type at header offset `0x0147`. File size alone doesn't tell you which bank-switching logic the ROM needs.
2. **Where is it waiting?** Match the last PC value to a label in the source or `.sym` file. For example, [Hello World](../roms/hello-world/hello-world.asm#L14-L18) repeatedly reads LY before writing graphics data.
3. **How does the ROM signal a pass?** Check whether it uses serial output, a pattern of register values, specific memory contents, or another signal. Reaching a loop alone doesn't count as a pass.
4. **What needs fixing?** Isolate the instruction or device behavior that differed from expectations in a small unit test. After the fix, rerun the same ROM.

## 4. Developer write-ups

These articles cover common pitfalls in emulator development.

- [How I Built a Game Boy Emulator](https://keichi.dev/post/write-yourself-a-game-boy-emulator/)
- [Building a Game Boy (Part 1)](https://www.tech-diningyo.info/entry/2021/07/10/222140)
- [How I Built a Game Boy Emulator in Go](https://zenn.dev/akatsuki/articles/ec95ab95f0e89ea8c38f)
- [Building My Own Game Boy Emulator in C++](https://voidproc.com/blog/archives/664)
- [Beyond the Basics: Building Your Own Game Boy Emulator](https://www.docswell.com/s/linoscope/ZNRRXL-game-boy-emulator-ocaml)
- [How I Wrote a Game Boy Emulator in OCaml](https://qiita.com/linoscope/items/244d931aaae07df2c27e)
- [Building a Game Boy Emulator in Ruby](https://zenn.dev/sacckey/articles/05b6eb6ea89662)
- [AQBoy: Yet Another Game Boy Emulator — Development Log](https://hackmd.io/@anqou/HJcvRrwy9)
- [GameBoy Emulation in JavaScript](https://imrannazar.com/series/gameboy-emulation-in-javascript)
- [Notes on Building My Own Game Boy Emulator](https://qiita.com/kmtoki/items/578e8e57ab0e76590d6d)
