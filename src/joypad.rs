/// Physical DMG controls. The two groups share the four P1 input lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Right,
    Left,
    Up,
    Down,
    A,
    B,
    Select,
    Start,
}

#[derive(Default)]
pub(crate) struct Joypad {
    select: u8,
    pressed: u8,
}

crate::state::fields!(Joypad { select, pressed }, |pad| pad.select & !0x30 == 0);

impl Joypad {
    pub(crate) fn read(&self) -> u8 {
        let mut low = 0x0F;
        if self.select & 0x10 == 0 {
            low &= !self.pressed;
        }
        if self.select & 0x20 == 0 {
            low &= !(self.pressed >> 4);
        }
        0xC0 | self.select | low
    }

    // Switching rows with a key held can request an interrupt, but pressing
    // a second key on a line that is already low cannot.
    fn update(&mut self, select: u8, pressed: u8) -> bool {
        let before = self.read();
        self.select = select & 0x30;
        self.pressed = pressed;
        before & !self.read() & 0x0F != 0
    }

    pub(crate) fn write(&mut self, value: u8) -> bool {
        self.update(value, self.pressed)
    }

    pub(crate) fn set(&mut self, button: Button, down: bool) -> bool {
        let mask = 1 << button as u8;
        let state = if down {
            self.pressed | mask
        } else {
            self.pressed & !mask
        };
        self.update(self.select, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_buttons_are_active_low_on_the_selected_row_only() {
        use Button::*;
        for (buttons, row) in [
            ([Right, Left, Up, Down], 0x20),
            ([A, B, Select, Start], 0x10),
        ] {
            for (line, button) in buttons.into_iter().enumerate() {
                let mut pad = Joypad::default();
                assert_eq!(pad.read(), 0xCF);
                assert!(!pad.write(0xFF));
                assert!(!pad.set(button, true));
                assert_eq!(pad.read(), 0xFF);
                assert!(!pad.write(row ^ 0x30));
                assert!(pad.write(row));
                assert_eq!(pad.read(), (0xCF | row) & !(1 << line));
                assert!(!pad.set(button, true));
                assert!(!pad.write(row | 0xCF));
                assert!(!pad.set(button, false));
                assert_eq!(pad.read(), 0xCF | row);
            }
        }
    }

    #[test]
    fn selected_rows_share_lines_and_only_new_falling_edges_request_an_irq() {
        let mut pad = Joypad::default();
        assert!(pad.set(Button::Right, true));
        assert!(!pad.set(Button::A, true));
        assert!(pad.set(Button::B, true));
        assert_eq!(pad.read(), 0xCC);
        assert!(!pad.set(Button::Right, false));
        assert_eq!(pad.read(), 0xCC);
        assert!(!pad.write(0x20));
        assert_eq!(pad.read(), 0xEF);
        assert!(pad.write(0));
    }
}
