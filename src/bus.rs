use crate::apu::Apu;
use crate::cartridge::Cartridge;
use crate::dma::OamDma;
use crate::joypad::{Button, Joypad};
use crate::ppu::{Frame, Ppu, VBLANK};
use crate::serial::Serial;
use crate::timer::Timer;

const WRAM_SIZE: usize = 0x2000;
const IO_SIZE: usize = 0x80;
const HRAM_SIZE: usize = 0x7F;
pub(crate) const SERIAL_PERIOD_M: u64 = 128; // 4,194,304 T/s ÷ 8,192 bits/s ÷ 4 T/M

pub struct Bus {
    cartridge: Cartridge,
    wram: [u8; WRAM_SIZE],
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
    pub(crate) frame_ready: bool,
    pub(crate) serial_start: Option<u8>,
    pub(crate) serial_bit: Option<bool>,
}

impl Bus {
    pub fn new(cartridge: Cartridge) -> Self {
        Self {
            cartridge,
            wram: [0; WRAM_SIZE],
            ppu: Ppu::after_boot(),
            apu: Apu::after_boot(),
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
        self.m_cycles = self.m_cycles.wrapping_add(1);
        self.cartridge.tick(); // The RTC has its own crystal.
    }

    pub(crate) fn pending_interrupts(&self) -> u8 {
        self.interrupt_enable & self.interrupt_flags
    }

    pub(crate) fn acknowledge(&mut self, mask: u8) {
        self.interrupt_flags &= !mask;
    }

    // Only CPU accesses and internal wait cycles advance time, never inspection.
    pub(crate) fn cpu_read(&mut self, addr: u16) -> u8 {
        self.idle();
        match addr {
            0xFE00..=0xFE9F | 0xFF41 => self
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
            self.idle();
            self.write8(addr, value);
        }
    }

    pub(crate) fn idle(&mut self) {
        self.advance(None);
    }

    fn advance(&mut self, tac_write: Option<u8>) {
        self.m_cycles = self.m_cycles.wrapping_add(1);
        self.cartridge.tick();
        let lcd_requests = self.ppu.tick();
        self.interrupt_flags |= lcd_requests;
        // Latch the edge across the whole CPU step, independently of IE and IF.
        self.frame_ready |= lcd_requests & VBLANK != 0;
        self.dma_bus = self.dma.tick().map(|source| {
            let byte = self.read_mapped(source);
            self.ppu.dma_write(source as u8, byte);
            (source, byte)
        });
        let div = self.timer.read(0xFF04);
        if self.timer.tick(tac_write) {
            self.interrupt_flags |= 1 << 2;
        }
        self.apu.tick();
        if div & 0x10 != 0 && self.timer.read(0xFF04) & 0x10 == 0 {
            self.apu.clock_sequencer();
        }
        // Start the free-running divider at our post-boot epoch. Its hardware
        // boot phase is not calibrated yet. Linked machines share this epoch.
        if self.m_cycles.is_multiple_of(SERIAL_PERIOD_M) && self.serial.sample_clock() {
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
            0xC000..=0xDFFF => self.wram[wram_index(addr)],
            0xE000..=0xFDFF => self.wram[echo_wram_index(addr)],
            0x8000..=0x9FFF | 0xFE00..=0xFE9F | 0xFF40..=0xFF45 | 0xFF47..=0xFF4B => {
                self.ppu.read(addr)
            }
            0xFEA0..=0xFEFF => 0xFF,
            0xFF00 => self.joypad.read(),
            0xFF01 => self.serial.data(),
            0xFF02 => self.serial.control(),
            0xFF04..=0xFF07 => self.timer.read(addr),
            0xFF0F => self.interrupt_flags | 0xE0,
            0xFF10..=0xFF3F => self.apu.read(addr),
            0xFF46 => self.dma.page(),
            0xFF4D => 0xFF, // KEY1 (CPU speed switch) exists only on CGB.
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
            0xC000..=0xDFFF => self.wram[wram_index(addr)] = value,
            0xE000..=0xFDFF => self.wram[echo_wram_index(addr)] = value,
            0x8000..=0x9FFF | 0xFE00..=0xFE9F | 0xFF40..=0xFF45 | 0xFF47..=0xFF4B => {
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
                if addr == 0xFF04 && self.timer.read(addr) & 0x10 != 0 {
                    self.apu.clock_sequencer();
                }
                self.timer.write(addr, value);
            }
            0xFF0F => self.interrupt_flags = value & 0x1F,
            0xFF10..=0xFF3F => self.apu.write(addr, value),
            0xFF46 => self.dma.start(value),
            0xFF4D => {}
            0xFF03..=0xFF7F => self.io_registers[io_index(addr)] = value,
            0xFF80..=0xFFFE => self.hram[hram_index(addr)] = value,
            0xFFFF => self.interrupt_enable = value,
        }
    }
}

fn wram_index(addr: u16) -> usize {
    usize::from(addr - 0xC000)
}

fn echo_wram_index(addr: u16) -> usize {
    usize::from(addr - 0xE000) % WRAM_SIZE
}

fn io_index(addr: u16) -> usize {
    usize::from(addr - 0xFF00)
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
    fn cpu_access_is_decided_at_the_end_of_its_bus_cycle() {
        let mut bus = bus();
        bus.write8(0xFF40, 0);
        bus.write8(0xFE00, 0x12);
        bus.write8(0xFF40, 0x91);
        bus.cpu_write(0x8000, 0x34); // Mode 2: VRAM only.
        bus.cpu_write(0xFE00, 0x56);
        assert_eq!(bus.cpu_read(0xFE00), 0xFF);
        for _ in 3..18 {
            bus.idle();
        }
        assert_eq!(bus.cpu_read(0x8000), 0x34);
        assert_eq!(bus.cpu_read(0x8000), 0xFF); // Dot 80 enters mode 3.
        assert_eq!(bus.cpu_read(0xFE00), 0xFF);
        bus.cpu_write(0x8000, 0x78);
        bus.cpu_write(0xFE00, 0x9A);
        for _ in 23..62 {
            bus.idle();
        }
        assert_eq!(bus.cpu_read(0x8000), 0x34); // Dot 252 enters HBlank.
        assert_eq!(bus.cpu_read(0xFE00), 0x12);
        bus.cpu_write(0xFE00, 0xBC);
        assert_eq!(bus.cpu_read(0xFE00), 0xBC);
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
