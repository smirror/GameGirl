//! One loaded ROM and its host persistence handles. No writes on Drop.
use game_girl::cartridge::load_cartridge_file;
use game_girl::save::BatterySave;
use game_girl::state::MAX_STATE_BYTES;
use game_girl::GameBoy;
use std::fs::{self, File};
use std::io::{self, Read, Write};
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
        let state = sibling(&self.path, ".ggstate");
        read_state(&state)
            .and_then(|bytes| self.gb.load_state(&bytes))
            .map_err(|e| format!("Cannot load state: {e}"))
    }

    pub(super) fn snapshot(&self) -> Result<(), String> {
        self.write_snapshot()
            .map_err(|e| format!("Cannot save state: {e}"))
    }

    fn write_snapshot(&self) -> io::Result<()> {
        let state = sibling(&self.path, ".ggstate");
        let temp = sibling(&state, ".tmp");
        let bytes = self.gb.save_state()?;
        let mut file = File::create_new(&temp)?;
        let result = (|| {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            // Don't replace an unrelated, damaged or newer-format file. The
            // sibling above excludes other GameGirl writers for this slot.
            match read_state(&state) {
                Ok(old) => {
                    let mut probe = GameBoy::new(self.gb.bus().cartridge().clone());
                    probe.load_state(&old)?;
                    fs::rename(&temp, &state)
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::hard_link(&temp, &state)?;
                    fs::remove_file(&temp)
                }
                Err(e) => Err(e),
            }
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}

fn read_state(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_STATE_BYTES as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid snapshot file",
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_STATE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}
