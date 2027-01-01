//! Run a copy of the current trusted tray from a fixed subfolder. This lets
//! Windows replace the original executable without a service or scheduled task.
use super::{
    manifest::{Manifest, CURRENT, LIMIT},
    status,
};
use crate::profile;
use std::{
    env, fs,
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{self, Command},
    ptr::null_mut,
    thread,
    time::Duration,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
        System::{Registry::*, SystemInformation::GetSystemDirectoryW, Threading::*},
    },
};

const STAGE: &str = ".silicon-update-v1";
const HELPER: &str = "Silicon.Update.exe";
const TRAY: &str = "Silicon.exe";
const DOC: &str = "Silicon-Update.json";
const MSI: &str = "Silicon-Windows-x64.msi";
const ZIP: &str = "Silicon-Windows-x64.zip";

fn err(e: std::io::Error) -> String {
    format!("Silicon could not access its update files. {e}")
}
fn home() -> Result<PathBuf, String> {
    let path = env::current_exe().map_err(err)?;
    if path
        .file_name()
        .is_none_or(|s| !s.eq_ignore_ascii_case(TRAY))
    {
        return Err("Keep the name Silicon.exe to enable updates.".into());
    }
    Ok(path
        .parent()
        .ok_or("Missing application folder.")?
        .to_owned())
}

pub(super) fn managed(home: &Path) -> Result<bool, String> {
    let dir = profile::data_dir()?.with_file_name("Silicon Capture");
    if !home
        .to_string_lossy()
        .eq_ignore_ascii_case(&dir.to_string_lossy())
    {
        return Ok(false);
    }
    // Never perform a loose-file swap in Windows Installer's directory.
    let mut buf = [0u16; 64];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\dormonf\\Silicon"),
            w!("Version"),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if code != 0 || String::from_utf16_lossy(&buf).trim_end_matches('\0') != CURRENT {
        return Err(
            "Windows Installer registration differs. Repair Silicon with the latest MSI.".into(),
        );
    }
    Ok(true)
}
pub(super) fn is_msi() -> Result<bool, String> {
    managed(&home()?)
}

fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

fn clean(stage: &Path) {
    if !plain_dir(stage) {
        return;
    }
    for name in [DOC, MSI, ZIP, HELPER] {
        let file = stage.join(name);
        if fs::symlink_metadata(&file)
            .is_ok_and(|m| m.is_file() && m.file_attributes() & 0x400 == 0)
        {
            let _ = fs::remove_file(file);
        }
    }
    let _ = fs::remove_dir(stage);
}

pub(super) fn cleanup() {
    if let Ok(root) = home() {
        let stage = root.join(STAGE);
        if plain_dir(&stage) {
            clean(&stage)
        }
    }
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = fs::File::create_new(path).map_err(err)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(err)
}

pub(super) struct Staged {
    dir: PathBuf,
    pub version: String,
    started: bool,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.started {
            clean(&self.dir)
        }
    }
}
impl Staged {
    pub fn new(version: String, doc: &[u8], bytes: &[u8], msi: bool) -> Result<Self, String> {
        let root = home()?;
        let dir = root.join(STAGE);
        fs::create_dir(&dir).map_err(err)?;
        let staged = Self {
            dir,
            version,
            started: false,
        };
        save(&staged.dir.join(DOC), doc)?;
        save(&staged.dir.join(if msi { MSI } else { ZIP }), bytes)?;
        save(
            &staged.dir.join(HELPER),
            &fs::read(root.join(TRAY)).map_err(err)?,
        )?;
        Ok(staged)
    }
    pub fn launch(&mut self) -> Result<(), String> {
        let helper = self.dir.join(HELPER);
        let (_lock, copy) = locked(&helper, LIMIT)?;
        if copy != fs::read(env::current_exe().map_err(err)?).map_err(err)? {
            return Err("The updater changed. Restart Silicon and check again.".into());
        }
        Command::new(helper)
            .current_dir(&self.dir)
            .arg("--apply-update")
            .arg(process::id().to_string())
            .spawn()
            .map_err(err)?;
        self.started = true;
        Ok(())
    }
}

fn locked(path: &Path, limit: usize) -> Result<(fs::File, Vec<u8>), String> {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(err)?;
    if file.metadata().map_err(err)?.len() > limit as u64 {
        return Err("Oversized update file.".into());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(err)?;
    Ok((file, bytes))
}

fn install_msi(path: &Path) -> Result<(), String> {
    let mut system = [0u16; 512];
    let n = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if n == 0 || n >= system.len() {
        return Err("Windows Installer unavailable.".into());
    }
    let system = PathBuf::from(String::from_utf16_lossy(&system[..n]));
    let result = Command::new(system.join("msiexec.exe"))
        .current_dir(&system)
        .arg("/i")
        .arg(path)
        .args(["/qn", "/norestart", "MSIRESTARTMANAGERCONTROL=Disable"])
        .status()
        .map_err(err)?;
    if !result.success() {
        return Err(format!(
            "Windows Installer returned {result}. Try again later."
        ));
    }
    Ok(())
}

fn wait_for_tray(pid: u32) -> bool {
    unsafe {
        let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if p.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let stopped = WaitForSingleObject(p, 15000) == WAIT_OBJECT_0;
        CloseHandle(p);
        stopped
    }
}

fn restart(root: &Path, dir: &Path) -> Result<(), String> {
    let mut child = Command::new(root.join(TRAY))
        .arg("--tray")
        .arg(super::AFTER_UPDATE)
        .current_dir(root)
        .spawn()
        .map_err(err)?;
    let pid = child.id().to_string();
    for _ in 0..100 {
        if child.try_wait().map_err(err)?.is_some() {
            return Err("Silicon exited before becoming ready.".into());
        }
        if fs::read_to_string(dir.join("ready.txt"))
            .is_ok_and(|s| s.lines().next() == Some(pid.as_str()))
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("Could not confirm the new tray. Reopen Silicon to check.".into())
}

fn replace(root: &Path, stage: &Path, dir: &Path) -> Result<String, String> {
    let (_, doc) = locked(&stage.join(DOC), 4096)?;
    let manifest = Manifest::parse(&doc)?;
    if !manifest.newer()? {
        return Err("Silicon is already up to date.".into());
    }
    let msi = managed(root)?;
    let path = stage.join(if msi { MSI } else { ZIP });
    // Prevent writes and deletion between checking the package and invoking MSI.
    let (_package, bytes) = locked(&path, LIMIT)?;
    manifest.check(&bytes, msi)?;
    if super::studio_open() {
        return Err("Studio is active. Please retry after closing Studio.".into());
    }
    if msi {
        install_msi(&path)?;
        restart(root, dir)?;
    } else {
        let swap = super::portable::apply(root, &bytes)?;
        restart(root, dir)?;
        swap.commit();
    }
    Ok(format!("Updated to Silicon {}.", manifest.version))
}

pub(super) fn apply() -> Result<(), String> {
    let pid = env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .filter(|&id| id > 0)
        .ok_or("Missing tray process.")?;
    let exe = env::current_exe().map_err(err)?;
    let stage = exe.parent().ok_or("Missing update folder.")?;
    let root = stage.parent().ok_or("Missing install folder.")?;
    if exe != root.join(STAGE).join(HELPER)
        || !plain_dir(stage)
        || !plain_dir(root)
        || fs::read(root.join(TRAY)).map_err(err)? != fs::read(&exe).map_err(err)?
    {
        return Err("Invalid update helper location.".into());
    }
    if !wait_for_tray(pid) {
        return Err("Silicon did not close. Try again later.".into());
    }
    let dir = profile::data_dir()?;
    match replace(root, stage, &dir) {
        Ok(message) => status(&dir, &message),
        Err(e) => {
            status(&dir, &format!("Update failed. {e}"));
            let _ = restart(root, &dir);
        }
    }
    clean(stage);
    Ok(())
}
