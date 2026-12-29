use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::cpu::{Cpu, UnsupportedOpcode};
use crate::ppu::Frame;
use crate::{Button, ColorFrame};

/// A headless DMG or CGB machine. Host I/O and ROM-specific stop conditions live outside it.
pub struct GameBoy {
    cpu: Cpu,
    bus: Bus,
}

/// Observations from one CPU step, not a request to advance the devices again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub m_cycles: u64,
    /// Entered VBlank during this step, even if the first frame is blank.
    pub frame_ready: bool,
    /// SB when an internal-clock transfer was requested, not proof of completion.
    pub serial_start: Option<u8>,
    /// Outgoing bit at the clock edge. Long GDMA stalls yield between blocks.
    /// If both events occur, this bit precedes the new start.
    pub serial_bit: Option<bool>,
}

crate::state::fields!(GameBoy { cpu, bus });

impl GameBoy {
    /// Use native CGB mode for dual-mode and CGB-only cartridge headers.
    pub fn new(cartridge: Cartridge) -> Self {
        Self::from_bus(Bus::new(cartridge))
    }

    /// Force DMG hardware, even for cartridges supporting both models.
    pub fn new_dmg(cartridge: Cartridge) -> Self {
        Self::from_bus(Bus::with_model(cartridge, false))
    }

    /// Force native CGB hardware regardless of the header.
    pub fn new_cgb(cartridge: Cartridge) -> Self {
        Self::from_bus(Bus::with_model(cartridge, true))
    }

    fn from_bus(bus: Bus) -> Self {
        let cpu = if bus.color_frame().is_some() {
            Cpu::after_cgb_boot()
        } else {
            Cpu::after_boot(bus.cartridge().header.header_checksum)
        };
        Self { cpu, bus }
    }

    pub fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    pub fn bus(&self) -> &Bus {
        &self.bus
    }

    /// Append buffered stereo PCM to `out` without advancing the machine.
    pub fn drain_audio(&mut self, out: &mut Vec<i16>) {
        self.bus.drain_audio(out);
    }

    /// Last complete LCD frame. Reading it never advances the machine.
    /// The display goes white immediately when the ROM disables the LCD.
    pub fn frame(&self) -> &Frame {
        self.bus.frame()
    }

    /// Last complete BGR555 LCD frame (red in the low five bits), only on CGB.
    pub fn color_frame(&self) -> Option<&ColorFrame> {
        self.bus.color_frame()
    }

    /// Change a physical button between CPU steps without advancing time.
    pub fn set_button(&mut self, button: Button, pressed: bool) {
        self.bus.set_button(button, pressed);
    }

    /// Elapsed normal-speed M-cycles for host pacing, including DMA and STOP.
    pub fn base_m_cycles(&self) -> u64 {
        self.bus.base_m_cycles
    }

    /// Elapsed CPU M-cycles, counted at the currently selected speed.
    pub fn m_cycles(&self) -> u64 {
        self.bus.m_cycles
    }

    /// Execute one instruction, service one interrupt, wait while halted, or
    /// advance a pending GDMA block without fetching another instruction.
    /// A failed decode consumes the opcode fetch but restores PC.
    pub fn step(&mut self) -> Result<Step, UnsupportedOpcode> {
        self.step_with_serial(Default::default(), None)
    }

    /// Forget pre-connection clock edges when plugging in a cable.
    /// This does not cancel a transfer or change the serial registers.
    pub fn clear_link_timing(&mut self) {
        self.set_link_latch(None);
    }

    pub(crate) fn set_link_latch(&mut self, at: Option<u128>) {
        self.bus.serial.latched_at = at;
        // The next step derives this prediction from the current peer.
        self.bus.serial.external_edge = None;
    }

    pub(crate) fn step_with_serial(
        &mut self,
        input: crate::serial::Pins,
        external_edge: Option<u128>,
    ) -> Result<Step, UnsupportedOpcode> {
        self.bus.serial.input = input;
        self.bus.serial.external_edge = external_edge;
        let before = self.m_cycles();
        if !self.bus.continue_gdma() {
            self.cpu.step(&mut self.bus)?;
        }
        Ok(Step {
            m_cycles: self.m_cycles().wrapping_sub(before),
            frame_ready: std::mem::take(&mut self.bus.frame_ready),
            serial_start: self.bus.serial_start.take(),
            serial_bit: self.bus.serial_bit.take(),
        })
    }
}

// Keep the diagnostic output collector's WRAM access out of the public API.
#[cfg(test)]
#[path = "../tests/common/oam_bug.rs"]
mod oam_bug;

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(code: &[u8]) -> GameBoy {
        let mut bytes = vec![0; 0x8000];
        bytes[0x100..0x100 + code.len()].copy_from_slice(code);
        GameBoy::new(Cartridge::from_bytes(bytes).unwrap())
    }

    #[test]
    fn dmg_entry_jump_fetches_little_endian_target_and_waits_one_cycle() {
        let mut gb = machine(&[0xC3, 0x50, 0x01]);
        let cpu = gb.cpu();
        assert_eq!((cpu.pc, cpu.sp), (0x100, 0xFFFE));
        assert_eq!(
            (cpu.af(), cpu.bc(), cpu.de(), cpu.hl()),
            (0x0180, 0x0013, 0x00D8, 0x014D)
        );
        assert_eq!(gb.bus().read8(0xFFFF), 0);
        assert_eq!(gb.m_cycles(), 0);
        assert_eq!(gb.step().unwrap().m_cycles, 4);
        assert_eq!((gb.cpu().pc, gb.cpu().sp), (0x150, 0xFFFE));
        assert_eq!(gb.m_cycles(), 4);
        assert_eq!(gb.step().unwrap().m_cycles, 1); // NOP
        assert_eq!(gb.cpu().pc, 0x151);
    }

    #[test]
    fn flags_depend_on_header_checksum_and_ignore_unused_bits() {
        let mut cpu = Cpu::after_boot(1);
        assert_eq!(cpu.af(), 0x01B0);
        cpu.set_af(0x42FF);
        assert_eq!(cpu.af(), 0x42F0);
    }

    #[test]
    fn load_pairs_and_indirect_immediate() {
        let mut gb = machine(&[
            0x01, 0x34, 0x12, 0x11, 0x78, 0x56, 0x21, 0x00, 0xC0, 0x31, 0xFE, 0xDF, 0x36, 0xA5,
            0x7E,
        ]);
        for cycles in [3, 3, 3, 3, 3, 2] {
            assert_eq!(gb.step().unwrap().m_cycles, cycles);
        }
        let cpu = gb.cpu();
        assert_eq!(
            (cpu.bc(), cpu.de(), cpu.hl(), cpu.sp),
            (0x1234, 0x5678, 0xC000, 0xDFFE)
        );
        assert_eq!(gb.bus().read8(0xE000), 0xA5);
        assert_eq!(cpu.af(), 0xA580);
    }

    #[test]
    fn data_access_costs_one_cycle_more_than_fetches() {
        let mut gb = machine(&[
            0x3E, 0x53, 0xEA, 0x00, 0xC0, 0x3E, 0, 0xFA, 0x00, 0xE0, 0xE0, 0x01, 0xF0, 0x01, 0x3E,
            0x81, 0xE0, 0x02, 0,
        ]);
        for cycles in [2, 4, 2, 4, 3, 3, 2] {
            let step = gb.step().unwrap();
            assert_eq!(step.m_cycles, cycles);
            assert_eq!(step.serial_start, None);
        }
        let start = gb.step().unwrap();
        assert_eq!(
            (start.m_cycles, start.serial_start, start.serial_bit),
            (3, Some(0x53), None)
        );
        assert_eq!(gb.step().unwrap().serial_start, None);
        assert_eq!(gb.m_cycles(), 24);
    }

    #[test]
    fn compare_preserves_a_and_sets_subtraction_flags() {
        for (a, value, flags) in [(0, 0, 0xC0), (0x10, 1, 0x60), (0, 1, 0x70), (1, 0x10, 0x50)] {
            let mut gb = machine(&[0x3E, a, 0xFE, value]);
            gb.step().unwrap();
            assert_eq!(gb.step().unwrap().m_cycles, 2);
            assert_eq!(gb.cpu().af(), u16::from_be_bytes([a, flags]));
        }
    }

    #[test]
    fn conditional_jump_fetches_both_operands_even_when_not_taken() {
        for (opcode, flag) in [(0xC2, 0), (0xCA, 0x80), (0xD2, 0), (0xDA, 0x10)] {
            for taken in [true, false] {
                let mut gb = machine(&[opcode, 0x34, 0x12]);
                gb.cpu.set_af(if taken { flag } else { flag ^ 0x90 });
                let step = gb.step().unwrap();
                assert_eq!(step.m_cycles, if taken { 4 } else { 3 });
                assert_eq!(gb.cpu().pc, if taken { 0x1234 } else { 0x103 });
            }
        }
    }

    #[test]
    fn unsupported_opcode_is_not_a_nop_or_an_indirect_load() {
        for opcode in [0xD3, 0xDB, 0xED] {
            let mut gb = machine(&[opcode]);
            let cpu = *gb.cpu();
            assert_eq!(gb.step(), Err(UnsupportedOpcode { pc: 0x100, opcode }));
            assert_eq!(gb.cpu(), &cpu);
            assert_eq!(gb.m_cycles(), 1);
        }
    }
}
