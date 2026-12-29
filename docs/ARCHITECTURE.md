# Architecture

[Getting started](GETTING-STARTED.md) · [Tests](TESTING.md) · [日本語](ja/ARCHITECTURE.md)

## Entry points

The [CLI](../src/main.rs) selects the mode. The [library](../src/lib.rs) emulates hardware without pacing against the host clock, opening windows or interpreting ROM-specific results.

| Mode | Responsibility |
| --- | --- |
| ROM path | Print the [header](../src/cartridge.rs) and check cartridge support without running the CPU. |
| `--test-rom` | The [runner](../src/rom_test.rs) observes serial output and a CPU cycle budget. |
| `--window` or `--gui` | The [SDL2 frontend](../src/window.rs) handles input, presentation, audio and saves. The [browser](../src/window/browser.rs) pauses gameplay while open. |
| `--link` or F2 in the initial `--gui` browser | The [linked frontend](../src/window/linked.rs) runs two machines side by side, routes input by player and mixes their audio. |

[GameBoy](../src/gameboy.rs) owns the CPU and Bus. It starts at `PC=0x0100` with post-boot registers, without running a boot ROM. `new` selects DMG or CGB from the header; `new_dmg` and `new_cgb` override it. WRAM has a deterministic, nonuniform initial pattern rather than all zeros or a replica of any one console.

## Instructions and time

Each [CPU](../src/cpu.rs) read, write or idle cycle advances the [Bus](../src/bus.rs). **`Step::m_cycles` reports time already applied to the devices.** Inspecting memory via `bus().read8()` does not advance time.

- `m_cycles()` counts CPU M-cycles. The [timer](../src/timer.rs) divider advances by four per running cycle. Falling edges of the TAC-selected signal clock TIMA, including DIV resets and TAC changes. One M-cycle after overflow, TIMA reloads from TMA and requests IF.2.
- `base_m_cycles()` counts normal-speed time at 1,048,576 cycles per second. In [CGB](../src/cgb.rs) double speed, two CPU cycles advance the LCD, audio and cartridge clock by one base cycle. A prepared KEY1 plus STOP incurs an approximate 2,050-cycle pause at the old speed.
- Ordinary STOP waits for a selected P1 line to go low, advancing elapsed time and the cartridge only. HALT waits one cycle at a time. An enabled interrupt wakes the CPU even with IME off. With IME on, the highest-priority request takes five cycles. Vector selection between stack writes lets a change to IE cancel dispatch. EI takes effect after the next instruction; DI and RETI act immediately.
- `0x76` is HALT, not an indirect load. CB operations share decoding; BIT never writes back. Invalid instructions consume the fetch cycle and return `UnsupportedOpcode` with PC restored to the faulting instruction.

## Cartridges and persistence

The [mapper](../src/cartridge/mapper.rs) controls ROM banks, RAM and cartridge devices. Missing ROM bytes read as `0xFF`. A repeated logo in bank 16 of a 1 MiB MBC1 ROM suggests MBC1M wiring. MBC2 has 512 four-bit cells regardless of the RAM size code.

[BatterySave](../src/save.rs) persists RAM and the [MBC3 RTC](../src/cartridge/rtc.rs). The RTC advances during STOP and, unless halted, adds nonnegative elapsed host seconds on battery restore. A [snapshot](../src/state.rs) instead restores the machine at a step boundary. Decoding uses a separate candidate and only replaces the live machine on success. The [session](../src/window/session.rs) manages [save files](CONFIGURATION.md#save-files).

A [paired snapshot](../src/save/linked.rs) stores both machines in ROM order, the cable connection and each serial latch timestamp (`serial.latched_at`). Preserving the timestamps lets a transfer resume between the two halves of an in-flight edge.

## LCD timing and DMA

The [PPU](../src/ppu.rs) advances four dots per base M-cycle. A normal visible line has 456 dots: 80 for OAM scan, at least 172 for transfer and the remainder for HBlank. Transfer adds SCX's low three bits, six dots for Window startup and six per fetched sprite plus up to five for the first in a tile. CPU access to OAM is blocked in modes 2 and 3; VRAM is blocked in mode 3.

On DMG, blocked accesses can still [corrupt OAM](../src/ppu/oam.rs). During mode 2, CPU reads, writes and 16-bit increment/decrement cycles driving `$FE00–$FEFF` can affect the eight-byte row being scanned, not the addressed row. The bus distinguishes reads combined with an increment/decrement from ordinary reads and writes. CGB and untimed inspection do not trigger this bug. Sprite selection still uses an end-of-scan snapshot: corruption that changes an earlier row can affect the current line even after that row would have been scanned on hardware.

VBlank starts at line 144 of 154 and sets `Step::frame_ready` independently of interrupt handling. Enabled STAT sources share a rising-edge detector. DMG also pulses the OAM source at VBlank entry. Disabling the LCD resets scanning but retains memory. Restart skips the first OAM scan, shortens the first line by four dots and keeps the first frame white.

[OAM DMA](../src/dma.rs) takes one setup cycle and copies 160 bytes, one per CPU M-cycle. Restart keeps the previous transfer running through setup. CPU reads on the occupied source bus see the transferred byte. VRAM uses a separate bus from cartridge and WRAM. CGB has two VRAM banks and eight WRAM banks. GDMA transfers consecutive blocks; HDMA uses HBlank. Each 16-byte block takes eight base cycles at either CPU speed.

## LCD output and input

The [background renderer](../src/ppu/background.rs) samples registers and VRAM at the end of each visible transfer. It wraps the viewport on a 256×256 background. The Window starts at WX−7 after a WY match; only drawn Window lines advance its row counter.

[Sprites](../src/ppu/sprites.rs) use the first ten matching OAM entries. DMG favors smaller X then OAM order. CGB uses OPRI to choose ordering and tile attributes for banks, flips, palettes and priority. Transparency and background priority use unmapped color numbers.

VBlank publishes a complete 160×144 frame. `frame()` returns shades from white (0) to black (3); `color_frame()` provides 15-bit color in CGB mode. SDL scales by four with nearest-neighbor sampling and handles events every 17,556 base M-cycles even with the LCD off.

`set_button()` updates the [joypad](../src/joypad.rs) without advancing time. FF00 selects active-low rows; a button press or row change can pull a line low and set IF.4. [Key mapping and release on focus loss](../src/window/input.rs) belong to the frontend.

## Serial port and peripherals

The [serial port](../src/serial.rs) shifts one bit every 128 CPU M-cycles on the internal clock. Disconnected input is high. The eighth edge clears SC.7 and sets IF.3. External clock mode requires a peer. `Step::serial_start` reports SB at the request, not a completed transfer.

[step_linked](../src/link.rs) shares pre-shift data between two machines. The [printer](../src/link/printer.rs) handles initialization, image data including RLE, print and status packets. `take_page()` returns a grayscale image. `Cartridge::set_camera_frame()` accepts 128×112 luminance samples; `rumble_on()` reports the MBC5 motor signal. [Capture and printing](../src/window/devices.rs) require explicit host options.

### Link timing

- `step_linked` compares elapsed time in half base M-cycles. The internal-clock endpoint determines the shift times, even at mixed CPU speeds. The separate CGB fast serial mode (SC.1) is not implemented.
- During serial activity, GDMA yields between 16-byte blocks without resuming the CPU. This lets each `Step::serial_bit` report one edge. Older versions cannot load snapshots taken mid-GDMA. See the [regression checks](ja/TESTING.md#通信の回帰試験).

## Sound and accuracy limits

The [APU](../src/apu.rs) clocks the frame sequencer on falling edges of divider bit 12 (13 at double speed). It mixes two pulses, wave RAM and noise into 48 kHz stereo PCM. `drain_audio()` transfers samples to the host; only [SDL playback](../src/audio.rs) opens the device.

CGB ignores length writes while the APU is off and clears length counters on power-up. DMG accepts those writes. During playback, [wave RAM](../src/apu/wave.rs) accesses target the current byte. CGB allows access between fetches; DMG permits it only during a two-T-cycle fetch window. Only DMG can corrupt the start of wave RAM on a retrigger just before a fetch.

Mid-line writes, special WX positions, DMA conflicts with pixel fetch, simultaneous link writes and analog audio filtering are not modeled exactly. See the [design study](dmg_core_design.md) and [test scope](TESTING.md).
