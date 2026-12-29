//! One loaded ROM and its host persistence handles. No writes on Drop.
use game_girl::cartridge::load_cartridge_file;
use game_girl::save::{load_snapshot, save_snapshot, BatterySave};
use game_girl::GameBoy;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct Session {
    pub(super) path: PathBuf,
    pub(super) gb: GameBoy,
    battery: Option<(PathBuf, BatterySave)>,
}

pub(super) enum Seat {
    Left,
    Right,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|e| format!("RTC clock unavailable: {e}"))
}

impl Session {
    pub(super) fn open(path: &Path, camera: Option<&str>) -> Result<Self, String> {
        Self::with_battery(path, camera, ".ggsav")
    }

    // Give each seat its own slot even when both players choose the same file.
    pub(super) fn linked(path: &Path, seat: Seat) -> Result<Self, String> {
        let suffix = match seat {
            Seat::Left => ".p1.ggsav",
            Seat::Right => ".p2.ggsav",
        };
        Self::with_battery(path, None, suffix)
    }

    fn with_battery(path: &Path, camera: Option<&str>, suffix: &str) -> Result<Self, String> {
        if !crate::is_supported_rom_path(path) || !path.is_file() {
            return Err("Choose a .gb or .gbc file".into());
        }
        let mut cart = load_cartridge_file(path).map_err(|e| e.to_string())?;
        let battery = if cart.has_battery() {
            let save = sibling(path, suffix);
            let handle = BatterySave::load(&save, &mut cart, now()?)
                .map_err(|e| format!("could not load '{}': {e}", save.display()))?;
            Some((save, handle))
        } else {
            None
        };
        if let Some(device) = camera {
            if cart.header.cartridge_type_code != 0xFC {
                return Err("--camera requires a Camera cartridge".into());
            }
            cart.set_camera_frame(&super::devices::camera(device)?);
        }
        Ok(Self {
            path: path.to_owned(),
            gb: GameBoy::new(cart),
            battery,
        })
    }

    pub(super) fn flush(&mut self) -> Result<(), String> {
        if let Some((path, save)) = &mut self.battery {
            save.flush(self.gb.bus().cartridge(), now()?)
                .map_err(|e| format!("could not save '{}': {e}", path.display()))?;
        }
        Ok(())
    }

    pub(super) fn title(&self) -> String {
        let model = if self.gb.color_frame().is_some() {
            "CGB"
        } else {
            "DMG"
        };
        format!(
            "GameGirl  |  {model}  |  {}",
            self.path.file_name().unwrap_or_default().to_string_lossy()
        )
    }

    pub(super) fn restore(&mut self) -> Result<(), String> {
        load_snapshot(sibling(&self.path, ".ggstate"), &mut self.gb)
            .map_err(|e| format!("Cannot load state: {e}"))
    }

    pub(super) fn snapshot(&self) -> Result<(), String> {
        save_snapshot(sibling(&self.path, ".ggstate"), &self.gb)
            .map_err(|e| format!("Cannot save state: {e}"))
    }
}
