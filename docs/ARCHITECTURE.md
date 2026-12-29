# Architecture

GameGirl separates a reusable, headless Rust core from its CLI. The core does not print to the console, interpret ROM-specific success signals, or wait on host time.

## Data flow

```text
CLI ── inspect ──────► CartridgeHeader / Cartridge
 ├── --window ───────► GameBoy::frame() ──► SDL2
 └── --test-rom ─────► GameBoy { Cpu, Bus }
         ▲                 │    ├── Cartridge
         │                 │    ├── RAM / I/O / IE / IF
         │                 │    ├── Timer / PPU / OAM DMA
       verdict ◄── Step ───┘    └── Serial
```

- [main.rs](../src/main.rs) checks arguments and extensions. Inspection prints the header even for unsupported cartridge types. Test mode passes the result of `load_cartridge_file` to `GameBoy::new`.
- [cartridge.rs](../src/cartridge.rs) owns the bytes and parsed header. It returns `CartridgeError` for short headers and unsupported formats. The [mapper](../src/cartridge/mapper.rs) controls the ROM windows and external RAM for ROM-only, MBC1, MBC2 and non-rumble MBC5. ROM reads are bounds-checked. A repeated header logo in bank 16 of a 1 MiB MBC1 cartridge is a heuristic for MBC1M wiring. MBC2 has 512 four-bit cells even when the header declares no external RAM. RAM is volatile; no battery saves or RTC yet.
- [gameboy.rs](../src/gameboy.rs) owns the CPU and Bus. It starts at `PC=0x0100` with post-boot DMG registers; it does not run a boot ROM.

## Instructions and time

The [CPU](../src/cpu.rs) handles transfers, [arithmetic and logic](../src/cpu/alu.rs), branches, the stack and interrupts. `0x76` is HALT, not an indirect load. CB-prefixed operations share operand decoding; BIT never writes back. STOP and invalid instructions consume the opcode fetch cycle and return `UnsupportedOpcode` with PC restored to the faulting instruction.

The [Bus](../src/bus.rs) advances one M-cycle per CPU read, write or idle cycle. `Step::m_cycles` reports elapsed time; it must not be applied a second time. Inspection via `GameBoy::bus().read8` does not advance time.

## Timer and interrupts

[Timer](../src/timer.rs) advances its internal divider by four T-cycles per M-cycle. Falling edges clock TIMA, including those caused by DIV and TAC writes. One M-cycle after overflow it reloads TMA and requests IF bit 2.

`step()` can also wait one cycle during HALT or service an interrupt in five M-cycles. An enabled request wakes the CPU even with IME off. With IME on, only the highest-priority enabled request is serviced. EI is delayed by one instruction; DI and RETI act immediately.

## LCD timing

The [PPU](../src/ppu.rs) owns LCDC, STAT, LY, LYC, VRAM and OAM. Every M-cycle advances four dots. A 456-dot line uses 80 dots for OAM scan and a fixed 172 for transfer, then HBlank. CPU access to OAM is blocked in modes 2 and 3; VRAM is blocked only in mode 3. VBlank starts at line 144 of 154. Enabled STAT sources share one rising edge detector. Turning the LCD off resets the scan but preserves memory.

## LCD output and input

At the end of each visible transfer the [background renderer](../src/ppu/background.rs) samples LCDC, SCX, SCY, BGP and VRAM. It wraps the viewport on the 256×256 background, decodes the two tile bitplanes and writes palette shades into one row of the drawing buffer. VBlank swaps the two buffers. LCD off clears the display to white; the first scan after restart stays blank.

`GameBoy::frame()` borrows the last complete `[[u8; 160]; 144]`, from lightest (0) to darkest (3). `Step::frame_ready` reports entry into VBlank independently of interrupt handling. The optional [SDL2 frontend](../src/window.rs) maps shades to RGB and scales by four with nearest-neighbor sampling. It polls events every 17,556 M-cycles even while the LCD is off. Only the frontend uses host time.

The DMG Window replaces the background starting at WX−7. A WY match is latched at the start of a line; only visible Window lines advance its internal row. [Sprites](../src/ppu/sprites.rs) use a mode-2 snapshot of OAM. The first ten Y matches compete by smaller X, then OAM order. Color zero is transparent. The winner's behind-BG flag tests the raw background or Window color number, not the mapped shade.

`GameBoy::set_button` changes the [Joypad](../src/joypad.rs) without advancing the clock. Writes to FF00 select active-low rows. Either a button press or a change of selection can pull a previously high input line low and set IF.4. Keyboard mapping and releasing keys on focus loss belong to SDL, not the emulated device.

## OAM DMA

Writing FF46 selects a source page for [DMA](../src/dma.rs). After one setup M-cycle the controller copies 160 bytes to OAM, one per M-cycle, without advancing the clock a second time. Restarting DMA lets the old transfer continue through the setup cycle. During the copy the CPU cannot use OAM, and reads on the occupied source bus see the transferred byte. VRAM uses a separate bus from cartridge and WRAM. This model does not cover pixel-fetch conflicts.

## Serial port

[Serial](../src/serial.rs) owns SB and SC. The internal clock shifts one bit every 128 M-cycles relative to the emulator's start, sampling a high input on the disconnected port. The eighth edge clears SC bit 7 and sets IF bit 3. External clock mode does not advance on CPU cycles alone.

The [diagnostic runner](../src/rom_test.rs) distinguishes `Step::serial_start` (SB at the request) from `Step::serial_bit` (the output line). Restarting a partial transfer discards its incomplete byte.

The renderer does not yet model individual OAM scan dots, mid-scanline register changes, special WX glitches or variable transfer time. Boot clock phase, first-line timing on restart and linked-machine scheduling are also approximate or not implemented. See [testing](TESTING.md) and the [design study](dmg_core_design.md).
