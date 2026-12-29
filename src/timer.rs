/// DMG divider in T-cycles. Even the fastest TIMA input (bit 3) can only
/// change once during an aligned, four-dot M-cycle.
pub(crate) struct Timer {
    divider: u16,
    tima: u8,
    tma: u8,
    tac: u8,
    reload: Reload,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reload {
    Idle,
    Overflow,
    Reloading,
}

crate::state::fields!(
    Timer {
        divider,
        tima,
        tma,
        tac,
        reload
    },
    |t| t.divider & 3 == 0 && t.tac <= 7
);

impl crate::state::State for Reload {
    fn encode(&self, out: &mut Vec<u8>) {
        out.push(match self {
            Self::Idle => 0,
            Self::Overflow => 1,
            Self::Reloading => 2,
        });
    }

    fn decode(&mut self, input: &mut &[u8]) -> std::io::Result<()> {
        let mut value = 0u8;
        value.decode(input)?;
        *self = match value {
            0 => Self::Idle,
            1 => Self::Overflow,
            2 => Self::Reloading,
            _ => return Err(crate::state::invalid("invalid timer reload phase")),
        };
        Ok(())
    }
}

impl Timer {
    pub(crate) fn after_boot() -> Self {
        Self {
            // DMG ABC: DIV first reads $AC at the end of M-cycle 14
            // (entry NOP + JP, six NOPs, LDH in mooneye boot_div).
            divider: 0xAC00 - 14 * 4,
            tima: 0,
            tma: 0,
            tac: 0,
            reload: Reload::Idle,
        }
    }

    fn input(&self) -> bool {
        let bit = [9, 3, 5, 7][usize::from(self.tac & 3)];
        self.tac & 4 != 0 && self.divider & (1 << bit) != 0
    }

    // Both the clock and writes to DIV/TAC can take the gated input low.
    fn falling_edge(&mut self, was_high: bool) {
        if was_high && !self.input() {
            self.tima = self.tima.wrapping_add(1);
            if self.tima == 0 {
                self.reload = Reload::Overflow;
            }
        }
    }

    /// Advance one M-cycle, returning the timer interrupt request.
    pub(crate) fn tick(&mut self, tac_write: Option<u8>) -> bool {
        let request = self.reload == Reload::Overflow;
        self.reload = if request {
            self.tima = self.tma;
            Reload::Reloading
        } else {
            Reload::Idle
        };
        // A CPU write changes the gate before this cycle's divider edge.
        // Any overflow it causes belongs to this cycle, not the previous one
        // (mooneye timer/rapid_toggle pairs these two boundary cases).
        if let Some(value) = tac_write {
            self.write(0xFF07, value);
        }
        let high = self.input();
        self.divider = self.divider.wrapping_add(4);
        self.falling_edge(high);
        request
    }

    pub(crate) fn read(&self, addr: u16) -> u8 {
        match addr {
            0xFF04 => (self.divider >> 8) as u8,
            0xFF05 => self.tima,
            0xFF06 => self.tma,
            0xFF07 => self.tac | 0xF8,
            _ => unreachable!("not a timer register"),
        }
    }

    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        let high = self.input();
        match addr {
            0xFF04 => self.divider = 0,
            0xFF05 => {
                // Writing during overflow cancels the reload. During the
                // following cycle TMA drives TIMA, overriding a TIMA write.
                if self.reload != Reload::Reloading {
                    self.tima = value;
                    self.reload = Reload::Idle;
                }
            }
            0xFF06 => {
                self.tma = value;
                if self.reload == Reload::Reloading {
                    self.tima = value;
                }
            }
            0xFF07 => self.tac = value & 7,
            _ => unreachable!("not a timer register"),
        }
        self.falling_edge(high);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dmg_entry_counts_down_to_the_first_div_edge_then_full_periods() {
        let mut timer = Timer::after_boot();
        for cycle in 0..=78 {
            let expected = match cycle {
                0..=13 => 0xAB,
                14..=77 => 0xAC,
                _ => 0xAD,
            };
            assert_eq!(timer.read(0xFF04), expected, "M-cycle {cycle}");
            assert!(!timer.tick(None));
        }
    }

    fn running(tac: u8) -> Timer {
        let mut timer = Timer::after_boot();
        timer.write(0xFF04, 0xFF);
        timer.write(0xFF07, tac);
        timer
    }

    #[test]
    fn all_clock_selects_use_the_counter_not_an_independent_countdown() {
        for (tac, period) in [(4, 256), (5, 4), (6, 16), (7, 64), (1, 1024)] {
            let mut timer = running(tac);
            assert_eq!(timer.read(0xFF07), 0xF8 | tac);
            for cycle in 1..=512 {
                assert!(!timer.tick(None));
                assert_eq!(timer.read(0xFF04), (cycle / 64) as u8);
                assert_eq!(timer.read(0xFF05), (cycle / period) as u8);
            }
        }
    }

    #[test]
    fn div_reset_disable_and_frequency_change_only_count_falling_edges() {
        for (addr, value) in [(0xFF04, 99), (0xFF07, 1), (0xFF07, 6)] {
            for cycles in [1, 2] {
                let mut timer = running(5);
                for _ in 0..cycles {
                    timer.tick(None);
                }
                timer.write(addr, value);
                assert_eq!(timer.tima, u8::from(cycles == 2));
                timer.write(0xFF07, 5);
                assert_eq!(timer.tima, u8::from(cycles == 2));
            }
        }
    }

    #[test]
    fn enable_on_a_falling_edge_counts_and_disable_overflow_waits_one_cycle() {
        let mut timer = running(0);
        for _ in 0..3 {
            timer.tick(None);
        }
        assert!(!timer.tick(Some(5)));
        assert_eq!(timer.tima, 1);
        timer.write(0xFF05, 0xFF);
        timer.tick(None);
        timer.tick(None);
        assert!(!timer.tick(Some(0)));
        assert_eq!(timer.tima, 0);
        assert!(timer.tick(None));
    }

    fn overflow() -> Timer {
        let mut timer = running(5);
        timer.write(0xFF05, 0xFF);
        timer.write(0xFF06, 0x42);
        for _ in 0..4 {
            assert!(!timer.tick(None));
        }
        assert_eq!(timer.tima, 0);
        timer
    }

    #[test]
    fn tima_writes_cancel_pending_but_not_current_reload() {
        let mut timer = overflow();
        timer.write(0xFF05, 9);
        assert!(!timer.tick(None));
        assert_eq!(timer.tima, 9);

        let mut timer = overflow();
        assert!(timer.tick(None));
        timer.write(0xFF05, 9);
        assert_eq!(timer.tima, 0x42);
        assert!(!timer.tick(None));
        timer.write(0xFF05, 9);
        assert_eq!(timer.tima, 9);
    }

    #[test]
    fn tma_is_visible_throughout_reload() {
        let mut timer = overflow();
        timer.write(0xFF06, 7);
        assert!(timer.tick(None));
        assert_eq!(timer.tima, 7);
        timer.write(0xFF06, 8);
        assert_eq!(timer.tima, 8);
    }
}
