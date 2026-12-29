//! Local link cable and Game Boy Printer.

mod printer;
pub use printer::{Printer, PrinterPage};

use crate::cpu::UnsupportedOpcode;
use crate::{GameBoy, Step};

/// Which end of the cable advanced by one CPU step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkedStep {
    Left(Step),
    Right(Step),
}

/// Run the machine with the earlier base clock, preferring the left on ties.
/// Start with two machines at the same epoch and keep calling this instead
/// of `GameBoy::step`. One ROM should select the internal clock and the
/// other the external clock. Scheduling is instruction-granular: writes to
/// SB or SC racing an edge on the other CPU are not cycle-exact.
pub fn step_linked(
    left: &mut GameBoy,
    right: &mut GameBoy,
) -> Result<LinkedStep, UnsupportedOpcode> {
    if left.bus().link_time() <= right.bus().link_time() {
        step_peer(left, right).map(LinkedStep::Left)
    } else {
        step_peer(right, left).map(LinkedStep::Right)
    }
}

fn step_peer(machine: &mut GameBoy, peer: &GameBoy) -> Result<Step, UnsupportedOpcode> {
    // Only the internal-clock endpoint sets the cadence. If the peer has
    // crossed this edge already, use its pre-shift data (even on bit eight).
    let bus = peer.bus();
    let port = &bus.serial;
    let (pins, edge) = match port.latched_at {
        Some(at) if at > machine.bus().link_time() => {
            (port.latched, port.latched.clock.then_some(at))
        }
        _ => {
            let pins = port.output();
            (pins, pins.clock.then(|| bus.next_serial_edge()))
        }
    };
    machine.step_with_serial(pins, edge)
}
