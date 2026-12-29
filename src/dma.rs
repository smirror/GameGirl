/// FF46 is readable immediately but its new page takes effect after one
/// more M-cycle. During that cycle an older transfer keeps running.
pub(crate) struct OamDma {
    page: u8,
    pending: bool,
    next: Option<u16>,
}

crate::state::fields!(
    OamDma {
        page,
        pending,
        next
    },
    |d| d
        .next
        .is_none_or(|addr| addr < 0xE000 && (addr as u8) < 0xA0)
);

impl OamDma {
    pub(crate) fn after_boot() -> Self {
        Self {
            page: 0xFF,
            pending: false,
            next: None,
        }
    }

    pub(crate) fn page(&self) -> u8 {
        self.page
    }

    pub(crate) fn start(&mut self, page: u8) {
        self.page = page;
        self.pending = true;
    }

    /// Source address for the current M-cycle; the low byte is the OAM index.
    pub(crate) fn tick(&mut self) -> Option<u16> {
        let source = self.next;
        self.next = if self.pending {
            self.pending = false;
            // DMG pages E0-FF mirror C0-DF, including FE/FF (not OAM/I/O).
            let page = if self.page >= 0xE0 {
                self.page - 0x20
            } else {
                self.page
            };
            Some(u16::from(page) << 8)
        } else {
            source
                .filter(|addr| addr & 0xFF < 0x9F)
                .map(|addr| addr + 1)
        };
        source
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_and_restart_keep_the_previous_cycle_on_the_bus() {
        let mut dma = OamDma::after_boot();
        dma.start(0x80);
        assert_eq!(dma.tick(), None);
        assert_eq!(dma.tick(), Some(0x8000));
        dma.start(0xFF);
        assert_eq!(dma.page(), 0xFF);
        assert_eq!(dma.tick(), Some(0x8001));
        for offset in 0..160 {
            assert_eq!(dma.tick(), Some(0xDF00 + offset));
        }
        assert_eq!(dma.tick(), None);
    }
}
