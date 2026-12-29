use crate::apu::Apu;
use crate::cartridge::Cartridge;
use crate::cgb::{Cgb, ColorFrame};
use crate::dma::OamDma;
use crate::joypad::{Button, Joypad};
use crate::ppu::{Frame, OamAccess, Ppu, VBLANK};
use crate::serial::Serial;
use crate::timer::Timer;

const WRAM_SIZE: usize = 0x2000;
const IO_SIZE: usize = 0x80;
const HRAM_SIZE: usize = 0x7F;
const SERIAL_PERIOD_M: u64 = 128; // 4,194,304 T/s ÷ 8,192 bits/s ÷ 4 T/M

pub struct Bus {
    cartridge: Cartridge,
    wram: Box<[u8]>,
    cgb: Option<Cgb>,
    ppu: Ppu,
    apu: Apu,
    dma: OamDma,
    dma_bus: Option<(u16, u8)>,
    io_registers: [u8; IO_SIZE],
    hram: [u8; HRAM_SIZE],
    interrupt_enable: u8,
    interrupt_flags: u8,
    joypad: Joypad,
    timer: Timer,
    pub(crate) serial: Serial,
    pub(crate) m_cycles: u64,
    pub(crate) base_m_cycles: u64,
    pub(crate) frame_ready: bool,
    pub(crate) serial_start: Option<u8>,
    pub(crate) serial_bit: Option<bool>,
}

crate::state::fields!(Bus {
    cartridge, wram, ppu, apu, dma, dma_bus, io_registers, hram, interrupt_enable,
    interrupt_flags, joypad, timer, serial, m_cycles, base_m_cycles, frame_ready,
    serial_start, serial_bit; hardware: cgb
}, |b| b.interrupt_flags <= 0x1F
    && b.dma_bus.is_none_or(|(addr, _)| addr < 0xE000 && (addr as u8) < 0xA0)
    && match &b.cgb {
        None => b.base_m_cycles == b.m_cycles,
        Some(cgb) => {
            // Each double-speed CPU cycle advances the LCD by half a cycle.
            let half = u128::from(cgb.half_cycle);
            let base = u128::from(b.base_m_cycles);
            (base + half..=base * 2 + half).contains(&u128::from(b.m_cycles))
        }
    }
);

impl Bus {
    pub fn new(cartridge: Cartridge) -> Self {
        let color = matches!(cartridge.header.cgb_flag, 0x80 | 0xC0);
        Self::with_model(cartridge, color)
    }

    pub(crate) fn with_model(cartridge: Cartridge, color: bool) -> Self {
        Self {
            cartridge,
            wram: power_on_wram(if color { 0x8000 } else { WRAM_SIZE }),
            cgb: color.then(Cgb::after_boot),
            ppu: if color {
                Ppu::after_cgb_boot()
            } else {
                Ppu::after_boot()
            },
            apu: Apu::after_boot(color),
            dma: OamDma::after_boot(),
            dma_bus: None,
            io_registers: [0; IO_SIZE],
            hram: [0; HRAM_SIZE],
            interrupt_enable: 0,
            interrupt_flags: 1, // VBlank pending at DMG entry; IE and IME are off.
            joypad: Joypad::default(),
            timer: Timer::after_boot(),
            serial: Serial::default(),
            m_cycles: 0,
            base_m_cycles: 0,
            frame_ready: false,
            serial_start: None,
            serial_bit: None,
        }
    }

    /// Append pending 48 kHz interleaved left/right samples without advancing time.
    /// Only the newest 4096 stereo frames are retained if the host falls behind.
    pub fn drain_audio(&mut self, out: &mut Vec<i16>) {
        self.apu.drain_audio(out);
    }

    /// Inspect the cartridge for battery persistence and peripheral outputs.
    pub fn cartridge(&self) -> &Cartridge {
        &self.cartridge
    }

    pub(crate) fn frame(&self) -> &Frame {
        self.ppu.frame()
    }

    pub(crate) fn color_frame(&self) -> Option<&ColorFrame> {
        self.ppu.color_frame()
    }

    pub(crate) fn set_button(&mut self, button: Button, pressed: bool) {
        if self.joypad.set(button, pressed) {
            self.interrupt_flags |= 1 << 4;
        }
    }

    pub(crate) fn joypad_low(&self) -> bool {
        self.joypad.read() & 0x0F != 0x0F
    }

    pub(crate) fn stop_wait(&mut self) {
        // Keep host input polling and timeouts progressing while the DMG
        // oscillator (and thus the timer, LCD, DMA, and serial clock) is off.
        self.advance_time();
    }

    // Keep the half-cycle remainder across speed changes. Dividing the total
    // CPU time by the current speed would move host deadlines backwards.
    fn advance_time(&mut self) -> bool {
        self.m_cycles = self.m_cycles.wrapping_add(1);
        if let Some(cgb) = &mut self.cgb {
            if cgb.double_speed() {
                cgb.half_cycle = !cgb.half_cycle;
                if cgb.half_cycle {
                    return false;
                }
            }
        }
        self.base_m_cycles = self.base_m_cycles.wrapping_add(1);
        self.cartridge.tick(); // The RTC has its own crystal, even in STOP.
        true
    }

    /// Shared cable epoch in half base M-cycles, including any speed switches.
    pub(crate) fn link_time(&self) -> u128 {
        let half = self.cgb.as_ref().is_some_and(|cgb| cgb.half_cycle);
        u128::from(self.base_m_cycles) * 2 + u128::from(half)
    }

    pub(crate) fn next_serial_edge(&self) -> u128 {
        let period = if self.cgb.as_ref().is_some_and(Cgb::double_speed) {
            1
        } else {
            2
        };
        self.link_time() + u128::from(SERIAL_PERIOD_M - self.m_cycles % SERIAL_PERIOD_M) * period
    }

    pub(crate) fn switch_speed(&mut self) -> bool {
        if !self.cgb.as_ref().is_some_and(|cgb| cgb.key1 & 1 != 0) {
            return false;
        }
        self.write8(0xFF04, 0);
        // Approximate the switch pause as 2050 old-speed M-cycles. DIV is
        // held at zero; the LCD, audio sample clock and cartridge keep time.
        for _ in 0..2050 {
            if self.advance_time() {
                self.tick_lcd();
                self.apu.tick();
            }
        }
        if let Some(cgb) = &mut self.cgb {
            cgb.key1 ^= 0x81;
        }
        true
    }

    pub(crate) fn pending_interrupts(&self) -> u8 {
        self.interrupt_enable & self.interrupt_flags
    }

    pub(crate) fn acknowledge(&mut self, mask: u8) {
        self.interrupt_flags &= !mask;
    }

    // The 16-bit increment/decrement unit (IDU) drives the old address even
    // during an internal cycle. The full FE page selects OAM, including FEA0–FF.
    fn oam_conflict(&mut self, addr: u16, access: OamAccess) {
        if addr >> 8 == 0xFE && self.dma_bus.is_none() {
            self.ppu.oam_conflict(access);
        }
    }

    pub(crate) fn idle_inc_dec(&mut self, addr: u16) {
        self.idle();
        self.oam_conflict(addr, OamAccess::Write);
    }

    // Only CPU accesses and internal wait cycles advance time, never inspection.
    pub(crate) fn cpu_read(&mut self, addr: u16) -> u8 {
        self.read_cycle(addr, OamAccess::Read)
    }

    pub(crate) fn cpu_read_inc_dec(&mut self, addr: u16) -> u8 {
        self.read_cycle(addr, OamAccess::ReadIncDec)
    }

    fn read_cycle(&mut self, addr: u16, access: OamAccess) -> u8 {
        self.idle();
        self.oam_conflict(addr, access);
        match addr {
            0x8000..=0x9FFF | 0xFE00..=0xFE9F | 0xFF41 => self
                .dma_conflict(addr)
                .unwrap_or_else(|| self.ppu.sample_read(addr)),
            _ => self.read8(addr),
        }
    }

    pub(crate) fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr == 0xFF07 {
            // TAC gates the divider during the write cycle, not after it.
            self.advance(Some(value));
        } else {
            // A simultaneous IDU write has the same effect as the write alone.
            self.idle();
            self.oam_conflict(addr, OamAccess::Write);
            if matches!(addr, 0x8000..=0x9FFF | 0xFE00..=0xFE9F) {
                if self.dma_conflict(addr).is_none() {
                    self.interrupt_flags |= self.ppu.sample_write(addr, value);
                }
            } else {
                self.write8(addr, value);
            }
        }
    }

    pub(crate) fn idle(&mut self) {
        self.advance(None);
    }

    fn advance(&mut self, tac_write: Option<u8>) {
        let hdma = self.cgb.as_ref().is_some_and(Cgb::hblank_dma) && !self.ppu.hblank();
        self.tick(tac_write);
        if hdma && self.ppu.hblank() {
            self.transfer_blocks(1);
        }
    }

    pub(crate) fn halt_wait(&mut self) {
        self.tick(None); // HALT pauses HBlank DMA, not the LCD or timer.
    }

    pub(crate) fn continue_gdma(&mut self) -> bool {
        if !self.cgb.as_ref().is_some_and(Cgb::general_dma) {
            return false;
        }
        self.transfer_blocks(1);
        true
    }

    fn transfer_blocks(&mut self, count: u8) {
        for _ in 0..count {
            let Some((source, destination)) = self.cgb.as_mut().and_then(Cgb::next_block) else {
                break;
            };
            // Two bytes per four LCD dots, independent of CPU speed. DMA
            // bypasses the CPU's VRAM port; VBK selects the destination bank.
            let double = self.cgb.as_ref().is_some_and(Cgb::double_speed);
            for i in 0..16 {
                let byte = match source + i {
                    addr @ (0..=0x7FFF | 0xA000..=0xDFFF) => self.read_mapped(addr),
                    _ => 0xFF,
                };
                self.ppu.write_vram(destination + i, byte);
                if double || i % 2 == 1 {
                    self.tick(None);
                }
            }
        }
    }

    fn tick_lcd(&mut self) {
        let lcd_requests = self.ppu.tick();
        self.interrupt_flags |= lcd_requests;
        // Latch the edge across the whole CPU step, independently of IE and IF.
        self.frame_ready |= lcd_requests & VBLANK != 0;
    }

    fn div_apu(&self) -> bool {
        let mask = if self.cgb.as_ref().is_some_and(Cgb::double_speed) {
            0x20
        } else {
            0x10
        };
        self.timer.read(0xFF04) & mask != 0
    }

    fn tick(&mut self, tac_write: Option<u8>) {
        let base = self.advance_time();
        if base {
            self.tick_lcd();
        }
        self.dma_bus = self.dma.tick().map(|source| {
            let byte = self.read_mapped(source);
            self.ppu.dma_write(source as u8, byte);
            (source, byte)
        });
        let div = self.div_apu();
        if self.timer.tick(tac_write) {
            self.interrupt_flags |= 1 << 2;
        }
        if base {
            self.apu.tick();
        }
        if div && !self.div_apu() {
            self.apu.clock_sequencer();
        }
        // Start the free-running divider at our post-boot epoch. Its hardware
        // boot phase is not calibrated yet. Linked machines share this epoch.
        let edge =
            if self.m_cycles.is_multiple_of(SERIAL_PERIOD_M) && self.serial.uses_internal_clock() {
                Some(self.link_time())
            } else {
                self.serial
                    .external_edge
                    .filter(|&at| at <= self.link_time())
            };
        if edge.is_some_and(|at| self.serial.sample_clock(at)) {
            self.serial_bit = Some(self.serial.latched.data);
            if self.serial.shift_in(self.serial.input.data) {
                self.interrupt_flags |= 1 << 3;
            }
        }
    }

    // OAM is inaccessible during a transfer. On the occupied source bus
    // the CPU sees the DMA byte. DMG WRAM and cartridge share a bus; VRAM
    // is separate (mooneye call_timing fetches from WRAM during VRAM DMA).
    fn dma_conflict(&self, addr: u16) -> Option<u8> {
        let (source, byte) = self.dma_bus?;
        let vram = 0x8000..=0x9FFF;
        match addr {
            0xFE00..=0xFE9F => Some(0xFF),
            // CGB has distinct cartridge and work RAM buses.
            _ if self.cgb.is_some() && (addr >= 0xC000) != (source >= 0xC000) => None,
            0x0000..=0xFDFF if vram.contains(&addr) == vram.contains(&source) => Some(byte),
            _ => None,
        }
    }

    pub fn read8(&self, addr: u16) -> u8 {
        self.dma_conflict(addr)
            .unwrap_or_else(|| self.read_mapped(addr))
    }

    fn read_mapped(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7FFF => self.cartridge.read_rom(addr),
            0xA000..=0xBFFF => self.cartridge.read_ram(addr),
            0xC000..=0xFDFF => self.wram[self.wram_index(addr)],
            0x8000..=0x9FFF
            | 0xFE00..=0xFE9F
            | 0xFF40..=0xFF45
            | 0xFF47..=0xFF4B
            | 0xFF4F
            | 0xFF68..=0xFF6C => self.ppu.read(addr),
            0xFEA0..=0xFEFF => 0xFF,
            0xFF00 => self.joypad.read(),
            0xFF01 => self.serial.data(),
            0xFF02 => self.serial.control(),
            0xFF04..=0xFF07 => self.timer.read(addr),
            0xFF0F => self.interrupt_flags | 0xE0,
            0xFF10..=0xFF3F => self.apu.read(addr),
            0xFF46 => self.dma.page(),
            0xFF4D | 0xFF51..=0xFF55 | 0xFF70 => {
                self.cgb.as_ref().map_or(0xFF, |cgb| cgb.read(addr))
            }
            0xFF03..=0xFF7F => self.io_registers[io_index(addr)],
            0xFF80..=0xFFFE => self.hram[hram_index(addr)],
            0xFFFF => self.interrupt_enable,
        }
    }

    pub fn write8(&mut self, addr: u16, value: u8) {
        if self.dma_conflict(addr).is_some() {
            return;
        }
        match addr {
            0x0000..=0x7FFF => self.cartridge.write_rom(addr, value),
            0xA000..=0xBFFF => self.cartridge.write_ram(addr, value),
            0xC000..=0xFDFF => self.wram[self.wram_index(addr)] = value,
            0x8000..=0x9FFF
            | 0xFE00..=0xFE9F
            | 0xFF40..=0xFF45
            | 0xFF47..=0xFF4B
            | 0xFF4F
            | 0xFF68..=0xFF6C => {
                self.interrupt_flags |= self.ppu.write(addr, value);
            }
            0xFEA0..=0xFEFF => {}
            0xFF00 => {
                if self.joypad.write(value) {
                    self.interrupt_flags |= 1 << 4;
                }
            }
            0xFF01 => self.serial.set_data(value),
            0xFF02 => {
                self.serial.set_control(value);
                if self.serial.uses_internal_clock() {
                    self.serial_start = Some(self.serial.data());
                }
            }
            0xFF04..=0xFF07 => {
                // Resetting DIV can also produce a falling edge on DIV-APU.
                if addr == 0xFF04 && self.div_apu() {
                    self.apu.clock_sequencer();
                }
                self.timer.write(addr, value);
            }
            0xFF0F => self.interrupt_flags = value & 0x1F,
            0xFF10..=0xFF3F => self.apu.write(addr, value),
            0xFF46 => self.dma.start(value),
            0xFF4D | 0xFF51..=0xFF55 | 0xFF70 => {
                if let Some(cgb) = &mut self.cgb {
                    let blocks = cgb.write(addr, value, self.ppu.enabled(), self.ppu.hblank());
                    // A whole GDMA can span eight serial edges. While the port
                    // is active, yield after one 8-base-cycle block so the peer
                    // can supply its next bit before the CPU resumes.
                    self.transfer_blocks(if self.serial.active() {
                        blocks.min(1)
                    } else {
                        blocks
                    });
                }
            }
            0xFF03..=0xFF7F => self.io_registers[io_index(addr)] = value,
            0xFF80..=0xFFFE => self.hram[hram_index(addr)] = value,
            0xFFFF => self.interrupt_enable = value,
        }
    }

    fn wram_index(&self, addr: u16) -> usize {
        // A13 is ignored in the echo. SVBK=0 aliases bank 1.
        let bank = if addr & 0x1000 == 0 {
            0
        } else {
            self.cgb.as_ref().map_or(1, |cgb| cgb.svbk.max(1))
        };
        usize::from(bank) * 0x1000 + usize::from(addr & 0xFFF)
    }
}

fn io_index(addr: u16) -> usize {
    usize::from(addr - 0xFF00)
}

// The boot ROM does not clear work RAM. Cold cells differ across consoles;
// use a reproducible nonuniform pattern instead of promising zero-filled RAM.
// In particular, an all-zero seed can lock games' feedback shift registers.
fn power_on_wram(len: usize) -> Box<[u8]> {
    let mut ram = vec![0; len];
    let mut state = 0xACE1u16;
    for byte in &mut ram {
        state = (state >> 1) ^ (0u16.wrapping_sub(state & 1) & 0xB400);
        *byte = state as u8;
    }
    ram.into_boxed_slice()
}

fn hram_index(addr: u16) -> usize {
    usize::from(addr - 0xFF80)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> Bus {
        let mut rom = vec![0; 0x8000];
        rom[0x0000] = 0xAA;
        rom[0x7FFF] = 0xBB;
        Bus::new(Cartridge::from_bytes(rom).expect("valid ROM-only cartridge"))
    }

    #[test]
    fn delegates_rom_reads_and_writes_to_cartridge() {
        let mut bus = bus();

        assert_eq!(bus.read8(0x0000), 0xAA);
        assert_eq!(bus.read8(0x7FFF), 0xBB);
        bus.write8(0x0000, 0x99);
        assert_eq!(bus.read8(0x0000), 0xAA);
    }

    #[test]
    fn cold_ram_provides_repeatable_nonzero_seed_after_partial_initialization() {
        let mut first = bus();
        let second = bus();
        for address in 0xC003..=0xDFFF {
            first.write8(address, 0);
        }
        let seed = [0xC000, 0xC001, 0xC002].map(|addr| first.read8(addr));
        assert_ne!(seed, [0; 3]);
        assert_eq!(
            seed,
            [0xC000, 0xC001, 0xC002].map(|addr| second.read8(addr))
        );
        assert_eq!(seed, [0xE000, 0xE001, 0xE002].map(|addr| first.read8(addr)));
        assert_eq!(first.read8(0xC003), 0);
    }

    #[test]
    fn mirrors_wram_and_echo_ram() {
        let mut bus = bus();

        bus.write8(0xC000, 0x12);
        assert_eq!(bus.read8(0xE000), 0x12);

        bus.write8(0xE000, 0x34);
        assert_eq!(bus.read8(0xC000), 0x34);
    }

    #[test]
    fn unusable_range_reads_ff_and_ignores_writes() {
        let mut bus = bus();

        bus.write8(0xFEA0, 0x12);
        bus.write8(0xFEFF, 0x34);

        assert_eq!(bus.read8(0xFEA0), 0xFF);
        assert_eq!(bus.read8(0xFEFF), 0xFF);
    }

    #[test]
    fn oam_range_is_writable_with_lcd_off() {
        let mut bus = bus();
        bus.write8(0xFF40, 0);

        bus.write8(0xFE00, 0x12);
        bus.write8(0xFE9F, 0x34);

        assert_eq!(bus.read8(0xFE00), 0x12);
        assert_eq!(bus.read8(0xFE9F), 0x34);
    }

    #[test]
    fn io_hram_and_ie_are_writable() {
        let mut bus = bus();

        bus.write8(0xFF03, 0x12);
        bus.write8(0xFF80, 0x34);
        bus.write8(0xFFFF, 0x56);

        assert_eq!(bus.read8(0xFF03), 0x12);
        assert_eq!(bus.read8(0xFF80), 0x34);
        assert_eq!(bus.read8(0xFFFF), 0x56);
    }

    #[test]
    fn serial_uses_shared_clock_and_requests_interrupt_only_at_completion() {
        let mut bus = bus();
        bus.write8(0xFF0F, 0x04);
        for _ in 0..127 {
            bus.idle();
        }
        bus.write8(0xFF01, 0xA5);
        bus.write8(0xFF02, 0x81);
        assert_eq!(bus.serial_start.take(), Some(0xA5));
        assert_eq!(bus.read8(0xFF01), 0xA5);
        bus.idle();
        assert_eq!(bus.serial_bit.take(), Some(true));
        assert_eq!(bus.read8(0xFF01), 0x4B);
        for _ in 129..1024 {
            bus.idle();
        }
        assert_eq!(bus.read8(0xFF02), 0xFF);
        assert_eq!(bus.read8(0xFF0F), 0xE4);
        bus.idle();
        assert_eq!(bus.read8(0xFF01), 0xFF);
        assert_eq!(bus.read8(0xFF02), 0x7F);
        assert_eq!(bus.read8(0xFF0F), 0xEC);
    }

    #[test]
    fn cpu_accesses_and_idle_share_one_timer_clock_and_do_not_gate_if_on_ie() {
        let mut bus = bus();
        bus.write8(0xFF0F, 0xE8);
        bus.write8(0xFF04, 1);
        bus.write8(0xFF05, 0xFF);
        bus.write8(0xFF06, 0x12);
        bus.write8(0xFF07, 5);
        bus.cpu_read(0x0100);
        bus.cpu_write(0xC000, 0);
        bus.idle();
        assert_eq!(bus.read8(0xFF05), 0xFF);
        assert_eq!(bus.cpu_read(0xFF05), 0);
        assert_eq!(bus.read8(0xFF0F), 0xE8);
        bus.idle();
        assert_eq!(bus.read8(0xFF05), 0x12);
        assert_eq!(bus.read8(0xFF0F), 0xEC);
        assert_eq!(bus.pending_interrupts(), 0);
        bus.write8(0xFFFF, 0xE4);
        assert_eq!(bus.pending_interrupts(), 4);
        assert_eq!(bus.m_cycles, 5);
    }

    #[test]
    fn external_clock_does_not_advance_on_cpu_accesses() {
        let mut bus = bus();
        bus.cpu_write(0xFF01, 0x5A);
        bus.cpu_write(0xFF02, 0x80);
        for _ in 0..2048 {
            assert_eq!(bus.cpu_read(0xFF01), 0x5A);
        }
        assert_eq!(bus.read8(0xFF02), 0xFE);
        assert_eq!(bus.read8(0xFF0F) & 8, 0);
        assert_eq!((bus.serial_start, bus.serial_bit), (None, None));
    }

    #[test]
    fn cpu_ports_are_open_before_the_first_transfer_after_lcd_enable() {
        let mut bus = bus();
        bus.write8(0xFF40, 0);
        bus.write8(0xFF41, 0x28);
        bus.cpu_write(0xFF40, 0x91);
        bus.cpu_write(0x8000, 0x34);
        bus.cpu_write(0xFE00, 0x56);
        assert_eq!(bus.cpu_read(0xFE00), 0x56);
        assert_eq!(bus.read8(0xFF41) & 3, 0);
        assert_eq!(bus.read8(0xFF0F) & 2, 0);
        for _ in 3..18 {
            bus.idle();
        }
        assert_eq!(bus.cpu_read(0x8000), 0x34);
        assert_eq!(bus.cpu_read(0x8000), 0xFF); // Crossed dot 78.
        assert_eq!(bus.cpu_read(0xFE00), 0xFF);
        bus.cpu_write(0x8000, 0x78);
        bus.cpu_write(0xFE00, 0x9A);
        for _ in 23..62 {
            bus.idle();
        }
        assert_eq!(bus.cpu_read(0x8000), 0x34); // Crossed dot 250.
        assert_eq!(bus.read8(0xFF0F) & 2, 2);
        assert_eq!(bus.cpu_read(0xFE00), 0x56);
        bus.cpu_write(0xFE00, 0xBC);
        assert_eq!(bus.cpu_read(0xFE00), 0xBC);
        for _ in 66..112 {
            bus.idle();
        }
        assert_eq!(bus.read8(0xFF44), 0);
        assert_eq!(bus.cpu_read(0xFF41) & 7, 0); // LY changes before mode 2.
        assert_eq!(bus.read8(0xFF44), 1);
        assert_eq!(bus.cpu_read(0xFF41) & 7, 2);
    }

    #[test]
    fn only_dmg_cpu_bus_activity_corrupts_the_scanned_oam_row() {
        for color in [false, true] {
            for (addr, write, first) in [(0xFE98, false, 0xEC), (0xFEFF, true, 0xE8)] {
                let mut bus = Bus::with_model(bus().cartridge, color);
                // Seed rows 0 and 1 without restarting the LCD (the two
                // models have different startup lines).
                bus.ppu.dma_write(0, 0xCC);
                bus.ppu.dma_write(4, 0xAA);
                bus.ppu.dma_write(8, 0xF0);
                // Debugger reads have no time or corruption side effects.
                assert_eq!(bus.read8(addr), 0xFF);
                if write {
                    bus.cpu_write(addr, 0x12);
                } else {
                    assert_eq!(bus.cpu_read(addr), 0xFF);
                }
                bus.write8(0xFF40, 0);
                assert_eq!(bus.read8(0xFE08), if color { 0xF0 } else { first });
                assert_eq!(bus.read8(0xFE0C), if color { 0 } else { 0xAA });
            }
        }
    }

    #[test]
    fn cpu_reads_and_writes_have_distinct_windows_at_regular_mode_edges() {
        // M-cycle relative to line 1; the CPU write strobe can still get
        // through at the instant a port closes to reads.
        for (cycle, oam_read, oam_write, vram_read, vram_write) in [
            (0, false, true, true, true),
            (1, false, false, true, true),
            (19, false, false, true, true),
            (20, false, true, false, true),
            (21, false, false, false, false),
            (63, false, false, false, false),
            (64, true, true, true, true),
        ] {
            for (addr, read, write) in [
                (0xFE00, oam_read, oam_write),
                (0x8000, vram_read, vram_write),
            ] {
                let mut bus = bus();
                bus.write8(0xFF40, 0);
                bus.write8(addr, 0x12);
                bus.write8(0xFF40, 0x91);
                for _ in 1..113 + cycle {
                    bus.idle();
                }
                assert_eq!(
                    bus.cpu_read(addr),
                    if read { 0x12 } else { 0xFF },
                    "read {addr:04X} at {cycle}"
                );
                for _ in 1..114 {
                    bus.idle();
                }
                bus.cpu_write(addr, 0x34);
                bus.write8(0xFF40, 0);
                assert_eq!(
                    bus.read8(addr),
                    if write { 0x34 } else { 0x12 },
                    "write {addr:04X} at {cycle}"
                );
            }
        }
    }

    #[test]
    fn dma_copies_one_byte_per_cycle_and_releases_oam_after_the_last_byte() {
        let mut bus = bus();
        bus.write8(0xFF40, 0);
        for i in 0..160 {
            bus.write8(0xC000 + i, i as u8 + 1);
        }
        bus.cpu_write(0xFF46, 0xC0);
        assert_eq!(bus.read8(0xFF46), 0xC0);
        assert_eq!(bus.cpu_read(0xFE00), 0); // Start delay.
        assert_eq!(bus.cpu_read(0xFE00), 0xFF);
        assert_eq!(bus.cpu_read(0x0000), 2); // Same bus as WRAM.
        bus.cpu_write(0xC005, 0);
        bus.cpu_write(0xFE00, 0);
        bus.cpu_write(0xFF80, 0xAB);
        assert_eq!(bus.cpu_read(0xFF80), 0xAB);
        for _ in 6..160 {
            bus.idle();
        }
        assert_eq!(bus.m_cycles, 162);
        assert_eq!(bus.read8(0xFE9F), 0xFF);
        assert_eq!(bus.cpu_read(0xFE9F), 160);
        assert_eq!(bus.read8(0xC005), 6);
        for i in 0..160 {
            assert_eq!(bus.read8(0xFE00 + i), i as u8 + 1);
        }
    }

    #[test]
    fn vblank_and_stat_merge_with_pending_requests_and_do_not_repeat() {
        let mut bus = bus();
        bus.write8(0xFF0F, 0x0C);
        bus.write8(0xFF41, 0x10);
        for _ in 1..(144 * 114) {
            bus.idle();
        }
        assert_eq!(bus.read8(0xFF0F), 0xEC);
        bus.idle();
        assert_eq!(bus.read8(0xFF44), 144);
        assert_eq!(bus.read8(0xFF0F), 0xEF);
        bus.write8(0xFF0F, 0);
        bus.idle();
        assert_eq!(bus.read8(0xFF0F), 0xE0);
        bus.write8(0xFF41, 0x40);
        bus.write8(0xFF45, 144);
        assert_eq!(bus.read8(0xFF0F), 0xE2);
    }

    #[test]
    fn joypad_edges_merge_into_if_even_when_ie_is_clear() {
        let mut bus = bus();
        bus.write8(0xFF00, 0x30);
        bus.write8(0xFF0F, 4);
        bus.set_button(Button::A, true);
        assert_eq!(bus.read8(0xFF0F), 0xE4);
        bus.write8(0xFF00, 0x10);
        assert_eq!(bus.read8(0xFF00), 0xDE);
        assert_eq!(bus.read8(0xFF0F), 0xF4);
        bus.write8(0xFF0F, 0);
        bus.set_button(Button::A, true);
        bus.set_button(Button::A, false);
        assert_eq!(bus.read8(0xFF0F), 0xE0);
        bus.set_button(Button::A, true);
        assert_eq!(bus.read8(0xFF0F), 0xF0);
        assert_eq!(bus.m_cycles, 0);
    }

    #[test]
    fn dmg_does_not_latch_cgb_speed_switch_writes() {
        let mut bus = bus();
        assert_eq!(bus.read8(0xFF4D), 0xFF);
        bus.cpu_write(0xFF4D, 1);
        assert_eq!(bus.cpu_read(0xFF4D), 0xFF);
    }

    #[test]
    fn rom_only_has_no_external_ram() {
        let mut bus = bus();
        bus.write8(0xA000, 0x34);
        assert_eq!(bus.read8(0xA000), 0xFF);
    }
}
