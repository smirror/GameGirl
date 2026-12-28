# Architecture

GameGirl separates a reusable, headless Rust core from its CLI. The core does not print to the console, interpret ROM-specific success signals, or wait on host time.

## Data flow

```text
CLI ── inspect ──────► CartridgeHeader / Cartridge
 └── --test-rom ─────► GameBoy { Cpu, Bus }
         ▲                 │    ├── Cartridge
         │                 │    ├── RAM / I/O / IE
       verdict ◄── Step ───┘    └── Serial
```

- [main.rs](../src/main.rs) checks arguments and extensions. Inspection prints the header even for unsupported cartridge types. Test mode passes the result of `load_cartridge_file` to `GameBoy::new`.
- [cartridge.rs](../src/cartridge.rs) owns the bytes and parsed header. It supports fixed ROM-only reads and returns `CartridgeError` for short headers and unsupported formats.
- [gameboy.rs](../src/gameboy.rs) owns the CPU and Bus. It starts at `PC=0x0100` after a simulated DMG boot and executes one instruction per `step()`.

## Instructions and time

The [CPU](../src/cpu.rs) handles transfers, [arithmetic and logic](../src/cpu/alu.rs), branches, the stack and interrupts. `0x76` is HALT, not an indirect load. Unsupported instructions consume the opcode fetch cycle and return `UnsupportedOpcode` with PC restored to the faulting instruction.

The [Bus](../src/bus.rs) advances one M-cycle per CPU read, write or idle cycle. `Step::m_cycles` reports elapsed time; it must not be applied a second time. Inspection via `GameBoy::bus().read8` does not advance time.

## Timer and interrupts

[Timer](../src/timer.rs) advances its internal divider by four T-cycles per M-cycle. Falling edges clock TIMA, including those caused by DIV and TAC writes. One M-cycle after overflow it reloads TMA and requests IF bit 2.

`step()` can also wait one cycle during HALT or service an interrupt in five M-cycles. An enabled request wakes the CPU even with IME off. With IME on, only the highest-priority enabled request is serviced. EI is delayed by one instruction; DI and RETI act immediately.

## Serial port

[Serial](../src/serial.rs) owns SB and SC. The internal clock shifts one bit every 128 M-cycles relative to the emulator's start, sampling a high input on the disconnected port. The eighth edge clears SC bit 7 and sets IF bit 3. External clock mode does not advance on CPU cycles alone.

The [diagnostic runner](../src/rom_test.rs) distinguishes `Step::serial_start` (SB at the request) from `Step::serial_bit` (the output line). Restarting a partial transfer discards its incomplete byte.

Hardware clock phase at boot, PPU and linked-machine scheduling are not implemented. See [testing](TESTING.md) and the [design study](dmg_core_design.md).
