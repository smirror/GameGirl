#[path = "../examples/device_roms/programs.rs"]
mod programs;

#[cfg(all(feature = "window", unix))]
#[path = "device_roms/host.rs"]
mod host;

use game_girl::cartridge::Cartridge;
use game_girl::link::Printer;
use game_girl::{Button, GameBoy, FRAME_M_CYCLES};

fn run(gb: &mut GameBoy, cycles: u64) {
    let end = gb.m_cycles() + cycles;
    while gb.m_cycles() < end {
        gb.step().unwrap();
    }
}

#[test]
fn camera_capture_is_centered_and_quantized_by_the_cartridge() {
    let mut cart = Cartridge::from_bytes(programs::camera()).unwrap();
    let sensor = std::array::from_fn(|i| ((i * 53 + i / 128 * 17) % 256) as u8);
    cart.set_camera_frame(&sensor);
    let mut gb = GameBoy::new(cart);
    run(&mut gb, 12 * FRAME_M_CYCLES);
    assert!(gb.cpu().halted());
    for (y, row) in gb.frame().iter().enumerate() {
        for (x, &shade) in row.iter().enumerate() {
            let expected = if (16..144).contains(&x) && (16..128).contains(&y) {
                3 - sensor[(y - 16) * 128 + x - 16] / 64
            } else {
                0
            };
            assert_eq!(shade, expected, "pixel ({x}, {y})");
        }
    }
}

#[test]
fn only_holding_a_powers_the_motor_and_inverts_the_letter() {
    let mut gb = GameBoy::new(Cartridge::from_bytes(programs::rumble()).unwrap());
    gb.set_button(Button::Right, true); // Shares the A line on the other row.
    gb.set_button(Button::B, true);
    run(&mut gb, 8 * FRAME_M_CYCLES);
    let released = *gb.frame();
    assert_eq!((released[0][0], released[40][80]), (0, 3));
    assert!(!gb.bus().cartridge().rumble_on());
    gb.set_button(Button::A, true);
    run(&mut gb, 3 * FRAME_M_CYCLES);
    assert!(gb.bus().cartridge().rumble_on());
    assert_eq!(*gb.frame(), released.map(|row| row.map(|shade| 3 - shade)));
    gb.set_button(Button::A, false);
    run(&mut gb, 3 * FRAME_M_CYCLES);
    assert!(!gb.bus().cartridge().rumble_on());
    assert_eq!(*gb.frame(), released);
}

#[test]
fn printer_link_transfers_the_displayed_test_card_once() {
    let mut gb = GameBoy::new(Cartridge::from_bytes(programs::printer()).unwrap());
    let mut printer = Printer::default();
    let mut wire = Vec::new();
    let mut bits = 0;
    let mut byte = 0;
    while !gb.cpu().halted() {
        assert!(gb.m_cycles() < 3_000_000, "ROM timed out");
        if let Some(bit) = printer.step(&mut gb).unwrap().serial_bit {
            byte = byte << 1 | u8::from(bit);
            bits += 1;
            if bits == 8 {
                wire.push(byte);
                bits = 0;
            }
        }
    }
    let mut pos = 0;
    for (command, length, status) in [
        (1, 0, 0),
        (4, 640, 0),
        (4, 640, 8),
        (4, 640, 8),
        (4, 640, 8),
        (4, 0, 8),
        (2, 4, 8),
        (15, 0, 6),
        (15, 0, 4),
    ] {
        assert_eq!(&wire[pos..pos + 4], &[0x88, 0x33, command, 0]);
        assert_eq!(u16::from_le_bytes([wire[pos + 4], wire[pos + 5]]), length);
        pos += 10 + usize::from(length);
        let reply = 0xC000 + pos as u16 - 2;
        assert_eq!(gb.bus().read8(reply), 0x81);
        assert_eq!(gb.bus().read8(reply + 1), status);
    }
    assert_eq!((pos, bits), (wire.len(), 0));
    let page = printer.take_page().unwrap();
    assert!(printer.take_page().is_none());
    assert_eq!((page.width, page.height, page.luma.len()), (160, 64, 10240));
    for (pixel, &shade) in page.luma.iter().zip(gb.frame()[40..104].iter().flatten()) {
        assert_eq!(*pixel, 255 - 85 * shade);
    }
    assert_eq!(
        [20, 60, 100, 140].map(|x| page.luma[55 * 160 + x]),
        [255, 170, 85, 0]
    );
}
