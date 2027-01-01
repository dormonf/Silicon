//! Per-user launch at sign-in. The real Windows entry is the source of truth.
//! Remember the first decision separately so deleting it outside Silicon sticks.
use crate::profile;
use std::{env, path::Path, ptr::null_mut};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const PREFS: PCWSTR = w!("Software\\dormonf\\SiliconPreferences");
const INITIALIZED: PCWSTR = w!("SignInInitialized");
const PUBLIC: PCWSTR = w!("Silicon Capture");
const MIGRATED: PCWSTR = w!("Silicon");
const CONFLICT: &str =
    "Another startup entry uses Silicon’s name. Check Windows Settings → Apps → Startup.";

fn error(code: u32) -> String {
    format!(
        "Windows startup is unavailable. {}",
        std::io::Error::from_raw_os_error(code as i32)
    )
}

fn read(key: PCWSTR, name: PCWSTR) -> Result<Option<String>, String> {
    let mut buf = [0u16; 261];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match code {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            let raw = &buf[..size as usize / 2];
            let text = raw.strip_suffix(&[0]).ok_or(CONFLICT)?;
            String::from_utf16(text)
                .map(Some)
                .map_err(|_| CONFLICT.into())
        }
        _ => Err(error(code)),
    }
}

fn write(key: PCWSTR, name: PCWSTR, value: Option<&str>) -> Result<(), String> {
    let code = if let Some(text) = value {
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                REG_SZ,
                wide.as_ptr().cast(),
                std::mem::size_of_val(wide.as_slice()) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) }
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(error(code))
    }
}

struct Entry {
    command: String,
    migrated: bool,
}

impl Entry {
    fn current() -> Result<Self, String> {
        let current = env::current_exe().map_err(|e| e.to_string())?;
        let exe = current.with_file_name("Silicon.exe");
        if !exe.is_file()
            || !current.file_name().is_some_and(|name| {
                name.eq_ignore_ascii_case("Silicon.exe")
                    || name.eq_ignore_ascii_case("Silicon.Studio.exe")
            })
        {
            return Err("Keep Silicon.exe beside Silicon.Studio.exe to start with Windows.".into());
        }
        let local = profile::data_dir()?;
        Self::for_exe(
            &exe,
            &local
                .with_file_name("Programs")
                .join("Silicon")
                .join("Silicon.exe"),
        )
    }

    fn for_exe(exe: &Path, migrated: &Path) -> Result<Self, String> {
        let path = exe
            .to_str()
            .ok_or("Windows cannot use this startup path.")?;
        let command = format!("\"{path}\" --tray");
        if command.encode_utf16().count() > 260 {
            return Err("Move Silicon to a shorter path to start it with Windows.".into());
        }
        Ok(Self {
            command,
            migrated: path.eq_ignore_ascii_case(&migrated.to_string_lossy()),
        })
    }

    fn name(&self) -> PCWSTR {
        if self.migrated {
            MIGRATED
        } else {
            PUBLIC
        }
    }

    fn enabled(&self) -> Result<bool, String> {
        match read(RUN, self.name())? {
            Some(value) if value.eq_ignore_ascii_case(&self.command) => Ok(true),
            Some(_) => Err(CONFLICT.into()),
            None => Ok(false),
        }
    }

    fn may_enable(&self) -> Result<(), String> {
        let other = if self.migrated { PUBLIC } else { MIGRATED };
        if read(RUN, other)?.is_some() {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    fn set(&self, enable: bool) -> Result<(), String> {
        if enable {
            self.may_enable()?;
        }
        if self.enabled()? != enable {
            write(RUN, self.name(), enable.then_some(self.command.as_str()))?;
        }
        Ok(())
    }
}

// Migration installs already have an explicit choice managed by Restore.ps1.
// Never re-enable them automatically after switching back to another tool.
pub fn initialize() -> Result<(), String> {
    let entry = Entry::current()?;
    if entry.migrated || read(PREFS, INITIALIZED)?.is_some() {
        return Ok(());
    }
    entry.set(true)?;
    write(PREFS, INITIALIZED, Some("1"))
}

pub fn uninstall() -> Result<(), String> {
    let entry = Entry::current()?;
    if !entry.migrated && entry.enabled()? {
        entry.set(false)?;
        if read(PREFS, INITIALIZED)?.is_some() {
            write(PREFS, INITIALIZED, None)?;
        }
    }
    Ok(())
}

pub struct Preference {
    entry: Entry,
    initial: bool,
    pub selected: bool,
}

impl Preference {
    pub fn load() -> Result<Self, String> {
        let entry = Entry::current()?;
        let initial = entry.enabled()?;
        if !initial {
            entry.may_enable()?;
        }
        Ok(Self {
            entry,
            initial,
            selected: initial,
        })
    }

    pub fn changed(&self) -> bool {
        self.selected != self.initial
    }

    pub fn save(&self, persist: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if self.entry.enabled()? != self.initial {
            return Err("Startup changed outside Silicon. Reopen Settings and try again.".into());
        }
        if !self.entry.migrated {
            write(PREFS, INITIALIZED, Some("1"))?;
        }
        self.entry.set(self.selected)?;
        if let Err(e) = persist() {
            self.entry
                .set(self.initial)
                .map_err(|reason| format!("{e} Startup could not be restored. {reason}"))?;
            return Err(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_quotes_the_tray_and_recognizes_the_migration_path() {
        let migrated = Path::new(r"C:\Example\Programs\Silicon\Silicon.exe");
        let owner = Entry::for_exe(migrated, migrated).unwrap();
        assert!(owner.migrated);
        let public = Entry::for_exe(Path::new(r"C:\My Tools\Silicon.exe"), migrated).unwrap();
        assert!(!public.migrated);
        assert_eq!(public.command, r#""C:\My Tools\Silicon.exe" --tray"#);
        assert!(Entry::for_exe(Path::new(&"a".repeat(260)), migrated).is_err());
    }
}
