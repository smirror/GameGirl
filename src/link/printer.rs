use crate::cpu::UnsupportedOpcode;
use crate::serial::Serial;
use crate::{GameBoy, Step};

const WIDTH: usize = 160;
const TILE_ROW: usize = WIDTH / 8 * 16;
const MAX_PACKET: usize = 2 * TILE_ROW;
const MAX_IMAGE: usize = 25 * TILE_ROW; // Whole tile rows fitting in 8 KiB.

/// One image, independent of paper feed, margins and number of copies.
#[derive(Debug)]
pub struct PrinterPage {
    pub width: usize,
    pub height: usize,
    /// Row-major luminance, 0 (black) through 255 (white).
    pub luma: Vec<u8>,
}

/// Serial Game Boy Printer. No physical output or wall-clock delays.
pub struct Printer {
    port: Serial,
    packet: Packet,
    job: Job,
}

impl Default for Printer {
    fn default() -> Self {
        let mut port = Serial::default();
        port.set_control(0x80); // The console clocks the printer.
        Self {
            port,
            packet: Packet::default(),
            job: Job::default(),
        }
    }
}

impl Printer {
    /// Take the completed image once. Until collected, another PRINT cannot
    /// overwrite it, even if the console initializes a new job.
    pub fn take_page(&mut self) -> Option<PrinterPage> {
        self.job.page.take()
    }

    /// Execute one console step with this printer connected.
    pub fn step(&mut self, gb: &mut GameBoy) -> Result<Step, UnsupportedOpcode> {
        let step = gb.step_with_serial(self.port.output(), None)?;
        if let Some(bit) = step.serial_bit {
            if self.port.shift_in(bit) {
                let reply = self.packet.receive(self.port.data(), &mut self.job);
                self.port.set_data(reply);
                self.port.set_control(0x80);
            }
        }
        Ok(step)
    }
}

#[derive(Default)]
struct Packet {
    state: State,
    checksum: u16,
    command: u8,
    compression: u8,
    payload: Vec<u8>,
}

#[derive(Default)]
enum State {
    #[default]
    Magic,
    Magic2,
    Command,
    Compression,
    LengthLow,
    LengthHigh(u8),
    Data(u16),
    ChecksumLow,
    ChecksumHigh(u8),
    Alive(u8),
    Status(u8),
}

impl Packet {
    // The checksum covers the command through the last data byte. Consume
    // oversized payloads without allocating more or looking for nested magic.
    fn receive(&mut self, byte: u8, job: &mut Job) -> u8 {
        use State::*;
        if matches!(
            self.state,
            Command | Compression | LengthLow | LengthHigh(_) | Data(_)
        ) {
            self.checksum = self.checksum.wrapping_add(u16::from(byte));
        }
        self.state = match self.state {
            Magic | Magic2 if byte == 0x88 => Magic2,
            Magic2 if byte == 0x33 => {
                self.checksum = 0;
                Command
            }
            Magic | Magic2 => Magic,
            Command => {
                self.command = byte;
                self.payload.clear();
                Compression
            }
            Compression => {
                self.compression = byte;
                LengthLow
            }
            LengthLow => LengthHigh(byte),
            LengthHigh(low) => match u16::from_le_bytes([low, byte]) {
                0 => ChecksumLow,
                length => Data(length),
            },
            Data(remaining) => {
                // Keep one excess byte to distinguish oversize from exactly full.
                if self.payload.len() <= MAX_PACKET {
                    self.payload.push(byte);
                }
                if remaining == 1 {
                    ChecksumLow
                } else {
                    Data(remaining - 1)
                }
            }
            ChecksumLow => ChecksumHigh(byte),
            ChecksumHigh(low) => {
                let status = if u16::from_le_bytes([low, byte]) != self.checksum {
                    0x01 // Checksum error
                } else {
                    job.execute(self.command, self.compression, &self.payload)
                };
                Alive(status)
            }
            Alive(status) => Status(status),
            Status(_) => Magic,
        };
        // Load the response for the *next* eight clock edges.
        match self.state {
            Alive(_) => 0x81,
            Status(status) => status,
            _ => 0,
        }
    }
}

const PACKET_ERROR: u8 = 0x10;
const BUFFERED: u8 = 0x08;
const FULL: u8 = 0x04;
const PRINTING: u8 = 0x02;

#[derive(Default)]
struct Job {
    tiles: Vec<u8>,
    eof: bool,
    status: u8,
    page: Option<PrinterPage>,
}

impl Job {
    // DATA and PRINT acknowledge the prior state. Model motor progress with
    // one busy poll, then done (Pan Docs, Game Boy Printer, Example).
    fn execute(&mut self, command: u8, compression: u8, payload: &[u8]) -> u8 {
        let status = self.status;
        match (command, compression, payload) {
            (0x01, 0, []) => {
                self.tiles.clear();
                self.eof = false;
                self.status = 0;
                return 0;
            }
            (0x0F, 0, []) => self.status &= !PRINTING,
            (0x04, 0, [])
                if !self.tiles.is_empty() && self.tiles.len().is_multiple_of(TILE_ROW) =>
            {
                self.eof = true;
            }
            (0x04, 0 | 1, data) if !data.is_empty() && !self.eof && data.len() <= MAX_PACKET => {
                let start = self.tiles.len();
                if compression == 0 {
                    self.tiles.extend_from_slice(data);
                } else if !decompress(data, &mut self.tiles) {
                    self.tiles.truncate(start);
                    return PACKET_ERROR;
                }
                if self.tiles.len() > MAX_IMAGE {
                    self.tiles.truncate(start);
                    return PACKET_ERROR;
                }
                self.status = BUFFERED;
            }
            (0x02, 0, [copies, _, palette, exposure]) if *exposure <= 0x7F => {
                if *copies == 0 {
                    return status; // Feed only, not a new image.
                }
                if !self.eof || self.page.is_some() {
                    return PACKET_ERROR;
                }
                self.page = Some(render(&self.tiles, *palette, *exposure));
                self.tiles.clear();
                self.eof = false;
                self.status = FULL | PRINTING;
            }
            _ => return PACKET_ERROR,
        }
        status
    }
}

fn decompress(mut data: &[u8], tiles: &mut Vec<u8>) -> bool {
    let limit = tiles.len() + MAX_PACKET;
    while let Some((&control, rest)) = data.split_first() {
        if control & 0x80 != 0 {
            let Some((&value, next)) = rest.split_first() else {
                return false;
            };
            tiles.resize(tiles.len() + usize::from(control & 0x7F) + 2, value);
            data = next;
        } else {
            let count = usize::from(control) + 1;
            if rest.len() < count {
                return false;
            }
            tiles.extend_from_slice(&rest[..count]);
            data = &rest[count..];
        }
        if tiles.len() > limit {
            return false;
        }
    }
    true
}

fn render(tiles: &[u8], palette: u8, exposure: u8) -> PrinterPage {
    let height = tiles.len() / TILE_ROW * 8;
    let mut luma = Vec::with_capacity(WIDTH * height);
    // Linear approximation to the +/-25% darkness range, neutral at $40.
    let colors = [0, 1, 2, 3].map(|index| {
        let shade = (palette >> (2 * index)) & 3;
        let darkness = u32::from(shade) * 85 * (192 + u32::from(exposure)) / 256;
        255u32.saturating_sub(darkness) as u8
    });
    for row in tiles.as_chunks::<TILE_ROW>().0 {
        for y in 0..8 {
            for tile in row.as_chunks::<16>().0 {
                let low = tile[2 * y];
                let high = tile[2 * y + 1];
                for bit in (0..8).rev() {
                    let index = ((low >> bit) & 1) | (((high >> bit) & 1) << 1);
                    luma.push(colors[usize::from(index)]);
                }
            }
        }
    }
    PrinterPage {
        width: WIDTH,
        height,
        luma,
    }
}
