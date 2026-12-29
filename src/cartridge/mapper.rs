use super::{camera::Camera, CartridgeError, CartridgeHeader, CartridgeType, Rtc, LOGO_RANGE};

const ROM_BANK: usize = 0x4000;
const RAM_BANK: usize = 0x2000;

/// Registers are separate from the header: the latter describes the board,
/// not the two ROM windows and the RAM window currently wired to the CPU.
#[derive(Debug, Clone)]
pub(super) struct Mapper {
    banks: Banks,
    rom_mask: usize,
    pub(super) ram: Vec<u8>,
    pub(super) rtc: Option<Rtc>,
    ram_enabled: bool,
}

#[derive(Debug, Clone)]
enum Banks {
    Fixed,
    Mbc1 {
        low: u8,
        high: u8,
        advanced: bool,
        shift: u8,
    },
    Mbc2 {
        rom: u8,
    },
    Mbc3 {
        rom: u8,
        select: u8,
    },
    Mbc5 {
        rom: u16,
        ram: u8,
        motor: Option<bool>,
    },
    Camera {
        rom: u8,
        select: u8,
        camera: Box<Camera>,
    },
}

crate::state::fields!(Mapper { banks, ram_enabled, ram; hardware: rtc; skip: rom_mask }, |m|
    !(matches!(m.banks, Banks::Fixed) && m.ram_enabled)
        && (!matches!(m.banks, Banks::Mbc2 { .. }) || m.ram.iter().all(|&cell| cell <= 15))
);

// Board wiring (including MBC1M shift, rumble and RTC presence) is fixed
// by the original cartridge. Restore only the mutable registers.
impl crate::state::State for Banks {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Fixed => {}
            Self::Mbc1 {
                low,
                high,
                advanced,
                ..
            } => {
                low.encode(out);
                high.encode(out);
                advanced.encode(out);
            }
            Self::Mbc2 { rom } => rom.encode(out),
            Self::Mbc3 { rom, select } => {
                rom.encode(out);
                select.encode(out);
            }
            Self::Mbc5 { rom, ram, motor } => {
                rom.encode(out);
                ram.encode(out);
                if let Some(on) = motor {
                    on.encode(out);
                }
            }
            Self::Camera {
                rom,
                select,
                camera,
            } => {
                rom.encode(out);
                select.encode(out);
                camera.encode(out);
            }
        }
    }

    fn decode(&mut self, input: &mut &[u8]) -> std::io::Result<()> {
        let valid = match self {
            Self::Fixed => true,
            Self::Mbc1 {
                low,
                high,
                advanced,
                ..
            } => {
                low.decode(input)?;
                high.decode(input)?;
                advanced.decode(input)?;
                (1..=31).contains(low) && *high < 4
            }
            Self::Mbc2 { rom } => {
                rom.decode(input)?;
                (1..=15).contains(rom)
            }
            Self::Mbc3 { rom, select } => {
                rom.decode(input)?;
                select.decode(input)?;
                (1..=127).contains(rom)
            }
            Self::Mbc5 { rom, ram, motor } => {
                rom.decode(input)?;
                ram.decode(input)?;
                if let Some(on) = motor {
                    on.decode(input)?;
                }
                *rom <= 511 && *ram <= if motor.is_some() { 7 } else { 15 }
            }
            Self::Camera {
                rom,
                select,
                camera,
            } => {
                rom.decode(input)?;
                select.decode(input)?;
                camera.decode(input)?;
                *rom <= 63 && *select <= 31
            }
        };
        crate::state::require(valid, "invalid mapper registers")
    }
}

impl Mapper {
    pub(super) fn new(header: &CartridgeHeader, bytes: &[u8]) -> Result<Self, CartridgeError> {
        let banks = match header.cartridge_type {
            CartridgeType::RomOnly => Banks::Fixed,
            CartridgeType::Mbc1 => {
                // MBC1M multicarts wire the upper register one bit lower. A
                // repeated logo in bank 16 of a 1 MiB image is a heuristic,
                // not a separate cartridge type. Don't match blank fixtures.
                let base = 16 * ROM_BANK;
                let multicart = header.rom_size == 64 * ROM_BANK
                    && header.logo.iter().any(|&b| b != header.logo[0])
                    && bytes.get(base + LOGO_RANGE.start..base + LOGO_RANGE.end)
                        == Some(&header.logo[..]);
                Banks::Mbc1 {
                    low: 1,
                    high: 0,
                    advanced: false,
                    shift: if multicart { 4 } else { 5 },
                }
            }
            CartridgeType::Mbc2 => Banks::Mbc2 { rom: 1 },
            CartridgeType::Mbc3 => Banks::Mbc3 { rom: 1, select: 0 },
            CartridgeType::Mbc5 => Banks::Mbc5 {
                rom: 1,
                ram: 0,
                motor: (header.cartridge_type_code >= 0x1C).then_some(false),
            },
            CartridgeType::Camera => Banks::Camera {
                rom: 1,
                select: 0,
                camera: Box::default(),
            },
            CartridgeType::Unsupported(code) => {
                return Err(CartridgeError::UnsupportedCartridgeType(code))
            }
        };
        let ram_size = match header.cartridge_type_code {
            0x02 | 0x03 | 0x10 | 0x12 | 0x13 | 0x1A | 0x1B | 0x1D | 0x1E => header.ram_size,
            0x05 | 0x06 => 512,    // MBC2 has its own 512 x 4-bit RAM.
            0xFC => 16 * RAM_BANK, // Camera always has 128 KiB, including the capture buffer.
            _ => 0,
        };
        Ok(Self {
            banks,
            // The supported size codes describe powers of two. Disconnected
            // address lines mirror banks; a truncated file still reads FF.
            rom_mask: header.rom_size - 1,
            ram: vec![0; ram_size],
            rtc: matches!(header.cartridge_type_code, 0x0F | 0x10).then(Rtc::default),
            ram_enabled: false,
        })
    }

    pub(super) fn rom_offset(&self, address: u16) -> usize {
        let upper = address >= 0x4000;
        let bank = match self.banks {
            Banks::Mbc1 {
                low,
                high,
                advanced,
                shift,
            } => {
                let group = usize::from(high) << shift;
                if upper {
                    group | (usize::from(low) & ((1 << shift) - 1))
                } else if advanced {
                    group
                } else {
                    0
                }
            }
            Banks::Mbc2 { rom } | Banks::Mbc3 { rom, .. } | Banks::Camera { rom, .. } if upper => {
                usize::from(rom)
            }
            Banks::Mbc5 { rom, .. } if upper => usize::from(rom),
            _ => usize::from(upper),
        };
        (bank * ROM_BANK + usize::from(address & 0x3FFF)) & self.rom_mask
    }

    pub(super) fn control(&mut self, address: u16, value: u8) {
        match &mut self.banks {
            Banks::Fixed => {}
            Banks::Mbc1 {
                low,
                high,
                advanced,
                ..
            } => match address {
                0x0000..=0x1FFF => self.ram_enabled = value & 0x0F == 0x0A,
                // Zero remaps to one *before* disconnected bits are masked.
                0x2000..=0x3FFF => *low = (value & 0x1F).max(1),
                0x4000..=0x5FFF => *high = value & 3,
                0x6000..=0x7FFF => *advanced = value & 1 != 0,
                _ => {}
            },
            Banks::Mbc2 { rom } if address < 0x4000 => {
                if address & 0x0100 == 0 {
                    self.ram_enabled = value & 0x0F == 0x0A;
                } else {
                    *rom = (value & 0x0F).max(1);
                }
            }
            Banks::Mbc2 { .. } => {}
            Banks::Mbc3 { rom, select } => match address {
                0x0000..=0x1FFF => self.ram_enabled = value & 0x0F == 0x0A,
                0x2000..=0x3FFF => *rom = (value & 0x7F).max(1),
                0x4000..=0x5FFF => *select = value,
                0x6000..=0x7FFF => {
                    if let Some(rtc) = &mut self.rtc {
                        rtc.latch(value);
                    }
                }
                _ => {}
            },
            Banks::Camera { rom, select, .. } => match address {
                0x0000..=0x1FFF => self.ram_enabled = value & 0x0F == 0x0A,
                0x2000..=0x3FFF => *rom = value & 0x3F,
                0x4000..=0x5FFF => *select = value & 0x1F,
                _ => {}
            },
            Banks::Mbc5 { rom, ram, motor } => match address {
                0x0000..=0x1FFF => self.ram_enabled = value & 0x0F == 0x0A,
                0x2000..=0x2FFF => *rom = (*rom & 0x100) | u16::from(value),
                0x3000..=0x3FFF => *rom = (*rom & 0xFF) | (u16::from(value & 1) << 8),
                0x4000..=0x5FFF => {
                    if let Some(on) = motor {
                        *on = value & 8 != 0;
                        *ram = value & 7;
                    } else {
                        *ram = value & 0x0F;
                    }
                }
                _ => {}
            },
        }
    }

    pub(super) fn tick(&mut self) {
        if let Some(rtc) = &mut self.rtc {
            rtc.tick();
        }
        if let Banks::Camera { camera, .. } = &mut self.banks {
            camera.tick(&mut self.ram);
        }
    }

    pub(super) fn rumble_on(&self) -> bool {
        matches!(
            self.banks,
            Banks::Mbc5 {
                motor: Some(true),
                ..
            }
        )
    }

    pub(super) fn set_camera_frame(&mut self, frame: &[u8; 128 * 112]) {
        if let Banks::Camera { camera, .. } = &mut self.banks {
            camera.set_frame(frame);
        }
    }

    fn ram_offset(&self, address: u16) -> Option<usize> {
        if self.ram.is_empty() {
            return None;
        }
        let bank = match self.banks {
            Banks::Mbc1 {
                high,
                advanced: true,
                ..
            } => high,
            Banks::Mbc3 { select, .. } | Banks::Camera { select, .. } => select,
            Banks::Mbc5 { ram, .. } => ram,
            _ => 0,
        };
        let offset = usize::from(bank) * RAM_BANK + usize::from(address - 0xA000);
        Some(offset & (self.ram.len() - 1))
    }

    pub(super) fn read_ram(&self, address: u16) -> u8 {
        if !(0xA000..=0xBFFF).contains(&address) {
            return 0xFF;
        }
        match &self.banks {
            // Camera enable gates SRAM writes only, not reads or CAM registers.
            Banks::Camera { select, camera, .. } => {
                if *select >= 0x10 {
                    return camera.read(address);
                }
                if camera.busy() {
                    return 0;
                }
            }
            _ if !self.ram_enabled => return 0xFF,
            Banks::Mbc3 { select, .. } if *select > 3 => {
                return self.rtc.as_ref().map_or(0xFF, |rtc| rtc.read(*select));
            }
            _ => {}
        }
        let Some(index) = self.ram_offset(address) else {
            return 0xFF;
        };
        let value = self.ram[index];
        if matches!(self.banks, Banks::Mbc2 { .. }) {
            value | 0xF0
        } else {
            value
        }
    }

    pub(super) fn write_ram(&mut self, address: u16, value: u8) {
        if !(0xA000..=0xBFFF).contains(&address) {
            return;
        }
        if let Banks::Camera { select, camera, .. } = &mut self.banks {
            if *select >= 0x10 {
                return camera.write(address, value);
            }
            if camera.busy() {
                return;
            }
        }
        if !self.ram_enabled {
            return;
        }
        if let Banks::Mbc3 { select, .. } = self.banks {
            if select > 3 {
                if let Some(rtc) = &mut self.rtc {
                    rtc.write(select, value);
                }
                return;
            }
        }
        if let Some(index) = self.ram_offset(address) {
            self.ram[index] = if matches!(self.banks, Banks::Mbc2 { .. }) {
                value & 0x0F
            } else {
                value
            };
        }
    }
}
