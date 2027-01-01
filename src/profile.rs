use crate::capture::Rect;
use quick_xml::{events::Event, Reader};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const COMMANDS: &[(&str, &str)] = &[
    ("region", "Region or window"),
    ("alternate", "Alternate capture"),
    ("all", "All displays"),
    ("repeat", "Same region again"),
    ("workspace", "Open workspace"),
    ("scroll", "Scrolling capture"),
    ("video", "Record previous area"),
    ("record", "Select video area"),
    ("ocr", "Copy text (OCR)"),
    ("color", "Pick a color"),
    ("window", "Active window"),
    ("monitor", "Current display"),
    ("delay", "Delayed region"),
    ("barcode", "Read QR or barcode"),
    ("editor", "Edit last capture"),
    ("pin", "Pin last capture"),
    ("manual", "Stitch manually"),
    ("horizontal", "Stitch horizontally"),
    ("android", "Android screenshot"),
    ("settings", "Settings…"),
    ("quit", "Quit Silicon"),
];
pub fn index(action: &str) -> Option<usize> {
    COMMANDS.iter().position(|(id, _)| *id == action)
}
pub fn data_dir() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(|s| PathBuf::from(s).join("Silicon"))
        .ok_or_else(|| "Windows profile directory is unavailable.".to_string())
}
#[derive(Debug, Clone)]
pub struct Profile {
    pub folder: PathBuf,
    pub format: String,
    pub pattern: String,
    pub after: String,
    pub cursor: bool,
    pub clipboard: bool,
    pub clipboard_only: bool,
    pub sound: bool,
    pub automatic_updates: bool,
    pub start_minimized: bool,
    pub welcome_pending: bool,
    pub delay: u32,
    pub keys: Vec<String>,
    pub last: Rect,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            format: "png".into(),
            pattern: "yyyy-MM-dd_HH'h'mm_ss".into(),
            after: "Quiet".into(),
            cursor: false,
            clipboard: true,
            clipboard_only: false,
            sound: false,
            automatic_updates: true,
            start_minimized: true,
            welcome_pending: false,
            delay: 3,
            keys: Vec::new(),
            last: Rect::default(),
        }
    }
}
impl Profile {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join("Settings.xml");
        let xml = fs::read_to_string(&path)
            .map_err(|err| format!("Can't open {}. {}", path.display(), err))?;
        let mut p = Self::parse(&xml)?;
        if let Ok(value) = fs::read_to_string(dir.join("LastRegion.txt")) {
            let parts: Vec<_> = value.split_whitespace().map(|s| s.parse::<i32>()).collect();
            if let [Ok(x), Ok(y), Ok(w), Ok(h)] = parts.as_slice() {
                if *w > 0 && *h > 0 && x.checked_add(*w).is_some() && y.checked_add(*h).is_some() {
                    p.last = Rect {
                        x: *x,
                        y: *y,
                        w: *w,
                        h: *h,
                    };
                }
            }
        }
        Ok(p)
    }
    pub fn parse(xml: &str) -> Result<Self, String> {
        let mut p = Self::default();
        let mut r = Reader::from_str(xml.trim_start_matches('\u{feff}'));
        r.config_mut().expand_empty_elements = true;
        let mut stack: Vec<String> = Vec::new();
        let mut value = String::new();
        loop {
            match r.read_event().map_err(|e| e.to_string())? {
                Event::Start(t) => {
                    value.clear();
                    stack.push(String::from_utf8_lossy(t.name().as_ref()).into_owned());
                }
                Event::Text(t) => value.push_str(&t.decode().map_err(|e| e.to_string())?),
                Event::CData(t) => value.push_str(&t.decode().map_err(|e| e.to_string())?),
                Event::GeneralRef(t) => {
                    let name = t.decode().map_err(|e| e.to_string())?;
                    let entity = format!("&{};", name);
                    value.push_str(
                        &quick_xml::escape::unescape(&entity).map_err(|e| e.to_string())?,
                    );
                }
                Event::End(_) => {
                    let key = stack.pop().ok_or("Unexpected settings terminator")?;
                    let parent = stack.last().map(String::as_str).unwrap_or("");
                    let item = value.trim();
                    match (parent, key.as_str()) {
                        ("Preferences", "Folder") => p.folder = PathBuf::from(item),
                        ("Preferences", "Format") => p.format = item.to_ascii_lowercase(),
                        ("Preferences", "Pattern") => p.pattern = item.to_string(),
                        ("Preferences", "After") => p.after = item.to_string(),
                        ("Preferences", "Delay") => {
                            p.delay = item.parse::<u32>().unwrap_or(3).clamp(1, 60)
                        }
                        ("Preferences", "Pointer") => p.cursor = item == "true",
                        ("Preferences", "AutomaticUpdates") => {
                            p.automatic_updates = item != "false"
                        }
                        ("Preferences", "StartMinimized") => p.start_minimized = item != "false",
                        ("Preferences", "WelcomePending") => p.welcome_pending = item == "true",
                        ("Preferences", "ToClipboard") => p.clipboard = item != "false",
                        ("Preferences", "OnlyClipboard") => p.clipboard_only = item == "true",
                        ("Preferences", "Sound") => p.sound = item == "true",
                        ("Keys", "string") => p.keys.push(item.to_string()),
                        ("Last", "X") => p.last.x = item.parse().unwrap_or_default(),
                        ("Last", "Y") => p.last.y = item.parse().unwrap_or_default(),
                        ("Last", "Width") => p.last.w = item.parse().unwrap_or_default(),
                        ("Last", "Height") => p.last.h = item.parse().unwrap_or_default(),
                        _ => {}
                    }
                    value.clear();
                }
                Event::DocType(_) => return Err("Unsupported settings document.".into()),
                Event::Eof => break,
                _ => {}
            }
        }
        if !stack.is_empty() || p.folder.as_os_str().is_empty() || p.keys.len() != 19 {
            return Err(
                "Incomplete Silicon preferences. Open Silicon settings to repair them.".into(),
            );
        }
        if !matches!(
            p.format.as_str(),
            "png" | "bmp" | "jpg" | "jpeg" | "tiff" | "gif"
        ) {
            return Err("Unknown screenshot format.".into());
        }
        if p.last.x.checked_add(p.last.w).is_none() || p.last.y.checked_add(p.last.h).is_none() {
            p.last = Rect::default();
        }
        Ok(p)
    }
}
pub fn shortcut(shortcut: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut vk = 0;
    for part in shortcut.split('+') {
        let k = part.trim().to_ascii_uppercase();
        match k.as_str() {
            "CTRL" | "CONTROL" => mods |= 2,
            "ALT" => mods |= 1,
            "SHIFT" => mods |= 4,
            "WIN" => mods |= 8,
            other => {
                if vk != 0 {
                    return None;
                }
                vk = match other {
                    "PRINTSCREEN" | "PRINT SCR" | "PRTSC" | "SNAPSHOT" => 44,
                    "PAUSE" => 19,
                    "SCROLL" | "SCROLLLOCK" => 145,
                    "BACK" => 8,
                    "TAB" => 9,
                    "RETURN" | "ENTER" => 13,
                    "SPACE" => 32,
                    "ESCAPE" => 27,
                    "PRIOR" | "PAGEUP" => 33,
                    "NEXT" | "PAGEDOWN" => 34,
                    "END" => 35,
                    "HOME" => 36,
                    "LEFT" => 37,
                    "UP" => 38,
                    "RIGHT" => 39,
                    "DOWN" => 40,
                    "INSERT" => 45,
                    "DELETE" => 46,
                    "MULTIPLY" => 106,
                    "ADD" => 107,
                    "SUBTRACT" => 109,
                    "DECIMAL" => 110,
                    "DIVIDE" => 111,
                    "NUMLOCK" => 144,
                    "OEM1" | "OEMSEMICOLON" => 186,
                    "OEMPLUS" => 187,
                    "OEMCOMMA" => 188,
                    "OEMMINUS" => 189,
                    "OEMPERIOD" => 190,
                    "OEM2" | "OEMQUESTION" => 191,
                    "OEM3" | "OEMTILDE" => 192,
                    "OEM4" | "OEMOPENBRACKETS" => 219,
                    "OEM5" | "OEMPIPE" => 220,
                    "OEM6" | "OEMCLOSEBRACKETS" => 221,
                    "OEM7" | "OEMQUOTES" => 222,
                    "OEM102" | "OEMBACKSLASH" => 226,
                    _ if k.starts_with('F') && k.len() > 1 => {
                        111 + k[1..]
                            .parse::<u32>()
                            .ok()
                            .filter(|n| (1..=24).contains(n))?
                    }
                    _ if k.starts_with("NUMPAD") => {
                        96 + k[6..].parse::<u32>().ok().filter(|&n| n < 10)?
                    }
                    _ if k.len() == 2 && k.starts_with('D') && k.as_bytes()[1].is_ascii_digit() => {
                        k.as_bytes()[1] as u32
                    }
                    _ if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                        k.as_bytes()[0] as u32
                    }
                    _ => return None,
                }
            }
        }
    }
    (vk != 0 && (mods != 0 || matches!(vk, 19 | 44 | 112..=135 | 145))).then_some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_compatibility() {
        assert_eq!(shortcut("F24"), Some((0, 135)));
        assert_eq!(shortcut("Win+Ctrl+PrintScreen"), Some((10, 44)));
        assert_eq!(shortcut("Ctrl+Shift+F"), Some((6, 70)));
        assert_eq!(shortcut("ALT+D1"), Some((1, 49)));
        assert_eq!(shortcut("F25"), None);
        assert_eq!(shortcut("p"), None);
        assert_eq!(shortcut("Ctrl+Alt"), None);
        assert_eq!(shortcut("Ctrl+A+B"), None);
    }
    #[test]
    fn profile_roundtrip() {
        let xml=format!("<Preferences><Folder>C:\\Pictures\\A &amp; B</Folder><Last><X>-2560</X><Y>22</Y><Width>732</Width><Height>417</Height></Last><Keys><string>F24</string><string/><string/><string>Shift+PrintScreen</string>{}</Keys><LastVideo><X>38</X></LastVideo><Pointer>false</Pointer><VideoPointer>true</VideoPointer></Preferences>","<string />".repeat(15));
        let p = Profile::parse(&xml).unwrap();
        assert_eq!(p.keys[3], "Shift+PrintScreen");
        assert_eq!(p.keys[0], "F24");
        assert_eq!(p.folder.to_string_lossy(), r"C:\Pictures\A & B");
        assert_eq!(p.last.x, -2560);
        assert!(!p.cursor);
    }
    #[test]
    fn no_silent_reset() {
        assert!(Profile::parse("<Preferences/>").is_err());
    }
}
