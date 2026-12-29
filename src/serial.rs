const ACTIVE: u8 = 0x80;
const INTERNAL_CLOCK: u8 = 0x01;

/// Data and clock driven towards the other end of the cable.
#[derive(Clone, Copy)]
pub(crate) struct Pins {
    pub(crate) data: bool,
    pub(crate) clock: bool,
}

impl Default for Pins {
    fn default() -> Self {
        // An unplugged data line is pulled high and supplies no clock.
        Self {
            data: true,
            clock: false,
        }
    }
}

#[derive(Default)]
pub(crate) struct Serial {
    pub(crate) input: Pins,
    pub(crate) latched: Pins,
    // Only paired snapshots retain latched_at. Each step predicts external_edge.
    // Times are in half base M-cycles so double-speed edges stay exact.
    pub(crate) latched_at: Option<u128>,
    pub(crate) external_edge: Option<u128>,
    data: u8,
    control: u8,
    bits_shifted: u8,
}

crate::state::fields!(Pins { data, clock });
crate::state::fields!(
    Serial {
        input,
        latched,
        data,
        control,
        bits_shifted; skip: latched_at, external_edge
    },
    |s| s.control & !(ACTIVE | INTERNAL_CLOCK) == 0
        && if s.control & ACTIVE == 0 {
            matches!(s.bits_shifted, 0 | 8)
        } else {
            s.bits_shifted < 8
        }
);

impl Serial {
    pub(crate) fn data(&self) -> u8 {
        self.data
    }

    pub(crate) fn set_data(&mut self, value: u8) {
        self.data = value;
    }

    pub(crate) fn control(&self) -> u8 {
        // On DMG, unused SC bits 1 through 6 read high.
        self.control | !(ACTIVE | INTERNAL_CLOCK)
    }

    pub(crate) fn set_control(&mut self, value: u8) {
        self.control = value & (ACTIVE | INTERNAL_CLOCK);
        self.bits_shifted = 0;
    }

    pub(crate) fn active(&self) -> bool {
        self.control & ACTIVE != 0
    }

    pub(crate) fn uses_internal_clock(&self) -> bool {
        self.control == (ACTIVE | INTERNAL_CLOCK)
    }

    pub(crate) fn output(&self) -> Pins {
        Pins {
            data: self.control & ACTIVE == 0 || self.out_bit(),
            clock: self.uses_internal_clock(),
        }
    }

    // Keep the pre-shift lines even if the CPU writes SB/SC later in this step.
    pub(crate) fn sample_clock(&mut self, at: u128) -> bool {
        self.latched_at = Some(at);
        self.latched = self.output();
        self.external_edge = None;
        self.active()
    }

    pub(crate) fn out_bit(&self) -> bool {
        self.data & 0x80 != 0
    }

    pub(crate) fn shift_in(&mut self, bit: bool) -> bool {
        if self.control & ACTIVE == 0 {
            return false;
        }

        self.data = (self.data << 1) | u8::from(bit);
        self.bits_shifted += 1;
        if self.bits_shifted == 8 {
            self.control &= !ACTIVE;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::Serial;

    #[test]
    fn unused_control_bits_read_high_and_ignore_writes() {
        let mut port = Serial::default();
        assert_eq!(port.control(), 0x7E);
        port.set_control(0x7F);
        assert_eq!(port.control(), 0x7F);
        assert!(!port.uses_internal_clock());
        port.set_control(0x80);
        assert_eq!(port.control(), 0xFE);
        assert!(!port.uses_internal_clock());
        port.set_control(0xFF);
        assert!(port.uses_internal_clock());
    }

    #[test]
    fn endpoints_exchange_bytes_msb_first_on_eight_shared_edges() {
        let mut a = Serial::default();
        let mut b = Serial::default();
        a.set_data(0xA5);
        b.set_data(0x3C);
        a.set_control(0x81);
        b.set_control(0x80);

        for edge in 1..=8 {
            let (a_out, b_out) = (a.out_bit(), b.out_bit());
            assert_eq!(a.shift_in(b_out), edge == 8);
            assert_eq!(b.shift_in(a_out), edge == 8);
            if edge == 1 {
                assert_eq!((a.data(), b.data()), (0x4A, 0x79));
            }
        }
        assert_eq!((a.control(), b.control()), (0x7F, 0x7E));
        assert!(!a.uses_internal_clock());
        assert!(!a.shift_in(true));
        assert!(!b.shift_in(false));
        assert_eq!((a.data(), b.data()), (0x3C, 0xA5));
    }

    #[test]
    fn cancellation_stops_shifts_and_restart_requires_eight_new_edges() {
        let mut port = Serial::default();
        port.set_data(0xA5);
        port.set_control(0x81);
        assert!(!port.shift_in(true));
        port.set_control(0x01);
        assert!(!port.uses_internal_clock());
        assert!(!port.shift_in(false));
        assert_eq!(port.data(), 0x4B);

        port.set_control(0x81);
        assert!(!port.shift_in(false));
        port.set_control(0x81);
        assert_eq!(port.data(), 0x96);
        for _ in 0..7 {
            assert!(!port.shift_in(true));
        }
        assert!(port.shift_in(true));
        assert_eq!(port.data(), 0xFF);
    }
}
