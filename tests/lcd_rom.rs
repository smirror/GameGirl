use game_girl::cartridge::{load_cartridge_file, Cartridge};
use game_girl::{GameBoy, FRAME_M_CYCLES, SCREEN_HEIGHT, SCREEN_WIDTH};
use std::path::Path;

fn run_to(gb: &mut GameBoy, name: &str, target: u16, limit: u64) {
    while gb.cpu().pc != target && gb.m_cycles() < limit {
        gb.step()
            .unwrap_or_else(|e| panic!("{name}: {e} at {} M-cycles", gb.m_cycles()));
    }
    assert!(
        gb.cpu().pc == target && gb.m_cycles() <= limit,
        "{name}: timeout waiting for {target:04X}, PC={:04X} at {} M-cycles",
        gb.cpu().pc,
        gb.m_cycles()
    );
}

#[test]
fn hello_world_waits_for_vblank_then_copies_both_vram_regions_with_lcd_off() {
    const NAME: &str = "roms/hello-world/hello-world.gb";
    const LIMIT: u64 = 60_000;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(NAME);
    let mut gb = GameBoy::new(load_cartridge_file(path).unwrap());
    for cycles in [4, 2, 4] {
        assert_eq!(gb.step().unwrap().m_cycles, cycles);
    }
    assert_eq!((gb.cpu().pc, gb.m_cycles()), (0x0155, 10));
    assert_eq!(gb.step().unwrap().m_cycles, 4);
    assert_eq!(gb.cpu().a, gb.bus().read8(0xFF44));
    assert!(gb.cpu().a < 144);
    run_to(&mut gb, NAME, 0x015D, LIMIT); // WaitVBlank fell through.
    assert_eq!(gb.bus().read8(0xFF44), 144);
    assert_ne!(gb.bus().read8(0xFF40) & 0x80, 0);

    // Entry points and transfer sizes from hello-world.asm and this ROM's LD pairs.
    let transfers = [
        (0x016B, 0x0193, 0x9000, 0x460),
        (0x017D, 0x05F3, 0x9800, 0x240),
    ];
    for (entry, source, destination, len) in transfers {
        run_to(&mut gb, NAME, entry, LIMIT);
        assert_eq!(gb.bus().read8(0xFF40) & 0x80, 0);
        assert_eq!(
            (gb.cpu().de(), gb.cpu().hl(), gb.cpu().bc()),
            (source, destination, len)
        );
    }
    run_to(&mut gb, NAME, 0x0190, LIMIT); // Done: JP Done
    assert_eq!(
        (gb.bus().read8(0xFF40), gb.bus().read8(0xFF47)),
        (0x81, 0xE4)
    );
    for (_, source, destination, len) in transfers {
        for i in 0..len {
            assert_eq!(
                gb.bus().read8(destination + i),
                gb.bus().read8(source + i),
                "VRAM {:04X}",
                destination + i
            );
        }
    }
    assert_eq!(gb.step().unwrap().m_cycles, 4);
    assert_eq!(gb.cpu().pc, 0x0190);
}

fn next_vblank(gb: &mut GameBoy) {
    let start = gb.m_cycles();
    while gb.m_cycles() - start < FRAME_M_CYCLES {
        if gb.step().unwrap().frame_ready {
            assert_eq!(gb.bus().read8(0xFF44), 144);
            return;
        }
    }
    panic!(
        "no VBlank at PC={:04X}, {} M-cycles",
        gb.cpu().pc,
        gb.m_cycles()
    );
}

#[test]
fn hello_world_matches_the_reference_image_after_the_blank_restart_frame() {
    const NAME: &str = "roms/hello-world/hello-world.gb";
    let mut gb = GameBoy::new(load_cartridge_file(NAME).unwrap());
    run_to(&mut gb, NAME, 0x0190, 60_000);
    next_vblank(&mut gb);
    assert!(gb.frame().iter().flatten().all(|&p| p == 0));
    let first = gb.m_cycles();
    next_vblank(&mut gb);
    assert_eq!(gb.m_cycles() - first, FRAME_M_CYCLES);

    // Independently assembled from Tiles and Tilemap in hello-world.asm,
    // with the source's identity palette. No emulator output in the oracle.
    let expected = include_bytes!("fixtures/hello-world.pgm")
        .strip_prefix(b"P5\n160 144\n255\n")
        .unwrap();
    assert_eq!(expected.len(), SCREEN_WIDTH * SCREEN_HEIGHT);
    for (i, (&shade, &intensity)) in gb.frame().iter().flatten().zip(expected).enumerate() {
        assert_eq!(
            255 - 85 * shade,
            intensity,
            "pixel ({}, {})",
            i % SCREEN_WIDTH,
            i / SCREEN_WIDTH
        );
    }
    assert_eq!(gb.m_cycles() - first, FRAME_M_CYCLES);
    assert!(!gb.step().unwrap().frame_ready);
}

// The checked-in mooneye build reports its result at quit@serial_dump, not
// every LD B,B. Both the early breakpoint and the failure signature matter.
const PASS: [u16; 3] = [0x0305, 0x080D, 0x1522];
const FAIL: [u16; 3] = [0x4242; 3];

fn assert_report(name: &str, cartridge: Cartridge, report: u16, expected: [u16; 3], limit: u64) {
    let mut gb = GameBoy::new(cartridge);
    // Reserve the last cycle of the budget for LD B,B itself.
    run_to(&mut gb, name, report, limit - 1);
    assert_eq!(gb.bus().read8(report), 0x40, "{name}: expected LD B,B");
    assert_eq!(gb.step().unwrap().m_cycles, 1);
    let cpu = gb.cpu();
    assert_eq!(cpu.pc, report + 1);
    let result = [cpu.bc(), cpu.de(), cpu.hl()];
    let verdict = match result {
        PASS => "PASS",
        FAIL => "FAIL",
        _ => "unknown register signal",
    };
    assert_eq!(
        result,
        expected,
        "{name}: {verdict} at PC={report:04X}, {} M-cycles",
        gb.m_cycles()
    );
}

fn check_mooneye(name: &str) {
    check_suite("acceptance", name);
}

fn check_suite(suite: &str, name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("roms/mooneye")
        .join(suite)
        .join(name)
        .with_extension("gb");
    let symbols = std::fs::read_to_string(path.with_extension("sym")).unwrap();
    let report = symbols
        .lines()
        .find_map(|line| {
            let addr = line
                .strip_suffix(" quit@serial_dump")?
                .strip_prefix("01:")?;
            u16::from_str_radix(addr, 16).ok()
        })
        .expect("missing quit@serial_dump in mooneye symbols");
    // The mapper suite sweeps entire register ranges. Its longest case,
    // mbc2/bits_ramg, needs over 6.2 million M-cycles to report a result.
    let limit = if name == "ppu/intr_2_mode0_timing_sprites" {
        // Two timed scans per OAM configuration, each aligned to a new frame.
        10_000_000
    } else if suite == "emulator-only" {
        7_000_000
    } else {
        1_200_000
    };
    assert_report(
        name,
        load_cartridge_file(path).unwrap(),
        report,
        PASS,
        limit,
    );
}

#[test]
fn mooneye_reg_f_reports_a_real_verdict() {
    check_mooneye("bits/reg_f");
    // Change the input to the first POP AF, not the result-reporting code.
    let mut bad = include_bytes!("../roms/mooneye/acceptance/bits/reg_f.gb").to_vec();
    assert_eq!(&bad[0x153..0x155], &[0x1E, 0xFF]);
    bad[0x154] = 0;
    assert_report(
        "reg_f control",
        Cartridge::from_bytes(bad).unwrap(),
        0x4A81,
        FAIL,
        1_200_000,
    );
}

#[test]
fn mooneye_ppu_lcd_startup_reads() {
    check_mooneye("ppu/lcdon_timing-GS");
}

#[test]
fn mooneye_ppu_lcd_startup_writes() {
    check_mooneye("ppu/lcdon_write_timing-GS");
}

#[test]
fn mooneye_ppu_lyc_power_edges() {
    check_mooneye("ppu/stat_lyc_onoff");
}

#[test]
fn mooneye_ppu_vblank_stat() {
    check_mooneye("ppu/vblank_stat_intr-GS");
}

#[test]
fn mooneye_ppu_hblank_scroll() {
    check_mooneye("ppu/hblank_ly_scx_timing-GS");
}

#[test]
fn mooneye_ppu_interrupts_and_read_ports() {
    for name in [
        "intr_2_mode0_timing",
        "intr_2_mode3_timing",
        "intr_2_oam_ok_timing",
        "intr_2_0_timing",
        "intr_1_2_timing-GS",
        "stat_irq_blocking",
    ] {
        check_mooneye(&format!("ppu/{name}"));
    }
}

#[test]
fn mooneye_ppu_sprite_fetch() {
    check_mooneye("ppu/intr_2_mode0_timing_sprites");
}

#[test]
fn mooneye_timer_acceptance() {
    for name in [
        "div_write",
        "rapid_toggle",
        "tim00",
        "tim01",
        "tim10",
        "tim11",
        "tim00_div_trigger",
        "tim01_div_trigger",
        "tim10_div_trigger",
        "tim11_div_trigger",
        "tima_reload",
        "tima_write_reloading",
        "tma_write_reloading",
    ] {
        check_mooneye(&format!("timer/{name}"));
    }
}

#[test]
fn mooneye_banked_cartridges() {
    for (controller, cases) in [
        (
            "mbc1",
            &[
                "bits_bank1",
                "bits_bank2",
                "bits_mode",
                "bits_ramg",
                "multicart_rom_8Mb",
                "ram_256kb",
                "ram_64kb",
                "rom_512kb",
                "rom_1Mb",
                "rom_2Mb",
                "rom_4Mb",
                "rom_8Mb",
                "rom_16Mb",
            ][..],
        ),
        (
            "mbc2",
            &[
                "bits_ramg",
                "bits_romb",
                "bits_unused",
                "ram",
                "rom_512kb",
                "rom_1Mb",
                "rom_2Mb",
            ][..],
        ),
        (
            "mbc5",
            &[
                "rom_512kb",
                "rom_1Mb",
                "rom_2Mb",
                "rom_4Mb",
                "rom_8Mb",
                "rom_16Mb",
                "rom_32Mb",
                "rom_64Mb",
            ][..],
        ),
    ] {
        for name in cases {
            check_suite("emulator-only", &format!("{controller}/{name}"));
        }
    }
}

#[test]
fn mooneye_oam_dma_acceptance() {
    for name in [
        "oam_dma/basic",
        "oam_dma/reg_read",
        "oam_dma/sources-GS",
        "oam_dma_start",
        "oam_dma_restart",
        "oam_dma_timing",
    ] {
        check_mooneye(name);
    }
}

#[test]
fn mooneye_instruction_bus_timing() {
    // These programs align an operand or stack access with DMA releasing OAM.
    for name in [
        "add_sp_e_timing",
        "call_cc_timing",
        "call_cc_timing2",
        "call_timing",
        "call_timing2",
        "jp_cc_timing",
        "jp_timing",
        "ld_hl_sp_e_timing",
        "pop_timing",
        "push_timing",
        "ret_cc_timing",
        "ret_timing",
        "reti_timing",
        "rst_timing",
    ] {
        check_mooneye(name);
    }
}

#[test]
fn mooneye_boot_regs_dmg_abc() {
    check_mooneye("boot_regs-dmgABC");
}

#[test]
fn mooneye_boot_div_dmg_abc_mgb() {
    check_mooneye("boot_div-dmgABCmgb");
}

#[test]
fn mooneye_interrupts_ie_push() {
    check_mooneye("interrupts/ie_push");
}

#[test]
fn mooneye_cpu_and_interrupt_acceptance() {
    for name in [
        "instr/daa",
        "div_timing",
        "di_timing-GS",
        "ei_timing",
        "ei_sequence",
        "rapid_di_ei",
        "if_ie_registers",
        "intr_timing",
        "reti_intr_timing",
        "halt_ime0_ei",
        "halt_ime0_nointr_timing",
        "halt_ime1_timing",
        "halt_ime1_timing2-GS",
    ] {
        check_mooneye(name);
    }
}
