use super::*;
use crate::{bus::Bus, cartridge::Cartridge};

fn powered() -> Apu {
    let mut apu = Apu::default();
    apu.write(0xFF26, 0x80);
    apu
}

#[test]
fn power_clears_controls_but_retains_wave_ram_and_accepts_length_writes() {
    let mut apu = Apu::after_boot(false);
    assert_eq!(apu.read(0xFF26), 0xF1);
    assert_eq!(apu.read(0xFF11), 0xBF);
    assert_eq!(apu.read(0xFF12), 0xF3);
    apu.write(0xFF33, 0x6B);
    apu.write(0xFF26, 0);
    apu.write(0xFF11, 0xFF);
    apu.write(0xFF12, 0xA1);
    apu.write(0xFF25, 0xFF);
    assert_eq!(apu.read(0xFF26), 0x70);
    apu.write(0xFF26, 0xFF);
    assert_eq!(apu.read(0xFF26), 0xF0);
    assert_eq!(apu.read(0xFF11), 0x3F);
    assert_eq!(apu.channels[0].length, 1);
    assert_eq!(apu.read(0xFF12), 0);
    assert_eq!(apu.read(0xFF25), 0);
    assert_eq!(apu.read(0xFF33), 0x6B);
}

#[test]
fn only_dmg_retains_lengths_and_accepts_writes_while_off() {
    for color in [false, true] {
        let mut apu = Apu::after_boot(color);
        for addr in [0xFF11, 0xFF16, 0xFF1B, 0xFF20] {
            apu.write(addr, 0xFF);
        }
        apu.write(0xFF26, 0);
        apu.write(0xFF20, 62);
        apu.write(0xFF26, 0x80);
        let lengths = apu.channels.each_ref().map(|ch| ch.length);
        assert_eq!(lengths, if color { [0; 4] } else { [1, 1, 1, 2] });
    }
}

#[test]
fn div_falling_edges_including_reset_clock_length_on_the_bus() {
    let mut bus = Bus::new(Cartridge::from_bytes(vec![0; 0x8000]).unwrap());
    bus.write8(0xFF04, 0);
    bus.write8(0xFF26, 0);
    bus.write8(0xFF26, 0x80);
    bus.write8(0xFF16, 62);
    bus.write8(0xFF17, 0xF0);
    bus.write8(0xFF19, 0xC0);
    for _ in 0..1024 {
        bus.idle();
    }
    bus.write8(0xFF04, 0); // step 0: length 2 -> 1
    bus.write8(0xFF04, 0); // already low
    for _ in 0..4095 {
        bus.idle();
    }
    assert_eq!(bus.read8(0xFF26), 0xF2);
    bus.idle(); // step 2: length 1 -> 0
    assert_eq!(bus.read8(0xFF26), 0xF0);
}

#[test]
fn extra_length_clock_precedes_trigger_and_dac_gates_status_not_reload() {
    let mut apu = powered();
    apu.clock_sequencer();
    apu.write(0xFF1B, 255);
    apu.write(0xFF1E, 0xC0);
    assert_eq!(apu.channels[2].length, 255);
    apu.write(0xFF1A, 0x80);
    assert_eq!(apu.read(0xFF26), 0xF0);
    apu.write(0xFF1E, 0xC0);
    assert_eq!(apu.read(0xFF26), 0xF4);
    apu.write(0xFF1A, 0);
    assert_eq!(apu.read(0xFF26), 0xF0);
}

#[test]
fn pulse_duty_counts_and_frequency_reload_use_machine_cycles() {
    let mut apu = powered();
    apu.write(0xFF17, 0xA0);
    apu.write(0xFF18, 0xFE);
    for (duty, expected) in [1, 2, 4, 6].into_iter().enumerate() {
        apu.write(0xFF16, (duty as u8) << 6);
        apu.write(0xFF19, 0x87);
        let mut high = 0;
        for _ in 0..8 {
            let sample = apu.pulses[1].sample(apu.channels[1].regs[1]);
            high += usize::from(sample > 0);
            apu.tick();
            assert_eq!(apu.pulses[1].sample(apu.channels[1].regs[1]), sample);
            apu.tick();
        }
        assert_eq!(high, expected);
    }
}

#[test]
fn sweep_uses_shadow_frequency_and_checks_overflow_again_after_update() {
    let mut apu = powered();
    apu.write(0xFF10, 0x11);
    apu.write(0xFF12, 0xF0);
    apu.write(0xFF14, 0x85); // 0x500 -> 0x780 -> overflow
    apu.write(0xFF13, 0x20);
    apu.clock_sequencer();
    apu.clock_sequencer();
    assert_eq!(apu.read(0xFF26), 0xF1);
    apu.clock_sequencer();
    assert_eq!(apu.channels[0].frequency(), 0x780);
    assert_eq!(apu.read(0xFF26), 0xF0);
    apu.write(0xFF10, 0x19);
    apu.write(0xFF14, 0x87);
    assert_eq!(apu.read(0xFF26), 0xF1);
    apu.write(0xFF10, 0x11);
    assert_eq!(apu.read(0xFF26), 0xF0);
}

#[test]
fn envelope_ticks_at_64_hz_saturating_without_disabling_channels() {
    let mut apu = powered();
    apu.write(0xFF12, 0x12);
    apu.write(0xFF14, 0x80);
    apu.write(0xFF21, 0xE9);
    apu.write(0xFF23, 0x80);
    for i in 1..=24 {
        apu.clock_sequencer();
        assert_eq!(apu.pulses[0].envelope.level, if i < 16 { 1 } else { 0 });
        assert_eq!(apu.noise.envelope.level, if i < 8 { 14 } else { 15 });
    }
    assert_eq!(apu.read(0xFF26), 0xF9);
}

#[test]
fn noise_width_selects_seven_or_fifteen_bit_feedback() {
    let mut apu = powered();
    apu.write(0xFF21, 0xA0);
    for (polynomial, width) in [(0, 15), (8, 7)] {
        apu.write(0xFF22, polynomial);
        apu.write(0xFF23, 0x80);
        for _ in 0..(width * 2) {
            assert_eq!(apu.noise.sample(), -10);
            apu.tick();
        }
        assert_eq!(apu.noise.sample(), 10);
    }
    assert_eq!(Noise::period(0x37), 28 << 3);
}

#[test]
fn wave_fetch_redirects_ram_access_and_latches_nibbles_before_scaling() {
    let mut apu = powered();
    apu.write(0xFF30, 0x41);
    apu.write(0xFF31, 0xEC);
    apu.write(0xFF1A, 0x80);
    apu.write(0xFF1D, 0xFD);
    apu.write(0xFF1E, 0x87);
    assert_eq!(apu.read(0xFF30), 0xFF);
    apu.write(0xFF30, 0x99);
    for _ in 0..3 {
        apu.tick();
    }
    assert_eq!(apu.read(0xFF3F), 0x41);
    apu.write(0xFF3F, 0xA3);
    assert_eq!(apu.wave.sample(0x20), -13);
    apu.tick();
    apu.tick();
    assert_eq!(apu.wave.sample(0x20), 13);
    assert_eq!(apu.wave.sample(0x40), 6);
    assert_eq!(apu.wave.sample(0x60), 3);
    assert_eq!(apu.wave.sample(0), 0);
    apu.write(0xFF1A, 0);
    assert_eq!(apu.read(0xFF30), 0xA3);
}

#[test]
fn cgb_redirects_wave_reads_and_writes_between_fetches() {
    let mut apu = Apu::after_boot(true);
    apu.write(0xFF31, 0xBC);
    apu.write(0xFF1A, 0x80);
    apu.write(0xFF1D, 0xFC);
    apu.write(0xFF1E, 0x87);
    for _ in 0..6 {
        apu.tick(); // 12 timer clocks; second sample fetched at 11
    }
    assert_eq!(apu.read(0xFF3F), 0xBC);
    apu.write(0xFF30, 0xAB);
    apu.write(0xFF1A, 0);
    assert_eq!(apu.read(0xFF31), 0xAB);
}

#[test]
fn wave_snapshot_restores_fetch_phase_but_retrigger_corruption_depends_on_hardware() {
    use crate::state::State;

    let mut apu = Apu::after_boot(false);
    apu.write(0xFF30, 0x12);
    apu.write(0xFF31, 0x34);
    apu.write(0xFF1A, 0x80);
    apu.write(0xFF1D, 0xFC);
    apu.write(0xFF1E, 0x87);
    for _ in 0..5 {
        apu.tick(); // one timer clock before fetching byte 1
    }
    let mut state = Vec::new();
    apu.encode(&mut state);
    for color in [false, true] {
        let mut restored = Apu::after_boot(color);
        restored.decode(&mut state.as_slice()).unwrap();
        restored.write(0xFF1E, 0x87);
        restored.write(0xFF1A, 0);
        assert_eq!(restored.read(0xFF30), if color { 0x12 } else { 0x34 });
    }
}

#[test]
fn stereo_routing_gain_and_mute_are_independent_of_channel_status() {
    let mut apu = powered();
    // Two original pulse signals in opposite phases at the first sample.
    apu.write(0xFF11, 0x80);
    apu.write(0xFF12, 0x40);
    apu.write(0xFF14, 0x80);
    apu.write(0xFF17, 0x20);
    apu.write(0xFF19, 0x80);
    apu.write(0xFF24, 0x70);
    let mut out = vec![];
    for routing in [0x10, 0x02, 0x33, 0] {
        apu.write(0xFF25, routing);
        for _ in 0..22 {
            apu.tick();
        }
        apu.drain_audio(&mut out);
    }
    assert_eq!(out, [2048, 0, 0, -128, 1024, 128, 0, 0]);
    assert_eq!(apu.read(0xFF26), 0xF3);
    apu.write(0xFF25, 0x33);
    apu.write(0xFF26, 0);
    assert_eq!(apu.mix(), [0, 0]);
}

#[test]
fn sample_clock_retains_fractional_phase_and_headless_output_is_bounded() {
    let mut apu = Apu::default();
    let mut out = Vec::new();
    for i in 0..M_CYCLES_PER_SECOND {
        apu.tick();
        if i % 17003 == 0 {
            apu.drain_audio(&mut out);
        }
    }
    apu.drain_audio(&mut out);
    assert_eq!(out.len(), 2 * AUDIO_SAMPLE_RATE as usize);
    assert!(out.iter().all(|&s| s == 0));
    out.clear();
    for _ in 0..100_000 {
        apu.tick();
    }
    apu.drain_audio(&mut out);
    apu.drain_audio(&mut out);
    assert_eq!(out.len(), 2 * BUFFER_FRAMES);
}
