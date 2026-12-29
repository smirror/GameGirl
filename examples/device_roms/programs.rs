//! Small LR35902 programs shared with the hardware-path integration tests.

const TILES: u16 = 0x0800;
const STREAM: u16 = 0x2000;
const ZEROS: u16 = 0x3000;

fn start(title: &str, mapper: u8, ram: u8) -> Vec<u8> {
    let mut rom = vec![0; 0x150];
    rom[0x100..0x103].copy_from_slice(&[0xC3, 0x50, 1]); // JP $0150
    rom[0x134..0x134 + title.len()].copy_from_slice(title.as_bytes());
    rom[0x147] = mapper;
    rom[0x149] = ram;
    rom.push(0xF3); // DI
    rom
}

fn checksum(bytes: &[u8]) -> u16 {
    bytes
        .iter()
        .fold(0u16, |sum, byte| sum.wrapping_add(u16::from(*byte)))
}

fn finish(mut rom: Vec<u8>, tiles: &[u8], stream: &[u8]) -> Vec<u8> {
    assert!(rom.len() <= usize::from(TILES));
    rom.resize(usize::from(TILES), 0);
    rom.extend_from_slice(tiles);
    assert!(rom.len() <= usize::from(STREAM));
    rom.resize(usize::from(STREAM), 0);
    rom.extend_from_slice(stream);
    assert!(rom.len() <= usize::from(ZEROS));
    rom.resize(0x8000, 0);
    rom[0x14D] = rom[0x134..0x14D]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    let sum = checksum(&rom);
    rom[0x14E..0x150].copy_from_slice(&sum.to_be_bytes());
    rom
}

fn copy(rom: &mut Vec<u8>, source: u16, dest: u16, len: u16) {
    rom.push(0x21); // LD HL,source
    rom.extend(source.to_le_bytes());
    rom.push(0x11); // LD DE,dest
    rom.extend(dest.to_le_bytes());
    rom.push(0x01); // LD BC,len
    rom.extend(len.to_le_bytes());
    rom.extend([
        0x2A, 0x12, 0x13, // LD A,[HL+]; LD [DE],A; INC DE
        0x0B, 0x78, 0xB1, 0x20, 0xF8, // DEC BC; LD A,B; OR C; JR NZ,-8
    ]);
}

// Copy the image as tiles 1..=N with a white border of tile 0.
fn display(rom: &mut Vec<u8>, source: u16, cols: u16, rows: u16) {
    rom.extend([
        0xF0, 0x44, 0xFE, 144, 0x38, 0xFA, // Wait for LY >= 144
        0xAF, 0xE0, 0x40, // LCD off
    ]);
    copy(rom, ZEROS, 0x9800, 1024);
    copy(rom, ZEROS, 0x8000, 16);
    copy(rom, source, 0x8010, cols * rows * 16);
    rom.push(0xAF); // XOR A
    for row in 0..rows {
        let address = 0x9800 + (row + (18 - rows) / 2) * 32 + (20 - cols) / 2;
        rom.push(0x21); // LD HL,map address
        rom.extend(address.to_le_bytes());
        for _ in 0..cols {
            rom.extend([0x3C, 0x22]); // INC A; LD [HL+],A
        }
    }
    rom.extend([
        0x3E, 0xE4, 0xE0, 0x47, // BGP = identity
        0x3E, 0x91, 0xE0, 0x40, // LCD on, unsigned BG tiles
    ]);
}

pub fn camera() -> Vec<u8> {
    let mut rom = start("GG CAMERA", 0xFC, 4);
    rom.extend([
        0x3E, 10, 0xEA, 0, 0, // enable RAM
        0x3E, 0x10, 0xEA, 0, 0x40, // map camera registers
        0x21, 6, 0xA0, // LD HL,$A006
    ]);
    for _ in 0..16 {
        for threshold in [64, 128, 192] {
            rom.extend([0x3E, threshold, 0x22]); // LD A,d8; LD [HL+],A
        }
    }
    rom.extend([
        0x3E, 1, 0xEA, 0, 0xA0, // trigger exposure
        0xFA, 0, 0xA0, 0xE6, 1, 0x20, 0xF9, // wait for busy bit to clear
        0xAF, 0xEA, 0, 0x40, // RAM bank 0
    ]);
    display(&mut rom, 0xA100, 16, 14);
    rom.push(0x76); // HALT
    finish(rom, &[], &[])
}

fn tiles(cols: usize, rows: usize, pixel: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    let mut data = vec![0; cols * rows * 16];
    for y in 0..rows * 8 {
        for x in 0..cols * 8 {
            let addr = ((y / 8) * cols + x / 8) * 16 + (y % 8) * 2;
            let shade = pixel(x, y);
            data[addr] |= (shade & 1) << (7 - x % 8);
            data[addr + 1] |= (shade >> 1) << (7 - x % 8);
        }
    }
    data
}

/// Show the *peer's* A button. A valid byte inverts the label when held;
/// missing clock or open data line blanks the LCD until the next good byte.
pub fn link(internal: bool) -> Vec<u8> {
    let mut rom = start(if internal { "GG LINK P1" } else { "GG LINK P2" }, 0, 0);
    let digit = if internal {
        [14, 17, 1, 2, 4, 8, 31] // P1 watches P2
    } else {
        [4, 12, 4, 4, 4, 4, 14]
    };
    let label = [
        [30, 17, 17, 30, 16, 16, 16],
        digit,
        [0; 7],
        [14, 17, 17, 31, 17, 17, 17],
    ];
    let image = tiles(12, 4, |x, y| {
        let (col, row) = (x % 24 / 4, y / 4);
        if col < 5 && row < 7 {
            3 * ((label[x / 24][row] >> (4 - col)) & 1)
        } else {
            0
        }
    });
    display(&mut rom, TILES, 12, 4);
    rom.extend([0x3E, 0x10, 0xE0, 0x00]); // select action buttons
    let poll = rom.len() as u16;
    rom.extend([
        0xF0, 0x44, 0xFE, 112, 0x30, 0xFA, // next frame: wait for LY < 112
        0xF0, 0x44, 0xFE, 112, 0x38, 0xFA, // wait for LY >= 112
        0xAF, 0xE0, 2, // cancel any incomplete transfer
        0xF0, 0, 0xE6, 1, 0xF6, 0xA0, 0xE0, 1, // SB = $A0 (held) / $A1 (up)
    ]);
    if internal {
        rom.extend([0; 12]); // let P2 arm its external clock first
    }
    rom.extend([
        0x3E,
        if internal { 0x81 } else { 0x80 },
        0xE0,
        2, // start SC
        0xF0,
        0x44,
        0xFE,
        144,
        0x38,
        0xFA, // VBlank is also the receive deadline
        0x06,
        0,
        0xF0,
        2,
        0xE6,
        0x80,
        0x20,
        16, // B = blank if still waiting
        0xF0,
        1,
        0xFE,
        0xA1,
        0x28,
        8, // peer released A
        0xFE,
        0xA0,
        0x20,
        6, // reject invalid data, including $FF
        0x06,
        0x1B,
        0x18,
        2, // pressed: inverted
        0x06,
        0xE4, // released: normal
        0x78,
        0xE0,
        0x47,
        0xC3, // BGP = B; JP poll
    ]);
    rom.extend(poll.to_le_bytes());
    finish(rom, &image, &[])
}

pub fn rumble() -> Vec<u8> {
    let mut rom = start("GG RUMBLE", 0x1C, 0);
    let letter = [0x18, 0x3C, 0x66, 0x66, 0x7E, 0x66, 0x66, 0x66];
    let image = tiles(8, 8, |x, y| 3 * ((letter[y / 8] >> (7 - x / 8)) & 1));
    display(&mut rom, TILES, 8, 8);
    rom.extend([0x3E, 0x10, 0xE0, 0x00]); // select action buttons
    let poll = rom.len() as u16;
    rom.extend([
        0xF0, 0x00, 0x2F, 0xE6, 1, // LDH A,(P1); CPL; AND 1
        0x87, 0x87, 0x87, // multiply by 8; Z if released
        0xEA, 0, 0x40, // MBC5 motor = bit 3
        0x3E, 0xE4, 0x28, 2, 0x3E, 0x1B, // invert palette when held
        0xE0, 0x47, 0xC3, // LDH (BGP),A; JP poll
    ]);
    rom.extend(poll.to_le_bytes());
    finish(rom, &image, &[])
}

fn packet(stream: &mut Vec<u8>, command: u8, data: &[u8]) {
    stream.extend([0x88, 0x33]);
    let start = stream.len();
    stream.extend([command, 0]);
    stream.extend((data.len() as u16).to_le_bytes());
    stream.extend_from_slice(data);
    stream.extend(checksum(&stream[start..]).to_le_bytes());
    stream.extend([0, 0]); // alive, status
}

pub fn printer() -> Vec<u8> {
    let mut rom = start("GG PRINTER", 0, 0);
    // Framed sunrise, stepped ridgelines and a four-tone calibration strip.
    let image = tiles(20, 8, |x, y| {
        if !(2..158).contains(&x) || !(2..62).contains(&y) {
            3
        } else if y >= 50 {
            (x / 40) as u8
        } else if y > 22 + x.abs_diff(50).min(x.abs_diff(125)) / 2 {
            3
        } else if y > 12 + x.abs_diff(86) / 2 {
            2
        } else if x.abs_diff(63).pow(2) + y.abs_diff(19).pow(2) <= 144 {
            0
        } else {
            1
        }
    });
    display(&mut rom, TILES, 20, 8);
    let mut stream = Vec::new();
    packet(&mut stream, 1, &[]);
    for band in image.chunks(640) {
        packet(&mut stream, 4, band);
    }
    packet(&mut stream, 4, &[]); // EOF
    packet(&mut stream, 2, &[1, 0, 0xE4, 0x40]);
    packet(&mut stream, 15, &[]);
    packet(&mut stream, 15, &[]);
    rom.push(0x21); // LD HL,stream
    rom.extend(STREAM.to_le_bytes());
    rom.extend([0x11, 0, 0xC0, 0x01]); // LD DE,$C000; LD BC,len
    rom.extend((stream.len() as u16).to_le_bytes());
    let send = rom.len() as u16;
    rom.extend([
        0x2A, 0xE0, 1, // LD A,[HL+]; LDH (SB),A
        0x3E, 0x81, 0xE0, 2, // start internal-clock transfer
        0xF0, 2, 0xE6, 0x80, 0x20, 0xFA, // wait for SC.7 to clear
        0xF0, 1, 0x12, 0x13, // store reply in WRAM
        0x0B, 0x78, 0xB1, 0xC2, // DEC BC; LD A,B; OR C; JP NZ,send
    ]);
    rom.extend(send.to_le_bytes());
    rom.push(0x76);
    finish(rom, &image, &stream)
}
