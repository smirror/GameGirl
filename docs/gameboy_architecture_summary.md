# Game Boy architecture summary

[Documentation](README.md) · [日本語](ja/gameboy_architecture_summary.md)

This summary draws on the [reference materials](hot_to_proceed.md) to cover the hardware details needed to emulate the original Game Boy (DMG). See the [development roadmap](../.planning/ROADMAP.md) for implementation order and what to verify.

## 1. Assumptions

- Focus on DMG compatibility first.
- The Game Boy's system on a chip (SoC) combines an 8-bit Sharp SM83-family CPU with RAM, the PPU, the timer, the joypad interface, and other components.
- The address space is 16 bits wide, and the standard clock runs at 4.194304 MHz.
- At normal speed, use this timing relationship: 1 M-cycle = 4 T-cycles = 4 dots.

## 2. Memory map

Start with these regions when implementing the DMG:

| Range | Purpose | Implementation notes |
| --- | --- | --- |
| `0000-3FFF` | ROM bank 0 | Fixed bank |
| `4000-7FFF` | Switchable ROM | Implement bank switching when adding memory bank controller (MBC) support |
| `8000-9FFF` | VRAM | CPU access is restricted while the PPU uses VRAM |
| `A000-BFFF` | External RAM | RAM enable and bank switching depend on the MBC |
| `C000-DFFF` | WRAM | System RAM |
| `E000-FDFF` | Echo RAM | Mirrors `C000-DDFF`; software generally avoids this region |
| `FE00-FE9F` | OAM | Sprite attributes |
| `FEA0-FEFF` | Unusable | Safest to treat this region as off-limits |
| `FF00-FF7F` | I/O registers | Joypad, timer, LCD, DMA, audio, and more |
| `FF80-FFFE` | HRAM | High-speed work area |
| `FFFF` | `IE` | Interrupt enable register |

Additional details:

- `0000-00FF` contains the `RST` vectors and interrupt vectors.
- The interrupt vectors are `0040`, `0048`, `0050`, `0058`, and `0060`.
- `0100-014F` contains the cartridge header. Read the entry point and MBC type from this region.

## 3. CPU

### 3.1. Registers

- The 16-bit registers and register pairs are `AF`, `BC`, `DE`, `HL`, `SP`, and `PC`.
- The low byte of `AF` holds the flags. Only four bits are meaningful: `Z`, `N`, `H`, and `C`.

### 3.2. Flags

- `Z`: Set when the result is zero.
- `N`: Set when the preceding operation was a subtraction or a related operation.
- `H`: Records a carry or borrow across the low nibble boundary.
- `C`: Records a carry or borrow, or the bit shifted out by a rotate or shift.

Plan to handle `DAA` separately from the start. It can easily produce incorrect results if the implementation mishandles `N/H/C`.

### 3.3. Instruction set

- Instructions vary in length.
- Use a two-stage decoder: decode the base opcode first, then decode a second opcode if the first byte is the `CB` prefix.
- The CPU resembles the Z80, but don't assume they behave identically.
- Use an opcode table for quick lookups during implementation. Check subtle behavior against `Pan Docs` or tests based on real hardware.

### 3.4. Typical DMG post-boot values

For a minimal DMG implementation, you can initialize these registers to fixed values:

- `PC = 0x0100`
- `SP = 0xFFFE`
- `A = 0x01`
- `B = 0x00`
- `C = 0x13`
- `D = 0x00`
- `E = 0xD8`
- `H = 0x01`
- `L = 0x4D`
- `IE = 0x00`

Some bits of `F` and some I/O registers vary by hardware generation and boot path. Stick to DMG defaults until you need to reproduce those differences precisely.

## 4. Interrupts

### 4.1. Basics

- `IME` is an internal CPU flag that enables or disables interrupts globally.
- `IE` is at `FFFF`, and `IF` is at `FF0F`.
- Interrupt priority, highest first, is `VBlank > LCD > Timer > Serial > Joypad`.

### 4.2. Implementation details

- When the game starts, `IME = 0`.
- `ei` takes effect after the next instruction, not immediately.
- When the CPU accepts an interrupt, it clears the corresponding bit in `IF`, sets `IME` to 0, pushes the current `PC` onto the stack, and jumps to the interrupt vector.
- The entire interrupt entry sequence takes 5 M-cycles.

Interrupt handling is closely tied to timing and `HALT` quirks. Plan to verify it with `mooneye` as well.

## 5. Timer

### 5.1. Registers

- `DIV (FF04)`
- `TIMA (FF05)`
- `TMA (FF06)`
- `TAC (FF07)`

### 5.2. Implementation approach

- Model `DIV` as a view into the internal system counter rather than as a separate counter.
- `TAC` selects a bit of that counter. `TIMA` increments on the falling edge of the selected bit.
- As a result, resetting the counter by writing to `DIV` or changing the frequency selection in `TAC` can trigger an immediate tick.

### 5.3. Easy-to-miss behavior

- When `TIMA` overflows, it doesn't reload from `TMA` immediately. The reload and the setting of `IF.Timer` both occur 1 M-cycle later.
- For the 1 M-cycle immediately after overflow, `TIMA == 0x00`.
- Special rules apply to writes to `TIMA` or `TMA` during this 1 M-cycle window.

Use the internal counter model from the start. Changing the timer later can affect the entire CPU test suite.

## 6. PPU

### 6.1. Frame structure

- Each frame has 154 scanlines.
- The first 144 lines are visible.
- Each frame lasts 70,224 dots.
- The vertical refresh rate is about 59.7 Hz.
- The resolution is `160x144`.

### 6.2. PPU modes

| Mode | Activity | Duration |
| --- | --- | --- |
| `2` | OAM scan | 80 dots |
| `3` | Drawing | 172-289 dots |
| `0` | HBlank | `376 - mode3` dots |
| `1` | VBlank | 4560 dots |

### 6.3. CPU access restrictions

- The CPU can access VRAM in modes `0-2`.
- The CPU can generally access OAM in modes `0-1`.
- In mode `3`, treat both VRAM and OAM as inaccessible to the CPU.
- When access is blocked, ignore writes and treat read values as undefined.

Even before implementing the full PPU, it's worth adding logic to block memory accesses based on the current mode.

### 6.4. Sprite basics

- Sprites (OBJs) are either `8x8` or `8x16` pixels.
- OAM can hold up to 40 OBJs at a time.
- The PPU can draw up to 10 OBJs per scanline.

## 7. Choosing a reference

- `Pan Docs`
  - Check this first for the memory map, interrupts, PPU, and timer specifications.
- `Game Boy: Complete Technical Reference`
  - Consult this for clock timing, the CPU core's role in the system, differences between hardware generations, and electrical details.
- `Gameboy CPU (LR35902) instruction set`
  - Use the opcode table to check instruction coverage.
- `Game Boy CPU Manual`
  - Use this as a secondary reference for individual instructions. Give `Pan Docs` and test ROMs precedence when sources disagree.

## 8. Sources

- [Pan Docs: Memory Map](https://gbdev.io/pandocs/Memory_Map.html)
- [Pan Docs: CPU Registers and Flags](https://gbdev.io/pandocs/CPU_Registers_and_Flags.html)
- [Pan Docs: CPU Instruction Set](https://gbdev.io/pandocs/CPU_Instruction_Set.html)
- [Pan Docs: Interrupts](https://gbdev.io/pandocs/Interrupts.html)
- [Pan Docs: Timer obscure behaviour](https://gbdev.io/pandocs/Timer_Obscure_Behaviour.html)
- [Pan Docs: Accessing VRAM and OAM](https://gbdev.io/pandocs/Accessing_VRAM_and_OAM.html)
- [Pan Docs: Rendering overview](https://gbdev.io/pandocs/Rendering.html)
- [Pan Docs: Power-Up Sequence](https://gbdev.io/pandocs/Power_Up_Sequence.html)
- [Pan Docs: Specifications](https://gbdev.io/pandocs/Specifications.html)
- [Game Boy: Complete Technical Reference](https://gekkio.fi/files/gb-docs/gbctr.pdf)
- [Gameboy CPU (LR35902) instruction set](https://www.pastraiser.com/cpu/gameboy/gameboy_opcodes.html)
- [Game Boy CPU Manual](http://marc.rawer.de/Gameboy/Docs/GBCPUman.pdf)
