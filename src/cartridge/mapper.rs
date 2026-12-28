use super::{CartridgeError, CartridgeHeader, CartridgeType, LOGO_RANGE};

const ROM_BANK: usize = 0x4000;
const RAM_BANK: usize = 0x2000;

/// Registers are separate from the header: the latter describes the board,
/// not the two ROM windows and the RAM window currently wired to the CPU.
#[derive(Debug)]
pub(super) struct Mapper {
    banks: Banks,
    rom_mask: usize,
    ram: Vec<u8>,
    ram_enabled: bool,
}

#[derive(Debug)]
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
    Mbc5 {
        rom: u16,
        ram: u8,
    },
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
            CartridgeType::Mbc5 => Banks::Mbc5 { rom: 1, ram: 0 },
            CartridgeType::Unsupported(code) => {
                return Err(CartridgeError::UnsupportedCartridgeType(code))
            }
        };
        let ram_size = match header.cartridge_type_code {
            0x02 | 0x03 | 0x1A | 0x1B => header.ram_size,
            0x05 | 0x06 => 512, // MBC2 has its own 512 x 4-bit RAM.
            _ => 0,
        };
        Ok(Self {
            banks,
            // The supported size codes describe powers of two. Disconnected
            // address lines mirror banks; a truncated file still reads FF.
            rom_mask: header.rom_size - 1,
            ram: vec![0; ram_size],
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
            Banks::Mbc2 { rom } if upper => usize::from(rom),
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
            Banks::Mbc5 { rom, ram } => match address {
                0x0000..=0x1FFF => self.ram_enabled = value & 0x0F == 0x0A,
                0x2000..=0x2FFF => *rom = (*rom & 0x100) | u16::from(value),
                0x3000..=0x3FFF => *rom = (*rom & 0xFF) | (u16::from(value & 1) << 8),
                0x4000..=0x5FFF => *ram = value & 0x0F,
                _ => {}
            },
        }
    }

    fn ram_offset(&self, address: u16) -> Option<usize> {
        if !self.ram_enabled || self.ram.is_empty() || !(0xA000..=0xBFFF).contains(&address) {
            return None;
        }
        let bank = match self.banks {
            Banks::Mbc1 {
                high,
                advanced: true,
                ..
            } => high,
            Banks::Mbc5 { ram, .. } => ram,
            _ => 0,
        };
        let offset = usize::from(bank) * RAM_BANK + usize::from(address - 0xA000);
        Some(offset & (self.ram.len() - 1))
    }

    pub(super) fn read_ram(&self, address: u16) -> u8 {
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
        if let Some(index) = self.ram_offset(address) {
            self.ram[index] = if matches!(self.banks, Banks::Mbc2 { .. }) {
                value & 0x0F
            } else {
                value
            };
        }
    }
}
