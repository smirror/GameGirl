//! Local link cable and Game Boy Printer initialization.

use crate::bus::SERIAL_PERIOD_M;
use crate::cpu::UnsupportedOpcode;
use crate::serial::Serial;
use crate::{GameBoy, Step};

/// Which end of the cable advanced by one CPU step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedStep {
    Left(Step),
    Right(Step),
}

/// Run the machine with the earlier clock, preferring the left on ties.
/// Start with two machines at the same epoch and keep calling this instead
/// of `GameBoy::step`. One ROM should select the internal clock and the
/// other the external clock. Scheduling is instruction-granular: writes to
/// SB or SC racing an edge on the other CPU are not cycle-exact.
pub fn step_linked(
    left: &mut GameBoy,
    right: &mut GameBoy,
) -> Result<LinkedStep, UnsupportedOpcode> {
    if left.m_cycles() <= right.m_cycles() {
        step_peer(left, right).map(LinkedStep::Left)
    } else {
        step_peer(right, left).map(LinkedStep::Right)
    }
}

fn step_peer(machine: &mut GameBoy, peer: &GameBoy) -> Result<Step, UnsupportedOpcode> {
    // CPU instructions can straddle a divider edge. The first machine to
    // cross it samples the live lines; the second needs the same pre-shift
    // state, not the next bit or the cleared SC.7 after the eighth edge.
    let port = &peer.bus().serial;
    let input = if peer.m_cycles() / SERIAL_PERIOD_M > machine.m_cycles() / SERIAL_PERIOD_M {
        port.latched
    } else {
        port.output()
    };
    machine.step_with_serial(input)
}

/// A printer that accepts INIT packets. Printing and image data are not modeled.
pub struct Printer {
    port: Serial,
    packet: Packet,
}

impl Default for Printer {
    fn default() -> Self {
        let mut port = Serial::default();
        port.set_control(0x80); // The console clocks the printer.
        Self {
            port,
            packet: Packet::default(),
        }
    }
}

impl Printer {
    /// Execute one console step with this printer connected.
    pub fn step(&mut self, gb: &mut GameBoy) -> Result<Step, UnsupportedOpcode> {
        let step = gb.step_with_serial(self.port.output())?;
        if let Some(bit) = step.serial_bit {
            if self.port.shift_in(bit) {
                let reply = self.packet.receive(self.port.data());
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
    init: bool,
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
    // unsupported payloads without buffering them or looking for nested magic.
    fn receive(&mut self, byte: u8) -> u8 {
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
                self.init = byte == 0x01;
                Compression
            }
            Compression => {
                self.init &= byte == 0;
                LengthLow
            }
            LengthLow => LengthHigh(byte),
            LengthHigh(low) => match u16::from_le_bytes([low, byte]) {
                0 => ChecksumLow,
                length => {
                    self.init = false;
                    Data(length)
                }
            },
            Data(1) => ChecksumLow,
            Data(remaining) => Data(remaining - 1),
            ChecksumLow => ChecksumHigh(byte),
            ChecksumHigh(low) => {
                let status = if u16::from_le_bytes([low, byte]) != self.checksum {
                    0x01 // Checksum error
                } else if !self.init {
                    0x10 // Packet error
                } else {
                    0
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
