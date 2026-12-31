use crate::capture::{Frame, Rect};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
#[derive(Debug, Copy, Clone)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub ms: u16,
}
impl LocalTime {
    #[cfg(windows)]
    pub fn now() -> Self {
        let mut d = windows_sys::Win32::Foundation::SYSTEMTIME::default();
        unsafe {
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut d);
        }
        Self {
            year: d.wYear,
            month: d.wMonth,
            day: d.wDay,
            hour: d.wHour,
            minute: d.wMinute,
            second: d.wSecond,
            ms: d.wMilliseconds,
        }
    }
    pub fn file_name(&self, pattern: &str) -> Result<String, String> {
        let mut it = pattern.chars().peekable();
        let mut name = String::new();
        let mut quote = None;
        while let Some(c) = it.next() {
            if c == '\\' {
                name.push(it.next().ok_or("Incomplete filename escape")?);
                continue;
            }
            if let Some(q) = quote {
                if c == q {
                    quote = None
                } else {
                    name.push(c)
                }
                continue;
            }
            if c == '\'' || c == '"' {
                quote = Some(c);
                continue;
            }
            let mut len = 1;
            while it.peek() == Some(&c) {
                len += 1;
                it.next();
            }
            let number = match c {
                'y' => {
                    if len < 3 {
                        self.year % 100
                    } else {
                        self.year
                    }
                }
                'M' => self.month,
                'd' => self.day,
                'H' => self.hour,
                'h' => (self.hour + 11) % 12 + 1,
                'm' => self.minute,
                's' => self.second,
                'f' | 'F' => {
                    let f = format!("{:03}0000", self.ms);
                    let piece = &f[..len.min(7)];
                    name.push_str(if c == 'F' {
                        piece.trim_end_matches('0')
                    } else {
                        piece
                    });
                    continue;
                }
                't' => {
                    let period = if self.hour < 12 { "AM" } else { "PM" };
                    name.push_str(&period[..len.min(2)]);
                    continue;
                }
                _ => {
                    name.extend(std::iter::repeat_n(c, len));
                    continue;
                }
            };
            name.push_str(&format!("{:0len$}", number));
        }
        if quote.is_some()
            || name.trim().is_empty()
            || name.ends_with(['.', ' '])
            || name.len() > 224
            || name
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        {
            return Err("Choose a valid file name pattern in Settings.".to_string());
        }
        Ok(name)
    }
}
pub fn validate(frame: &Frame) -> Result<(), String> {
    let r = frame.rect;
    if r.w <= 0
        || r.h <= 0
        || r.w as u64 * r.h as u64 * 4 != frame.bgra.len() as u64
        || frame.bgra.len() > u32::MAX as usize
    {
        return Err("Invalid frame size".to_string());
    }
    Ok(())
}
pub fn encode(frame: &Frame, format: &str) -> Result<Vec<u8>, String> {
    validate(frame)?;
    let (w, h) = (frame.rect.w as u32, frame.rect.h as u32);
    let mut data = Vec::with_capacity(frame.bgra.len() / 4);
    let mut rgb = Vec::with_capacity(frame.bgra.len() / 4 * 3);
    for p in frame.bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    if format == "png" {
        let mut enc = png::Encoder::new(&mut data, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    } else if format == "jpg" || format == "jpeg" {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 96)
            .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
    } else {
        let typ = match format {
            "tiff" => image::ImageFormat::Tiff,
            "bmp" => image::ImageFormat::Bmp,
            "gif" => image::ImageFormat::Gif,
            _ => return Err("Unsupported output format".into()),
        };
        let img = image::RgbImage::from_raw(w, h, rgb).ok_or("Invalid image layout")?;
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut data), typ)
            .map_err(|e| e.to_string())?;
    }
    Ok(data)
}
// Windows CF_DIB uses bottom-up BGRX rows. Populate all 32 bits so applications
// interpreting the fourth byte as alpha also paste a fully opaque screenshot.
pub fn dib(frame: &Frame) -> Result<Vec<u8>, String> {
    validate(frame)?;
    let mut buf = Vec::with_capacity(frame.bgra.len() + 40);
    for value in [
        40u32,
        frame.rect.w as u32,
        frame.rect.h as u32,
        (32 << 16) | 1,
        0,
        frame.bgra.len() as u32,
        3780,
        3780,
        0,
        0,
    ] {
        buf.extend_from_slice(&value.to_le_bytes())
    }
    for row in frame.bgra.rchunks_exact(frame.rect.w as usize * 4) {
        buf.extend_from_slice(row);
    }
    for x in buf[43..].iter_mut().step_by(4) {
        *x = 255;
    }
    Ok(buf)
}
pub fn save(dir: &Path, name: &str, ext: &str, data: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for i in 0..10000 {
        let base = if i == 0 {
            name.to_string()
        } else {
            format!("{name}_{i:02}")
        };
        let file = dir.join(format!("{base}.{ext}"));
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{} — {}", file.display(), e)),
        };
        if let Err(e) = f.write_all(data).and_then(|_| f.flush()) {
            drop(f);
            let _ = fs::remove_file(&file);
            return Err(e.to_string());
        }
        return Ok(file);
    }
    Err("Too many captures with the same name.".into())
}
// Sidecars use Studio's file identity scheme. Missing metadata always causes a
// new editable copy to be created instead of replacing an unknown original.
pub fn marker_name(path: &str) -> String {
    let digest = Sha256::digest(path.to_uppercase().as_bytes());
    format!("{digest:X}.txt")
}
#[cfg(windows)]
pub fn mark_owned(dir: &Path, file: &Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let ticks = meta.last_write_time() + 504_911_232_000_000_000;
    let store = dir.join("Owned");
    fs::create_dir_all(&store).map_err(|e| e.to_string())?;
    fs::write(
        store.join(marker_name(&file.to_string_lossy())),
        format!("{}|{}", meta.len(), ticks),
    )
    .map_err(|e| e.to_string())
}
pub fn remember(dir: &Path, r: Rect) -> Result<(), String> {
    fs::write(
        dir.join("LastRegion.txt"),
        format!("{} {} {} {}", r.x, r.y, r.w, r.h),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Frame {
        Frame {
            rect: Rect {
                x: -20,
                y: 88,
                w: 2,
                h: 2,
            },
            bgra: vec![0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0],
        }
    }
    #[test]
    fn paste_layout() {
        let b = dib(&fixture()).unwrap();
        assert_eq!(b.len(), 56);
        assert_eq!(&b[40..44], &[255, 0, 0, 255]);
        assert_eq!(&b[48..52], &[0, 0, 255, 255]);
    }
    #[test]
    fn encoders() {
        for fmt in ["bmp", "tiff", "gif", "jpg", "png"] {
            let data = encode(&fixture(), fmt).unwrap();
            if fmt == "png" {
                let mut decoder = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
                let mut out = vec![0; decoder.output_buffer_size().unwrap()];
                decoder.next_frame(&mut out).unwrap();
                assert_eq!(out, [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
            } else {
                let img = image::load_from_memory(&data).unwrap();
                assert_eq!((img.width(), img.height()), (2, 2));
            }
        }
    }
    #[test]
    fn names() {
        let d = LocalTime {
            year: 2026,
            month: 1,
            day: 4,
            hour: 17,
            minute: 26,
            second: 3,
            ms: 45,
        };
        assert_eq!(
            d.file_name("yyyy-MM-dd_HH'h'mm_ss").unwrap(),
            "2026-01-04_17h26_03"
        );
        assert_eq!(
            d.file_name("'Shot_'hh-mm-ss.fff tt").unwrap(),
            "Shot_05-26-03.045 PM"
        );
        assert!(d.file_name("../test").is_err());
    }
    #[test]
    fn screenshot_processing_1440p() {
        use std::time::Instant;
        let mut frame = Frame {
            rect: Rect {
                x: 0,
                y: 0,
                w: 2560,
                h: 1440,
            },
            bgra: vec![255; 2560 * 1440 * 4],
        };
        for (i, px) in frame.bgra.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % 2560, i / 2560);
            if x < 350 || y < 96 {
                px.copy_from_slice(&[32, 27, 24, 255]);
            } else if x % 520 < 460 && y % 168 < 105 {
                px.copy_from_slice(if y % 168 < 15 {
                    &[13, 100, 255, 255]
                } else {
                    &[240, 241, 242, 255]
                });
            }
        }
        let mut timings = Vec::new();
        for _ in 0..5 {
            let now = Instant::now();
            let png = encode(&frame, "png").unwrap();
            let dib = dib(&frame).unwrap();
            assert!(png.len() > 1024 && dib.len() == 2560 * 1440 * 4 + 40);
            timings.push(now.elapsed().as_micros());
        }
        timings.sort_unstable();
        println!("Synthetic 2560x1440 workspace, PNG encoding and DIB preparation only, median of 5: {:.2} ms",timings[2] as f64/1000.);
    }
    #[test]
    fn duplicates_and_metadata() {
        let d = std::env::temp_dir().join(format!(
            "silicon-test-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let a = save(&d, "same", "png", b"first").unwrap();
        let b = save(&d, "same", "png", b"second").unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read(&a).unwrap(), b"first");
        assert_eq!(b.file_name().unwrap(), "same_01.png");
        assert_eq!(
            marker_name("C:\\pIcTurEs\\a.png"),
            marker_name("C:\\PICTURES\\A.PNG")
        );
        remember(&d, fixture().rect).unwrap();
        assert_eq!(
            fs::read_to_string(d.join("LastRegion.txt")).unwrap(),
            "-20 88 2 2"
        );
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn reject_malformed() {
        let mut bad = fixture();
        bad.bgra.pop();
        assert!(encode(&bad, "png").is_err());
        assert!(dib(&bad).is_err());
    }
}
