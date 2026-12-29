//! Local link cable and Game Boy Printer.

mod printer;
pub use printer::{Printer, PrinterPage};

use crate::bus::SERIAL_PERIOD_M;
use crate::cpu::UnsupportedOpcode;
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
