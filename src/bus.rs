use crate::cartridge::Cartridge;
use crate::serial::Serial;
use crate::timer::Timer;

const WRAM_SIZE: usize = 0x2000;
const OAM_SIZE: usize = 0xA0;
const IO_SIZE: usize = 0x80;
const HRAM_SIZE: usize = 0x7F;
const SERIAL_PERIOD_M: u64 = 128; // 4,194,304 T/s ÷ 8,192 bits/s ÷ 4 T/M

pub struct Bus {
    cartridge: Cartridge,
    wram: [u8; WRAM_SIZE],
    oam: [u8; OAM_SIZE],
    io_registers: [u8; IO_SIZE],
    hram: [u8; HRAM_SIZE],
    interrupt_enable: u8,
    interrupt_flags: u8,
    timer: Timer,
    serial: Serial,
    pub(crate) m_cycles: u64,
    pub(crate) serial_start: Option<u8>,
    pub(crate) serial_bit: Option<bool>,
}

impl Bus {
    pub fn new(cartridge: Cartridge) -> Self {
        Self {
            cartridge,
            wram: [0; WRAM_SIZE],
            oam: [0; OAM_SIZE],
            io_registers: [0; IO_SIZE],
            hram: [0; HRAM_SIZE],
            interrupt_enable: 0,
            interrupt_flags: 1, // VBlank pending at DMG entry; IE and IME are off.
            timer: Timer::after_boot(),
            serial: Serial::default(),
            m_cycles: 0,
            serial_start: None,
            serial_bit: None,
        }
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
        self.read8(addr)
    }

    pub(crate) fn cpu_write(&mut self, addr: u16, value: u8) {
        self.idle();
        self.write8(addr, value);
    }

    pub(crate) fn idle(&mut self) {
        self.m_cycles = self.m_cycles.wrapping_add(1);
        if self.timer.tick() {
            self.interrupt_flags |= 1 << 2;
        }
        // Start the free-running divider at our post-boot epoch. Its hardware
        // boot phase is not calibrated yet. An unplugged input is pulled high.
        if self.m_cycles.is_multiple_of(SERIAL_PERIOD_M) && self.serial.uses_internal_clock() {
            self.serial_bit = Some(self.serial.out_bit());
            if self.serial.shift_in(true) {
                self.interrupt_flags |= 1 << 3;
            }
        }
    }

    pub fn read8(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x7FFF => self.cartridge.read_rom(addr),
            0xC000..=0xDFFF => self.wram[wram_index(addr)],
            0xE000..=0xFDFF => self.wram[echo_wram_index(addr)],
            0xFE00..=0xFE9F => self.oam[oam_index(addr)],
            0xFEA0..=0xFEFF => 0xFF,
            0xFF01 => self.serial.data(),
            0xFF02 => self.serial.control(),
            0xFF04..=0xFF07 => self.timer.read(addr),
            0xFF0F => self.interrupt_flags | 0xE0,
            0xFF00..=0xFF7F => self.io_registers[io_index(addr)],
            0xFF80..=0xFFFE => self.hram[hram_index(addr)],
            0xFFFF => self.interrupt_enable,
            _ => 0xFF,
        }
    }

    pub fn write8(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x7FFF => self.cartridge.write_rom(addr, value),
            0xC000..=0xDFFF => self.wram[wram_index(addr)] = value,
            0xE000..=0xFDFF => self.wram[echo_wram_index(addr)] = value,
            0xFE00..=0xFE9F => self.oam[oam_index(addr)] = value,
            0xFEA0..=0xFEFF => {}
            0xFF01 => self.serial.set_data(value),
            0xFF02 => {
                self.serial.set_control(value);
                if self.serial.uses_internal_clock() {
                    self.serial_start = Some(self.serial.data());
                }
            }
            0xFF04..=0xFF07 => self.timer.write(addr, value),
            0xFF0F => self.interrupt_flags = value & 0x1F,
            0xFF00..=0xFF7F => self.io_registers[io_index(addr)] = value,
            0xFF80..=0xFFFE => self.hram[hram_index(addr)] = value,
            0xFFFF => self.interrupt_enable = value,
            _ => {}
        }
    }
}

fn wram_index(addr: u16) -> usize {
    usize::from(addr - 0xC000)
}

fn echo_wram_index(addr: u16) -> usize {
    usize::from(addr - 0xE000) % WRAM_SIZE
}

fn oam_index(addr: u16) -> usize {
    usize::from(addr - 0xFE00)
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
    fn oam_placeholder_range_is_writable() {
        let mut bus = bus();

        bus.write8(0xFE00, 0x12);
        bus.write8(0xFE9F, 0x34);

        assert_eq!(bus.read8(0xFE00), 0x12);
        assert_eq!(bus.read8(0xFE9F), 0x34);
    }

    #[test]
    fn io_hram_and_ie_are_writable() {
        let mut bus = bus();

        bus.write8(0xFF00, 0x12);
        bus.write8(0xFF80, 0x34);
        bus.write8(0xFFFF, 0x56);

        assert_eq!(bus.read8(0xFF00), 0x12);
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
    fn unmapped_ranges_read_ff_and_ignore_writes() {
        let mut bus = bus();

        bus.write8(0x8000, 0x12);
        bus.write8(0xA000, 0x34);

        assert_eq!(bus.read8(0x8000), 0xFF);
        assert_eq!(bus.read8(0xA000), 0xFF);
    }
}
