//! Optional shortcut migration. Discovery only checks known local filenames.
//! Only bindings() opens the configuration selected by the user.
use crate::profile;
use quick_xml::{events::Event, Reader};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug)]
enum Format {
    Screenpresso,
    Greenshot,
    ShareX,
}

#[derive(Clone, Debug)]
pub struct Source {
    pub name: &'static str,
    pub available: bool,
    format: Format,
    path: Option<PathBuf>,
}

// Skip redirected network profiles, junctions and cloud-only placeholders.
// A known path must remain a local file when the user decides to read it.
fn local_file(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use std::path::{Component, Prefix};
        use windows_sys::Win32::Storage::FileSystem::{
            GetDriveTypeW, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return false;
        };
        let root = [u16::from(letter), b':' as u16, b'\\' as u16, 0];
        const DRIVE_FIXED: u32 = 3;
        if !path.is_absolute() || unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
            return false;
        }
        let mut part = PathBuf::new();
        for component in path.components() {
            part.push(component.as_os_str());
            match component {
                Component::Prefix(_) | Component::RootDir => continue,
                Component::Normal(_) => {}
                _ => return false,
            }
            let Ok(meta) = fs::symlink_metadata(&part) else {
                return false;
            };
            if meta.file_attributes()
                & (FILE_ATTRIBUTE_REPARSE_POINT
                    | FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
                != 0
            {
                return false;
            }
        }
    }
    path.is_file()
}

pub fn detect() -> Vec<Source> {
    let mut sources = Vec::new();
    let mut add = |name: &'static str, format, exe: &str, configs: &[(&str, &str)]| {
        let path = configs.iter().find_map(|&(root, relative)| {
            let p = PathBuf::from(env::var_os(root)?).join(relative);
            local_file(&p).then_some(p)
        });
        if path.is_some()
            || ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(env::var_os)
                .any(|dir| {
                    let dir = PathBuf::from(dir);
                    local_file(&dir.join(exe)) || local_file(&dir.join("Programs").join(exe))
                })
        {
            sources.push(Source {
                name,
                format,
                available: path.is_some(),
                path,
            });
        }
    };
    add(
        "Screenpresso",
        Format::Screenpresso,
        r"Learnpulse\Screenpresso\Screenpresso.exe",
        &[
            ("APPDATA", r"Learnpulse\Screenpresso\settings.xml"),
            ("LOCALAPPDATA", r"Learnpulse\Screenpresso\settings.xml"),
        ],
    );
    add(
        "ShareX",
        Format::ShareX,
        r"ShareX\ShareX.exe",
        &[("USERPROFILE", r"Documents\ShareX\HotkeysConfig.json")],
    );
    add(
        "Greenshot",
        Format::Greenshot,
        r"Greenshot\Greenshot.exe",
        &[("APPDATA", r"Greenshot\Greenshot.ini")],
    );
    sources
}

const INVALID: &str = "The selected shortcut file is unreadable or has an unsupported format.";
const LIMIT: u64 = 4 * 1024 * 1024;

pub fn bindings(source: &Source) -> Result<Vec<(usize, String)>, String> {
    let path = source
        .path
        .as_deref()
        .filter(|p| local_file(p))
        .ok_or_else(|| {
            format!(
                "No supported local shortcut file was found for {}.",
                source.name
            )
        })?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err("The shortcut file exceeds the 4 MB import limit.".into());
    }
    let text = decode(bytes)?;
    parse(source.format, &text)
}

fn decode(bytes: Vec<u8>) -> Result<String, &'static str> {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return Err(INVALID);
        }
        let words: Vec<_> = bytes[2..]
            .chunks_exact(2)
            .map(|p| {
                if bytes[0] == 0xff {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect();
        String::from_utf16(&words).map_err(|_| INVALID)
    } else {
        String::from_utf8(bytes).map_err(|_| INVALID)
    }
}

type Bindings = Vec<(usize, String)>;

fn parse(format: Format, text: &str) -> Result<Bindings, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = Vec::new();
    match format {
        Format::Screenpresso => screenpresso(text, &mut out)?,
        Format::Greenshot => greenshot(text, &mut out),
        Format::ShareX => sharex(text, &mut out)?,
    }
    out.sort_unstable_by_key(|(index, _)| *index);
    if out.is_empty() {
        return Err("No compatible shortcuts were found. You can assign them manually.".into());
    }
    Ok(out)
}

fn add(out: &mut Bindings, action: &str, input: &str, win: bool) {
    let Some(index) = profile::index(action) else {
        return;
    };
    if input.len() > 96 || input.chars().any(char::is_control) {
        return;
    }
    // .NET flags can be stored in any order, separated by commas or pluses.
    let mut mods = [win, false, false, false];
    let mut key = String::new();
    for part in input.split(['+', ',']).map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "win" | "windows" | "lwin" | "rwin" => mods[0] = true,
            "ctrl" | "control" => mods[1] = true,
            "alt" => mods[2] = true,
            "shift" => mods[3] = true,
            _ if !key.is_empty() || part.is_empty() => return,
            "printscreen" | "print screen" | "print scr" | "snapshot" | "prtsc" | "prtscn" => {
                key = "PrintScreen".into()
            }
            _ => key = part.into(),
        }
    }
    let mut chord = String::new();
    for (active, label) in mods.into_iter().zip(["Win+", "Ctrl+", "Alt+", "Shift+"]) {
        if active {
            chord.push_str(label);
        }
    }
    chord.push_str(&key);
    let Some(binding) = profile::shortcut(&chord) else {
        return;
    };
    if !out
        .iter()
        .any(|(id, s)| *id == index || profile::shortcut(s) == Some(binding))
    {
        out.push((index, chord));
    }
}

fn screenpresso(text: &str, out: &mut Bindings) -> Result<(), &'static str> {
    let mut reader = Reader::from_str(text);
    let mut depth = 0usize;
    let mut root = false;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(tag) => {
                if depth == 0 {
                    if root {
                        return Err(INVALID);
                    }
                    root = true;
                }
                let action = match tag.local_name().as_ref() {
                    b"CaptureShortcutKey" => "region",
                    b"CaptureShortcutKey2" => "alternate",
                    b"HotKeyScreenshotAllScreens" => "all",
                    b"HotKeyScreenshotSameRegion" | b"HotKeyScreenshotLastRegion" => "repeat",
                    b"HotKeyScreenshotActiveWindow" => "window",
                    b"HotKeyScreenshotCurrentScreen" => "monitor",
                    b"HotKeyWorkspace" | b"HotKeyShowWorkspace" => "workspace",
                    b"HotKeyColorPicker" => "color",
                    b"HotKeyOCR" | b"HotKeyOcr" => "ocr",
                    _ => "",
                };
                if depth == 1 && !action.is_empty() {
                    let value = reader.read_text(tag.name()).map_err(|_| INVALID)?;
                    add(out, action, value.trim(), false);
                } else {
                    depth += 1;
                    if depth > 64 {
                        return Err(INVALID);
                    }
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or(INVALID)?,
            Event::DocType(_) => return Err(INVALID),
            Event::Eof if depth != 0 => return Err(INVALID),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn greenshot(text: &str, out: &mut Bindings) {
    let mut core = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            core = line.eq_ignore_ascii_case("[Core]");
            continue;
        }
        if !core || line.starts_with([';', '#']) {
            continue;
        }
        let Some((name, key)) = line.split_once('=') else {
            continue;
        };
        let action = match name.trim().to_ascii_lowercase().as_str() {
            "regionhotkey" => "region",
            "fullscreenhotkey" => "all",
            "windowhotkey" => "window",
            "lastregionhotkey" => "repeat",
            _ => continue,
        };
        add(out, action, key.trim(), false);
    }
}

fn sharex(text: &str, out: &mut Bindings) -> Result<(), &'static str> {
    // Deserialize just the hotkey and job. Unknown settings, paths and custom
    // actions are discarded by serde without being materialized or executed.
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Config {
        hotkeys: Vec<Entry>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Entry {
        hotkey_info: Option<Info>,
        task_settings: Option<Task>,
        enabled: Option<bool>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Info {
        hotkey: serde_json::Value,
        win: Option<bool>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Task {
        job: serde_json::Value,
    }
    let config: Config = serde_json::from_str(text).map_err(|_| INVALID)?;
    for entry in config.hotkeys {
        let (Some(info), Some(task)) = (entry.hotkey_info, entry.task_settings) else {
            continue;
        };
        if entry.enabled == Some(false) {
            continue;
        }
        // Numeric job IDs vary across ShareX releases. Only match named jobs.
        let action = match task.job.as_str().unwrap_or("") {
            "RectangleRegion" => "region",
            "PrintScreen" => "all",
            "ActiveWindow" => "window",
            "ActiveMonitor" => "monitor",
            "LastRegion" => "repeat",
            "ScrollingCapture" => "scroll",
            "ScreenRecorder" | "StartScreenRecorder" => "record",
            "ScreenColorPicker" => "color",
            "OCR" => "ocr",
            "QRCodeDecodeFromScreen" | "QRCodeScanRegion" => "barcode",
            "OpenMainWindow" | "OpenHistory" | "OpenImageHistory" => "workspace",
            _ => continue,
        };
        if let Some(key) = info.hotkey.as_str() {
            add(out, action, key, info.win.unwrap_or(false));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenpresso_only_copies_unique_supported_bindings() {
        let xml = r#"<Settings>
          <CaptureShortcutKey>F24</CaptureShortcutKey>
          <CaptureShortcutKey2>Control + F12</CaptureShortcutKey2>
          <HotKeyScreenshotAllScreens>PrintScreen, Shift</HotKeyScreenshotAllScreens>
          <HotKeyWorkspace>Shift+Snapshot</HotKeyWorkspace>
          <HotKeyOCR>X</HotKeyOCR>
          <CaptureVideoZoomShortcutKey>F8</CaptureVideoZoomShortcutKey>
          <TempFolderScreenShots>F9</TempFolderScreenShots>
        </Settings>"#;
        assert_eq!(
            parse(Format::Screenpresso, xml).unwrap(),
            vec![
                (0, "F24".into()),
                (1, "Ctrl+F12".into()),
                (2, "Shift+PrintScreen".into())
            ]
        );
        assert!(parse(Format::Screenpresso, &format!("<!DOCTYPE Settings>{xml}")).is_err());
        assert!(parse(Format::Screenpresso, xml.trim_end_matches("</Settings>")).is_err());
    }

    #[test]
    fn greenshot_reads_only_core_and_handles_utf16() {
        let ini = "[Other]\nRegionHotkey=F2\n[Core]\r\nRegionHotkey=Win + P\r\n\
                   LastregionHotkey=Shift + PrtScn\nWindowHotkey=Alt + PrintScreen\n\
                   FullscreenHotkey=None\n;FullscreenHotkey=F1\n[Other]\nFullscreenHotkey=F9";
        let data = format!("\u{feff}{ini}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(
            parse(Format::Greenshot, &decode(data).unwrap()).unwrap(),
            vec![
                (0, "Win+P".into()),
                (3, "Shift+PrintScreen".into()),
                (10, "Alt+PrintScreen".into())
            ]
        );
    }

    #[test]
    fn sharex_matches_named_jobs_and_never_imports_upload_actions() {
        let json = r#"{"Hotkeys":[
          {"HotkeyInfo":{"Hotkey":"Snapshot, Control","Win":true},"TaskSettings":{"Job":"RectangleRegion"}},
          {"HotkeyInfo":{"Hotkey":"F6"},"TaskSettings":{"Job":"ScrollingCapture"}},
          {"HotkeyInfo":{"Hotkey":"F9"},"TaskSettings":{"Job":"FileUpload"}},
          {"HotkeyInfo":{"Hotkey":"F8"},"TaskSettings":{"Job":11}},
          {"HotkeyInfo":{"Hotkey":"F5"},"TaskSettings":{"Job":"OCR"},"Enabled":false}
        ]}"#;
        assert_eq!(
            parse(Format::ShareX, json).unwrap(),
            vec![(0, "Win+Ctrl+PrintScreen".into()), (5, "F6".into())]
        );
        assert!(parse(Format::ShareX, r#"{"Hotkeys":[]}"#).is_err());
    }
}
