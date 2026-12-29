//! Run the normal SDL frontend with dummy video and an isolated command path.
//! The child can only find our fake lp/ffmpeg, never the system executables.
use super::{programs, Cartridge, GameBoy};
use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::process::Command;

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Sandbox {
    fn new(tool: &str, script: &str, rom: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("gamegirl-{tool}-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let dir = Self(path);
        let mock = dir.0.join(tool);
        fs::write(&mock, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(mock, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.0.join("test.gb"), rom).unwrap();
        dir
    }

    fn fail_then_retry(&self, args: [&str; 2], frames: &str, error: &str) -> GameBoy {
        let state = self.0.join("test.gb.ggstate");
        for fail in [true, false] {
            let output = Command::new(env!("CARGO_BIN_EXE_game_girl"))
                .current_dir(&self.0)
                .env("PATH", &self.0)
                .env("HOME", &self.0)
                .env("SDL_VIDEODRIVER", "dummy")
                .env("SDL_RENDER_DRIVER", "software")
                .env("MOCK_FAIL", if fail { "1" } else { "0" })
                .arg("--window")
                .args(args)
                .args(["--save-state", "test.gb", frames])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.success(), !fail, "{stderr}");
            if fail {
                assert!(stderr.contains(error), "{stderr}");
                assert!(!state.exists());
                assert!(!self.0.join("job.pdf").exists());
            }
        }
        let cart = Cartridge::from_bytes(fs::read(self.0.join("test.gb")).unwrap()).unwrap();
        let mut gb = GameBoy::new(cart);
        gb.load_state(&fs::read(state).unwrap()).unwrap();
        gb
    }
}

#[test]
fn rejected_job_then_single_pdf_matches_every_rom_card_pixel() {
    let dir = Sandbox::new(
        "lp",
        r#"
[ "$*" = '-d Test_Queue -n 1 -t GameGirl' ]
/bin/cat > incoming
if [ "$MOCK_FAIL" = 1 ]; then exit 2; fi
set -C
/bin/cat incoming > job.pdf
"#,
        &programs::printer(),
    );
    let gb = dir.fail_then_retry(["--printer", "Test_Queue"], "190", "printer rejected job");
    let pdf = fs::read(dir.0.join("job.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    let contains = |s: &[u8]| pdf.windows(s.len()).any(|w| w == s);
    assert!(contains(b"/Count 1 ") && contains(b"/Width 160 /Height 64 "));
    let header = b"/Length 10240 >>\nstream\n";
    let start = pdf.windows(header.len()).position(|w| w == header).unwrap() + header.len();
    let pixels = &pdf[start..start + 160 * 64];
    assert!(pdf[start + pixels.len()..].starts_with(b"\nendstream"));
    for (i, (&luma, &shade)) in pixels
        .iter()
        .zip(gb.frame()[40..104].iter().flatten())
        .enumerate()
    {
        assert_eq!(luma, 255 - 85 * shade, "card pixel {i}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn short_capture_then_synthetic_frame_reaches_lcd_via_camera_mapper() {
    let dir = Sandbox::new(
        "ffmpeg",
        r#"
case " $* " in *' -i MockCamera:none -an -frames:v 1 '*) ;; *) exit 3 ;; esac
if [ "$MOCK_FAIL" = 1 ]; then printf short; exit 0; fi
/bin/cat sensor
"#,
        &programs::camera(),
    );
    let sensor: Vec<u8> = (0..128 * 112)
        .map(|i| ((i * 53 + i / 128 * 17) % 256) as u8)
        .collect();
    fs::write(dir.0.join("sensor"), &sensor).unwrap();
    let gb = dir.fail_then_retry(
        ["--camera", "MockCamera"],
        "20",
        "camera did not supply a complete frame",
    );
    for (y, row) in gb.frame().iter().enumerate() {
        for (x, &shade) in row.iter().enumerate() {
            let expected = if (16..144).contains(&x) && (16..128).contains(&y) {
                3 - sensor[(y - 16) * 128 + x - 16] / 64
            } else {
                0
            };
            assert_eq!(shade, expected, "LCD pixel ({x}, {y})");
        }
    }
}
