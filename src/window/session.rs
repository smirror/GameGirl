//! One loaded ROM and its host persistence handles. No writes on Drop.
use game_girl::cartridge::load_cartridge_file;
use game_girl::save::{load_snapshot, save_snapshot, BatterySave};
use game_girl::GameBoy;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct Session {
    pub(super) path: PathBuf,
    pub(super) gb: GameBoy,
    battery: Option<BatterySave>,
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
        if !crate::is_supported_rom_path(path) || !path.is_file() {
            return Err("Choose a .gb or .gbc file".into());
        }
        let mut cart = load_cartridge_file(path).map_err(|e| e.to_string())?;
        let save = sibling(path, ".ggsav");
        let battery = if cart.has_battery() {
            Some(
                BatterySave::load(&save, &mut cart, now()?)
                    .map_err(|e| format!("could not load '{}': {e}", save.display()))?,
            )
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
        if let Some(save) = &mut self.battery {
            save.flush(self.gb.bus().cartridge(), now()?).map_err(|e| {
                format!(
                    "could not save '{}': {e}",
                    sibling(&self.path, ".ggsav").display()
                )
            })?;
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
