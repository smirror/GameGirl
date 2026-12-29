//! Explicit, local, single-shot device bridges. No device is opened by
//! inspection, the ROM chooser or the normal window path.
use game_girl::link::{Printer, PrinterPage};
use game_girl::GameBoy;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const PIXELS: usize = 128 * 112;

fn camera_name(name: &str) -> Result<(), String> {
    // AVFoundation can parse a leading signed number as a device index
    // even when more text follows. Never let a name select a different input.
    if !name.starts_with(char::is_alphabetic)
        || name.trim() != name
        || name.contains(':')
        || name.contains(char::is_control)
        || name.to_ascii_lowercase().starts_with("default")
        || name.eq_ignore_ascii_case("none")
        || name.to_lowercase().contains("screen")
    {
        return Err("Specify an AVFoundation camera name, not a display or index".into());
    }
    Ok(())
}

pub(super) fn camera(name: &str) -> Result<[u8; PIXELS], String> {
    if !cfg!(target_os = "macos") {
        return Err("Camera input currently requires macOS AVFoundation".into());
    }
    camera_name(name)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "avfoundation",
            "-framerate",
            "30",
            "-i",
            &format!("{name}:none"),
            "-an",
            "-frames:v",
            "1",
            "-vf",
            "scale=128:112:force_original_aspect_ratio=increase,crop=128:112,format=gray",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    let mut pipe = child.stdout.take().ok_or("camera output missing")?;
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut data = [0; PIXELS];
        let result = pipe.read_exact(&mut data).map(|()| data);
        let _ = tx.send(result);
    });
    let result = rx.recv_timeout(Duration::from_secs(15));
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    reader.join().map_err(|_| "camera input failed")?;
    let frame = result
        .map_err(|_| "camera timed out")?
        .map_err(|e| format!("camera did not supply a complete frame: {e}"))?;
    if !status.success() {
        return Err(format!("ffmpeg failed: {status}"));
    }
    Ok(frame)
}

/// A named CUPS queue and a single-use submission authorization. A ROM
/// cannot choose the destination, increase the copy count or print twice.
pub(super) struct PrintJob<'a> {
    printer: Printer,
    queue: Option<&'a str>,
}

impl<'a> PrintJob<'a> {
    pub(super) fn new(queue: &'a str) -> Result<Self, String> {
        if queue.is_empty()
            || queue.starts_with('-')
            || !queue
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err("Specify a local printer queue name".into());
        }
        Ok(Self {
            printer: Printer::default(),
            queue: Some(queue),
        })
    }

    pub(super) fn step(&mut self, gb: &mut GameBoy) -> Result<(), String> {
        self.printer.step(gb).map_err(|e| e.to_string())?;
        if let (Some(page), Some(queue)) = (self.printer.take_page(), self.queue) {
            self.queue = None;
            let pdf = one_sheet(&page)?;
            let mut lp = Command::new("lp")
                .args(["-d", queue, "-n", "1", "-t", "GameGirl"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| format!("could not start lp: {e}"))?;
            let sent = lp.stdin.take().ok_or("lp input missing")?.write_all(&pdf);
            let result = lp.wait_with_output().map_err(|e| e.to_string())?;
            sent.map_err(|e| format!("printer submission interrupted: {e}"))?;
            if !result.status.success() {
                return Err(format!("printer rejected job: {}", result.status));
            }
            eprintln!(
                "Printer job submitted: {}",
                String::from_utf8_lossy(&result.stdout).trim()
            );
        }
        Ok(())
    }
}

// Embed the raster as raw DeviceGray samples rather than interpreting
// cartridge-provided bytes as printer commands. Scale to fit one A4 page.
fn one_sheet(page: &PrinterPage) -> Result<Vec<u8>, String> {
    if page.width != 160
        || !(1..=2048).contains(&page.height)
        || page.luma.len() != page.width * page.height
    {
        return Err("invalid printer page geometry".into());
    }
    let scale = (3.0_f64).min(740.0 / page.height as f64);
    let width = 160.0 * scale;
    let height = page.height as f64 * scale;
    let paint = format!(
        "q {width:.3} 0 0 {height:.3} {:.3} {:.3} cm /Raster Do Q\n",
        (595.0 - width) / 2.0,
        790.0 - height
    );
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for object in [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Raster 5 0 R >> >> /Contents 4 0 R >>".into(),
        format!("<< /Length {} >>\nstream\n{paint}endstream",paint.len()),
    ] {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{object}\nendobj\n",offsets.len()).bytes());
    }
    offsets.push(pdf.len());
    pdf.extend(format!("5 0 obj\n<< /Type /XObject /Subtype /Image /Width 160 /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n",page.height,page.luma.len()).bytes());
    pdf.extend_from_slice(&page.luma);
    pdf.extend_from_slice(b"\nendstream\nendobj\n");
    let xref = pdf.len();
    pdf.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    pdf.extend(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    Ok(pdf)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_selector_rejects_ambiguous_device_indices_and_other_sources() {
        for invalid in [
            "",
            "0",
            "2K USB Camera",
            " 2 USB",
            "+1 Video",
            "-1",
            "Default",
            "none",
            "Capture screen 0",
            "Cam:mic",
            "Cam\n",
        ] {
            assert!(camera_name(invalid).is_err(), "{invalid:?}");
        }
        assert!(camera_name("USB Camera 2").is_ok());
    }

    #[test]
    fn printer_output_has_one_page_and_no_device_selected_implicitly() {
        assert!(PrintJob::new("").is_err());
        assert!(PrintJob::new("-d").is_err());
        let mut page = PrinterPage {
            width: 160,
            height: 16,
            luma: vec![0x55; 2560],
        };
        let pdf = one_sheet(&page).unwrap();
        let text = String::from_utf8(pdf).unwrap();
        assert!(text.contains("/Count 1"));
        assert!(text.contains("/Length 2560"));
        let start: usize = text
            .split("startxref\n")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        for (i, entry) in text[start..].lines().skip(3).take(5).enumerate() {
            let offset: usize = entry[..10].parse().unwrap();
            assert!(text[offset..].starts_with(&format!("{} 0 obj", i + 1)));
        }
        page.luma.clear();
        assert!(one_sheet(&page).is_err());
    }
}
