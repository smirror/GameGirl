# DMG core design: instruction patterns and peripheral interfaces

[Documentation](README.md) · [日本語](ja/dmg_core_design.md)

This design study predates the CPU implementation. The comparison of 384 opcodes and the serial model below are separate from compatibility tests of the [current implementation](ARCHITECTURE.md). See also [what the emulator tests cover](TESTING.md).

**Two questions guide the choice of the simplest design: How many places need to encode the same rule? What existing code must change to support a new device?** Keep exceptions explicit without adding per-instruction timing tables or device-specific branches in the CPU. This study does not compare code size or execution speed across emulators.

### Interfaces for the first implementation

```text
GameBoy { cpu, bus }                  State of one console
  Cpu ── read / write / idle ──► Bus   How the CPU advances time
                                ├── Cartridge ── ROM, RAM, device-specific registers
                                └── Serial    ── Transmit, receive, and clock lines
```

Use the existing [Bus](../src/bus.rs) without adding a separate `System` or plugin manager. Move `FF01/FF02` from the generic I/O array to [Serial](../src/serial.rs) so only one copy exists. When adding support for `A000–BFFF`, route that range to `Cartridge` in one place. Connect two consoles with an external link cable so neither console needs a reference to the other.

## 1. CPU: group only regular instructions and count cycles from accesses

| Implementation (links point to the revisions studied) | Observation | Decision for GameGirl |
| --- | --- | --- |
| [rubyboy: CPU](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/cpu.rb#L116-L243) · [CB](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/cpu.rb#L300-L555) · [execution loop](https://github.com/sacckey/rubyboy/blob/9aee3fd9775af88afe0588f80a5d26e38fdd7ad9/lib/rubyboy/emulator.rb#L52-L56) | Each of the 384 opcodes below has its own `cycles:` entry. The time returned by the instruction advances the peripherals. | Instruction totals are easy to read, but we also need to know when I/O occurs within an instruction. Avoid tracking time twice. |
| [tgbr: instruction table](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L103-L121) · [shared LD logic](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L467-L479) · [reads and writes](https://github.com/tanakh/tgbr/blob/38f61d86046f353f52623f9fe379d2e1a3bebf0d/src/cpu.rs#L876-L891) | Macros share transfer logic. Each read or write is followed by a `tick`. `LD SP,HL` has an extra internal wait. | Share operand reads and writes, but don't assume access counts alone explain every instruction's timing. |
| [mooneye-gb: Hardware](https://github.com/Gekkio/mooneye-gb/blob/3856dcbca82a7d32bd438cc92fd9693f868e2e23/core/src/hardware.rs#L484-L531) · [debug instruction](https://github.com/Gekkio/mooneye-gb/blob/3856dcbca82a7d32bd438cc92fd9693f868e2e23/core/src/cpu/execute.rs#L36-L45) | Time advances before reads and writes. Some cycles do not use the bus. External observers can detect `LD B,B`. | Limit CPU timing operations to `read / write / idle`. Execute `LD B,B` normally and let the test harness decide whether the test passed. |

### Checking the instruction table

Using the [bit layout in Pan Docs](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/CPU_Instruction_Set.md#L94-L116), split the opcode into `x = op >> 6`, `y = (op >> 3) & 7`, and `z = op & 7`. The `r8` order is `B C D E H L (HL) A`. For CB-prefixed instructions, split the second byte.

| Range | Decoding rule | Cycle breakdown (including fetches) |
| --- | --- | --- |
| `40–7F` | `LD r8[y],r8[z]`, except for `76` (both operands would be `(HL)`), which is HALT | Register to register: 49 × 1M; memory transfers: 14 × 2M; HALT: 1 × 1M (excluding time spent halted) |
| `80–BF` | `y` selects the operation and `z` the input | Register: 56 × 1M; memory: 8 × 2M |
| [All CB opcodes](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/CPU_Instruction_Set.md#L175-L192) | `x` selects rotate/shift, BIT, RES, or SET. `BIT (HL)` does not write back. | Register: 224 × 2M; memory read: 8 × 3M; read and write back: 24 × 4M |

**All 384/384 entries matched** [gbdev/Opcodes.json](https://github.com/gbdev/gb-opcodes/blob/376f61c86fdac2048f7ce5fe838ae756b306017e/Opcodes.json) on mnemonic, operands and indirection, instruction length, and T-cycle count. These ranges needed no per-instruction timing constants. The comparison did not check operation results, flags, actual access order, or the remaining unprefixed instructions. Handle branches and interrupts individually.

**Only one mechanism advances time.** Each CPU bus access or internal wait costs one M-cycle. For example, `46` (`LD B,(HL)`) takes 2M: one opcode fetch and one memory read. `CB 46` (`BIT 0,(HL)`) takes 3M because it needs two opcode fetches. Use the return value of `step` only to report elapsed time. Debugger inspection must not advance the clock. Instruction totals cannot tell us whether device updates come before or after reads and writes. Use tests at cycle boundaries to establish the order.

## 2. Serial transfers: separate the device type from the clock source

| Reference | Observation | Decision for GameGirl |
| --- | --- | --- |
| [SameBoy: shifting](https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/Core/timing.c#L238-L281) · [printer](https://github.com/LIJI32/SameBoy/blob/ea667ad79aa28409f034b1fd6da7304e1844750d/Core/printer.c#L188-L221) | The console handles bit transfers and interrupts. The printer assembles eight bits at a time to process commands. | Transfer bits on the console side. Let peripheral protocols work in bytes where appropriate. |
| [PyBoy: SerialSharedMemory](https://github.com/Baekalfen/PyBoy/blob/42f1bb423d5cea35f8afdcd5a890a8c57d1c6472/pyboy/core/serial.py#L151-L207) | It can switch between bitwise and bulk transfers. | Start with one path. Prioritize the ability to read `SB` mid-transfer. |
| [Gambatte for libretro](https://github.com/libretro/gambatte-libretro/blob/5ab5012179b54dd2f8c142f324d3e714c98cecac/libgambatte/libretro/link_serial.cpp#L468-L500) · [BGB's published link protocol](https://bgb.bircd.org/bgblink.html) | Gambatte synchronizes peers using timestamped `LS_CLOCK` messages. BGB uses timestamps and `sync1/2/3`. Only BGB's public specification was reviewed. | Keep synchronization and transport details out of the CPU and serial registers. Test two consoles in the same process first. |

### Minimal connection rules

1. **Console:** `Serial` holds `SB`, `SC`, and transfer progress. `SC.7` starts a transfer and `SC.0` selects the clock. The DMG internal clock runs at 8192 Hz (normally one bit every 512 T). With the external clock selected, a transfer cannot finish without an external clock signal.
2. **Connection:** At each shift, read both outgoing bits before shifting either peer's bit into the other end. The initial API needs only a side-effect-free `out_bit()` and a `shift_in(bit)` called only on the selected clock. A disconnected input reads as 1. Synchronize two consoles at the same transfer instant so neither runs ahead to the end of its instruction.
3. **Completion:** On the eighth shift, clear `SC.7` and request the serial interrupt by setting bit 3 of `IF`. A **recorder** only observes the transmit line. It does not determine the incoming value. After a transfer, `SB` holds the received byte, so do not use it as a transmit log.

The [serial specification](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Serial_Data_Transfer_%28Link_Cable%29.md#L12-L95) and [mooneye's boot clock test](https://github.com/Gekkio/mooneye-test-suite/blob/31510e12eea6286d36eea060a6adde755e1067aa/acceptance/serial/boot_sclk_align-dmgABCmgb.s#L21-L30) show why we should **not assume transfers always finish 4096 T after they start**. The first edge depends on the clock phase. GameGirl starts in a post-boot state, so its initial phase needs separate verification.

### Testing assumptions with a standalone Rust model

| Experiment | Result |
| --- | --- |
| Exchange all `256²` byte pairs between two consoles, checking intermediate values after each bit and completion notifications. | Sampling both outputs simultaneously gave the expected result for all 65,536 pairs. Shifting one side before reading its output produced **65,280 incorrect pairs**. |
| Send `A5` on the internal clock with nothing connected. | `SB=4B` after the first shift and `FF` at completion. The recorder observed `A5` on the transmit line. |
| Wait 70,224 T with the external clock selected. | The transfer did not finish on its own. It was still pending after seven external pulses and finished on the eighth. |
| Vary the start time on a simulated clock that shifts at multiples of 512 T. | Transfers started at `t=1` and `t=511` both finished at `t=4096`. These are not hardware phase measurements. |
| Connect a peer that simulates only the [printer INIT](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Gameboy_Printer.md#L15-L51) response. | The console received `81 00` during the last two bytes of `88 33 01 00 00 00 01 00 00 00`. This checked only the response position, not a physical connection, printing, or error handling. |

<details>
<summary>Reproduce the opcode comparison and the shift-order control experiment</summary>

Run with Python 3 and curl. The script fetches only the pinned instruction table and leaves no files behind. The second half independently reimplements the part of the Rust model that checks the order in which the two endpoints update.

```sh
python3 - <<'PY'
import json, subprocess
url = 'https://raw.githubusercontent.com/gbdev/gb-opcodes/376f61c86fdac2048f7ce5fe838ae756b306017e/Opcodes.json'
table = json.loads(subprocess.run(['curl', '-fsSL', '--max-time', '30', url], check=True, capture_output=True).stdout)
r = 'B C D E H L (HL) A'.split()
alu = 'ADD ADC SUB SBC AND XOR OR CP'.split()
rot = 'RLC RRC RL RR SLA SRA SWAP SRL'.split()

def decode(op, cb):
    x, y, z = op >> 6, (op >> 3) & 7, op & 7
    if cb:
        name = ['', 'BIT', 'RES', 'SET'][x] if x else rot[y]
        args = ([str(y)] if x else []) + [r[z]]
        return name, args, 2 + (z == 6) + (z == 6 and x != 1)
    if x == 2:
        return alu[y], ['A', r[z]], 1 + (z == 6)
    if y == z == 6:
        return 'HALT', [], 1
    return 'LD', [r[y], r[z]], 1 + (y == 6) + (z == 6)

checked = 0
for cb, codes in [(False, range(0x40, 0xc0)), (True, range(256))]:
    for op in codes:
        row = table['cbprefixed' if cb else 'unprefixed'][f'0x{op:02X}']
        args = [p['name'] if p['immediate'] else '(' + p['name'] + ')' for p in row['operands']]
        name, operands, m = decode(op, cb)
        assert (name, operands, 1 + cb, [4*m]) == (row['mnemonic'], args, row['bytes'], row['cycles']), (cb, op)
        checked += 1

def exchange(a, b, sequential):
    for _ in range(8):
        old_a = a
        a = ((a << 1) & 255) | (b >> 7)
        b = ((b << 1) & 255) | ((a if sequential else old_a) >> 7)
    return a, b

errors = [sum(exchange(a, b, seq) != (b, a) for a in range(256) for b in range(256)) for seq in (False, True)]
print(checked, errors)  # 384 [0, 65280]
assert checked == 384 and errors == [0, 65280]
PY
```

</details>

## 3. Where to make changes for new devices

| Device | Where to make changes | What tests the interface |
| --- | --- | --- |
| Link cable and printer | Connections between ports and printer packet handling | Swap the peer on the same console without naming device types in the CPU or Bus. |
| [Four Player Adapter](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Four_Player_Adapter.md#L15-L46) · [Barcode Boy](https://github.com/shonumi/gbe-plus/blob/4db249feade51e827d9690b28106b1273f2feebe/src/docs/technical/Barcode_Boy.txt#L44-L50) | A connection capable of generating an external clock | The adapter supplies the clock. After detecting Barcode Boy, the console switches to waiting for an external clock. An `exchange_bit()` called only by the console cannot drive these transfers. |
| [Camera](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/Gameboy_Camera.md#L39-L55) · [MBC3 clock](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/MBC3.md#L21-L34) · [HuC1 infrared](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/HuC1.md#L9-L23) | Cartridge banks and registers | The cartridge determines what `A000–BFFF` maps to. Use fixed host inputs such as images and time in tests. |
| [MBC5 with rumble](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/MBC5.md#L42-L57) | Bank selection writes and rumble output | Only the rumble variant uses bit 3 of the RAM bank selector for the motor. |
| [Super Game Boy](https://github.com/gbdev/pandocs/blob/728441ad545534989550d3f6c39782af43800b3b/src/SGB_Command_Packet.md#L1-L9) · [Mobile Adapter GB](https://github.com/shonumi/gbe-plus/blob/4db249feade51e827d9690b28106b1273f2feebe/src/docs/technical/Mobile_Adapter_GB.txt#L74) | JOYP and a dedicated host for Super Game Boy; high-speed serial and communication services for Mobile Adapter GB | Neither can operate over standard DMG serial alone. Both are out of scope for the initial implementation. |

**Next decision:** Observing an `SC=81` write in [Phase 2](../.planning/ROADMAP.md#phase-2-serial-rom) tells the test harness that a transfer started, not that it succeeded. [blargg's output routine](../roms/blargg-gb-tests/cpu_instrs/source/common/build_rom.s#L62-L68) also inserts `delay 2304` after starting a transfer. The [custom test ROM](../src/rom_test.rs) waits for `SC.7` to clear and can run with nothing connected. Next, test synchronization between two consoles, then printer INIT. Avoid a generic `Attachment` hierarchy. Extract shared logic only where the second implementation duplicates the first.
