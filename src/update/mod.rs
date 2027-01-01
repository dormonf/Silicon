//! Only the public Windows x64 distribution contacts the stable update feed.
mod http;
mod install;
mod manifest;
mod portable;

use crate::{
    host,
    profile::{self, Profile},
};
use install::Staged;
use manifest::{Manifest, CURRENT, FEED, LIMIT};
use std::{
    fs,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    System::SystemInformation::GetTickCount,
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};

const LAST: &str = "last-update-check.txt";
const DAY: u64 = 24 * 60 * 60;
const RETRY: u64 = 60 * 60;
type ResultOfCheck = Result<Option<Staged>, String>;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn status(dir: &Path, text: &str) {
    let _ = fs::write(dir.join("update-status.txt"), text);
}
fn enabled(dir: &Path) -> bool {
    Profile::load(dir).is_ok_and(|p| p.automatic_updates)
}
fn studio_open() -> bool {
    host::flag("Active")
        || host::flag("Workspace")
        || host::flag("Recording")
        || host::flag("Settings")
        || host::flag("Editing")
}
fn idle() -> bool {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe { GetLastInputInfo(&mut info) != 0 && GetTickCount().wrapping_sub(info.dwTime) >= 10000 }
}

fn check(dir: &Path) -> ResultOfCheck {
    let doc = http::get(FEED, 4096)?;
    let release = Manifest::parse(&doc)?;
    if !release.newer()? {
        return Ok(None);
    }
    let msi = install::is_msi()?;
    status(dir, &format!("Downloading Silicon {}…", release.version));
    let bytes = http::get(&release.url(msi), LIMIT)?;
    release.check(&bytes, msi)?;
    Staged::new(release.version, &doc, &bytes, msi).map(Some)
}

pub fn apply() {
    if let Err(e) = install::apply() {
        if let Ok(dir) = profile::data_dir() {
            status(&dir, &format!("Update failed. {e}"));
        }
    }
}

pub struct Updates {
    next: Instant,
    worker: Option<mpsc::Receiver<ResultOfCheck>>,
    pending: Option<Staged>,
    manual: bool,
    cleaned: bool,
}

impl Updates {
    pub fn new(dir: &Path) -> Self {
        let delay = fs::read_to_string(dir.join(LAST))
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .map(|due| due.saturating_sub(now()))
            .filter(|&d| d <= DAY)
            .unwrap_or(0);
        Self {
            next: Instant::now() + Duration::from_secs(delay),
            worker: None,
            pending: None,
            manual: false,
            cleaned: false,
        }
    }
    fn schedule(&mut self, dir: &Path, secs: u64) {
        self.next = Instant::now() + Duration::from_secs(secs);
        let _ = fs::write(dir.join(LAST), (now() + secs).to_string());
    }
    pub fn reload(&mut self, dir: &Path) {
        if !self.manual && !enabled(dir) && self.pending.take().is_some() {
            status(dir, "Automatic update canceled.");
        }
    }
    // Invoked by the tray's message loop. No network calls on this thread.
    pub fn tick(&mut self, dir: &Path, requested: bool, busy: bool) -> bool {
        if !self.cleaned {
            install::cleanup();
            self.cleaned = true;
        }
        if requested {
            self.manual = true;
        }
        if let Some(rx) = &self.worker {
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Update check interrupted.".to_string())
                }
                Err(mpsc::TryRecvError::Empty) => return false,
            };
            self.worker = None;
            if !self.manual && !enabled(dir) {
                status(dir, "Automatic updates are off.");
                return false;
            }
            match result {
                Ok(Some(bundle)) => {
                    status(dir,&format!("Silicon {} is ready to install. Close Studio and leave Silicon idle to finish.",bundle.version));
                    self.pending = Some(bundle);
                }
                Ok(None) => {
                    self.manual = false;
                    self.schedule(dir, DAY);
                    status(dir, &format!("Silicon {CURRENT} is up to date."));
                }
                Err(e) => {
                    self.manual = false;
                    self.schedule(dir, RETRY);
                    status(dir, &e);
                }
            }
            return false;
        }
        if self.pending.is_some() {
            if busy || studio_open() || (!self.manual && !idle()) {
                return false;
            }
            self.reload(dir);
            if let Some(mut bundle) = self.pending.take() {
                self.schedule(dir, RETRY);
                self.manual = false;
                status(dir, &format!("Installing Silicon {}…", bundle.version));
                match bundle.launch() {
                    Ok(()) => return true,
                    Err(e) => status(dir, &e),
                }
            }
            return false;
        }
        if !self.manual {
            if Instant::now() < self.next {
                return false;
            }
            if !enabled(dir) {
                self.next = Instant::now() + Duration::from_secs(60);
                return false;
            }
        }
        status(dir, "Checking for updates…");
        let (tx, rx) = mpsc::channel();
        let root = dir.to_owned();
        match thread::Builder::new()
            .name("Silicon updates".into())
            .spawn(move || {
                let _ = tx.send(check(&root));
            }) {
            Ok(_) => self.worker = Some(rx),
            Err(_) => {
                self.manual = false;
                self.schedule(dir, RETRY);
                status(dir, "Could not start the update check.");
            }
        }
        false
    }
}
