use crate::profile::{self, Profile};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn escape(s: &str) -> String {
    quick_xml::escape::escape(s).into_owned()
}
// Return exact byte boundaries for the first element with this name, including
// self-closing nodes written by the previous XML serializer.
fn element(xml: &str, tag: &str) -> Option<(usize, usize, usize, usize)> {
    let start = xml
        .find(&format!("<{tag}>"))
        .into_iter()
        .chain(xml.find(&format!("<{tag} />")))
        .chain(xml.find(&format!("<{tag}/>")))
        .min()?;
    let a = start + xml[start..].find('>')? + 1;
    if xml[..a].ends_with("/>") {
        return Some((start, a, a, a));
    }
    let end = a + xml[a..].find(&format!("</{tag}>"))?;
    Some((start, a, end, end + tag.len() + 3))
}
pub fn get(xml: &str, tag: &str) -> String {
    element(xml, tag)
        .map(|(_, a, b, _)| {
            quick_xml::escape::unescape(&xml[a..b])
                .unwrap_or_default()
                .into_owned()
        })
        .unwrap_or_default()
}
fn set_inner(xml: &mut String, tag: &str, inner: &str) {
    let node = format!("<{tag}>{inner}</{tag}>");
    if let Some((start, _, _, end)) = element(xml, tag) {
        xml.replace_range(start..end, &node)
    } else if let Some(i) = xml.rfind("</Preferences>") {
        xml.insert_str(i, &format!("  {node}\n"))
    }
}
pub fn set(xml: &mut String, tag: &str, value: &str) {
    set_inner(xml, tag, &escape(value))
}
pub fn strings(xml: &str, tag: &str) -> Vec<String> {
    let Some((_, a, b, _)) = element(xml, tag) else {
        return vec![];
    };
    let mut data = &xml[a..b];
    let mut out = Vec::new();
    while let Some((_, _, _, end)) = element(data, "string") {
        out.push(get(data, "string"));
        data = &data[end..]
    }
    out
}
pub fn set_strings(xml: &mut String, tag: &str, v: &[String]) {
    let mut items = String::new();
    for s in v {
        items.push_str(&format!("\n    <string>{}</string>", escape(s)))
    }
    set_inner(xml, tag, &items)
}
pub fn encode(mut xml: String, p: &Profile) -> Result<String, String> {
    if p.keys.len() != 19 || p.keys[0].trim().is_empty() {
        return Err("Choose a shortcut for Region or window.".into());
    }
    let mut used = std::collections::HashSet::new();
    for (i, key) in p.keys.iter().enumerate().filter(|(_, k)| !k.is_empty()) {
        let key = profile::shortcut(key)
            .ok_or_else(|| format!("Invalid shortcut for {}.", profile::COMMANDS[i].1))?;
        if !used.insert(key) {
            return Err("Two actions use the same shortcut.".into());
        }
    }
    if p.folder.as_os_str().is_empty() {
        return Err("Choose a destination folder.".into());
    }
    for (tag, s) in [
        ("Pattern", p.pattern.as_str()),
        ("Folder", &p.folder.to_string_lossy()),
        ("Format", &p.format),
        ("After", &p.after),
    ] {
        set(&mut xml, tag, s)
    }
    for (tag, b) in [
        ("Pointer", p.cursor),
        ("ToClipboard", p.clipboard || p.clipboard_only),
        ("OnlyClipboard", p.clipboard_only),
        ("Sound", p.sound),
    ] {
        set(&mut xml, tag, if b { "true" } else { "false" })
    }
    set(&mut xml, "Delay", &p.delay.to_string());
    set_strings(&mut xml, "Keys", &p.keys);
    let mut roots = strings(&xml, "Workspaces");
    let folder = p.folder.to_string_lossy().to_string();
    if !roots.contains(&folder) {
        roots.push(folder)
    }
    set_strings(&mut xml, "Workspaces", &roots);
    Profile::parse(&xml)?;
    Ok(xml)
}
pub fn replace(dir: &Path, xml: &str) -> Result<(), String> {
    Profile::parse(xml)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("Settings-{}.tmp", std::process::id()));
    fs::write(&tmp, xml)
        .and_then(|_| fs::rename(&tmp, dir.join("Settings.xml")))
        .map_err(|e| e.to_string())
}
pub fn fresh(home: &Path, legacy: &str) -> Result<String, String> {
    let mut xml =
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Preferences>\n</Preferences>\n".to_owned();
    let pictures = home.join("Pictures");
    let mut p = Profile {
        folder: pictures.join("Silicon"),
        keys: vec![String::new(); 19],
        ..Default::default()
    };
    for (i, k) in [
        (0, "F24"),
        (3, "Shift+PrintScreen"),
        (4, "Win+Ctrl+PrintScreen"),
        (6, "Ctrl+PrintScreen"),
        (7, "Ctrl+Shift+PrintScreen"),
        (16, "Win+Shift+PrintScreen"),
    ] {
        p.keys[i] = k.into()
    }
    let prev = get(legacy, "TempFolderScreenShots")
        .replace("%MyPictures%", &pictures.to_string_lossy())
        .replace("%MyDocuments%", &home.join("Documents").to_string_lossy());
    if !legacy.is_empty() {
        let f = if prev.is_empty() {
            pictures.join("Screenpresso")
        } else {
            PathBuf::from(prev)
        };
        if f.is_dir() {
            p.folder = f
        }
        for (i, k) in [
            "CaptureShortcutKey",
            "CaptureShortcutKey2",
            "HotKeyScreenshotAllScreens",
        ]
        .into_iter()
        .enumerate()
        {
            let v = get(legacy, k);
            if profile::shortcut(&v).is_some() {
                p.keys[i] = v
            }
        }
        p.cursor = get(legacy, "ScreenshotCaptureMouse") == "true";
        p.clipboard_only = get(legacy, "ScreenshotCaptureNoFile") == "true";
        let after = get(legacy, "ActionAfterScreenshot");
        if after.contains("Edit") {
            p.after = "Edit".into()
        } else if after.contains("Workspace") {
            p.after = "Workspace".into()
        }
    }
    for (tag, k) in [
        ("OnTop", "WorkspaceAlwaysOnTop"),
        ("Watch", "WorkspaceFileSystemWatcher"),
        ("CopyTextImmediately", "OcrCopyAllAlways"),
    ] {
        set(
            &mut xml,
            tag,
            if get(legacy, k) == "true" {
                "true"
            } else {
                "false"
            },
        )
    }
    let downloads = get(legacy, "DefaultSaveAsPath");
    set(
        &mut xml,
        "SaveAsFolder",
        if downloads.is_empty() {
            home.join("Downloads").to_string_lossy().into_owned()
        } else {
            downloads
        }
        .as_str(),
    );
    set(&mut xml, "EditorDisplay", &get(legacy, "EditorDisplay"));
    set(&mut xml, "VideoPointer", "true");
    set(&mut xml, "Fps", "30");
    for (tag, group, child, default) in [
        ("Width", "WorkspaceSize", "Width", "670"),
        ("Height", "WorkspaceSize", "Height", "480"),
        ("Left", "WorkspaceLocation", "X", "NaN"),
        ("Top", "WorkspaceLocation", "Y", "NaN"),
    ] {
        let n = get(&get(legacy, group), child);
        set(
            &mut xml,
            tag,
            if n.parse::<f32>().is_ok() {
                &n
            } else {
                default
            },
        )
    }
    for (tag, name) in [
        ("Last", "LastScreenshotRegion"),
        ("LastVideo", "LastVideoRegion"),
    ] {
        let group = get(legacy, name);
        let mut out = String::new();
        for k in ["X", "Y", "Width", "Height"] {
            let n = get(&group, k).parse::<i32>().unwrap_or(0);
            out.push_str(&format!("<{k}>{n}</{k}>"))
        }
        set_inner(&mut xml, tag, &out)
    }
    encode(xml, &p)
}

/// Public packages start with one accessible shortcut and a new library.
/// Existing Silicon profiles are loaded before this code is reached.
#[cfg(any(feature = "distribution", test))]
pub fn distribution(home: &Path) -> Result<String, String> {
    let mut xml = fresh(home, "")?;
    set(&mut xml, "WelcomePending", "true");
    let mut profile = Profile::parse(&xml)?;
    profile.keys.fill(String::new());
    profile.keys[0] = "Ctrl+Alt+S".into();
    encode(xml, &profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_profile_uses_its_own_library_and_one_shortcut() {
        let home = Path::new("New & clean");
        let xml = distribution(home).unwrap();
        let p = Profile::parse(&xml).unwrap();
        assert_eq!(p.folder, home.join("Pictures").join("Silicon"));
        assert!(p.welcome_pending);
        assert!(p.start_minimized);
        assert_eq!(p.keys[0], "Ctrl+Alt+S");
        assert!(p.keys[1..].iter().all(String::is_empty));
        assert_eq!(strings(&xml, "Workspaces").len(), 1);
        assert!(!xml.contains("Screenpresso"));
    }
    #[test]
    fn existing_profiles_start_in_tray_unless_disabled() {
        let mut xml = fresh(Path::new("Library"), "").unwrap();
        let p = Profile::parse(&xml).unwrap();
        assert!(p.start_minimized);
        assert!(!p.welcome_pending);
        set(&mut xml, "StartMinimized", "false");
        let p = Profile::parse(&xml).unwrap();
        assert!(!p.start_minimized);
        assert!(
            !Profile::parse(&encode(xml, &p).unwrap())
                .unwrap()
                .start_minimized
        );
    }
    #[test]
    fn settings_preserve_unknown_and_empty_shortcuts() {
        let mut xml = fresh(Path::new("Test & labs"), "").unwrap();
        set(&mut xml, "Note", "A < B & C");
        let mut p = Profile::parse(&xml).unwrap();
        assert_eq!(p.keys[0], "F24");
        p.folder = "Library & B".into();
        let new = encode(xml, &p).unwrap();
        assert_eq!(get(&new, "Note"), "A < B & C");
        assert_eq!(strings(&new, "Keys").len(), 19);
        assert_eq!(Profile::parse(&new).unwrap().folder, p.folder);
        assert_eq!(get(&get(&new, "Last"), "Width"), "0");
        assert_eq!(get(&new, "Width"), "670");
    }
    #[test]
    fn duplicate_bindings_are_rejected() {
        let s = fresh(Path::new("home"), "").unwrap();
        let mut p = Profile::parse(&s).unwrap();
        p.keys[6] = "F24".into();
        assert!(encode(s, &p).is_err())
    }
}
