use game_girl::{cartridge, GameBoy};

#[path = "common/blargg.rs"]
mod blargg;

blargg::singles!("dmg_sound", new_dmg, |_, _| {},
    registers => "01-registers.gb",
    length_counter => "02-len ctr.gb",
    trigger => "03-trigger.gb",
    sweep => "04-sweep.gb",
    sweep_details => "05-sweep details.gb",
    overflow_on_trigger => "06-overflow on trigger.gb",
    length_sweep_sync => "07-len sweep period sync.gb",
    length_during_power => "08-len ctr during power.gb",
    wave_read => "09-wave read while on.gb",
    wave_trigger => "10-wave trigger while on.gb",
    registers_after_power => "11-regs after power.gb",
    wave_write => "12-wave write while on.gb",
);
