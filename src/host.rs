use crate::{
    capture::{self, Frame},
    clipboard,
    output::{self, LocalTime},
    profile::{self, Profile, COMMANDS},
    scroll,
};
use std::{
    fs,
    mem::size_of,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{Diagnostics::Debug::MessageBeep, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const CLASS: *const u16 = w!("Silicon.Capture.Host.v1");
const ICON_MSG: u32 = WM_APP + 60;
const RUN: u32 = WM_APP + 61;
const SUSPEND: u32 = WM_APP + 62;
const RELOAD: u32 = WM_APP + 63;
const DONE: u32 = WM_APP + 64;
const TRAY_MENU: u32 = WM_APP + 65;
const TRAY_REFRESH: u32 = WM_APP + 66;
static TASKBAR: AtomicU32 = AtomicU32::new(0);
type Status = Result<Option<String>, String>;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn fixed<const N: usize>(s: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (i, ch) in s.encode_utf16().take(N - 1).enumerate() {
        out[i] = ch;
    }
    out
}
fn error() -> String {
    std::io::Error::last_os_error().to_string()
}
fn warn(message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            w!("Silicon"),
            MB_OK | MB_ICONWARNING,
        );
    }
}
fn log(dir: &Path, message: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("Silicon.log"))
    {
        let _ = writeln!(f, "{:?}  {}", std::time::SystemTime::now(), message);
    }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn studio_path() -> Result<PathBuf, String> {
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("Silicon.Studio.exe");
    if !path.exists() {
        return Err("Silicon.Studio.exe is missing. Reinstall the complete package.".to_owned());
    }
    Ok(path)
}
fn signal(action: &str) -> bool {
    let name = wide(&format!(r"Local\Silicon.Studio.1.Main{action}"));
    unsafe {
        let h = Handle(OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()));
        !h.0.is_null() && SetEvent(h.0) != 0
    }
}
pub(crate) fn flag(name: &str) -> bool {
    let name = wide(&format!(r"Local\Silicon.Studio.1.{name}"));
    unsafe {
        let h = Handle(OpenEventW(0x0010_0000, 0, name.as_ptr()));
        !h.0.is_null() && WaitForSingleObject(h.0, 0) == WAIT_OBJECT_0
    }
}
fn studio(action: &str) -> Result<(), String> {
    if signal(action) {
        return Ok(());
    }
    if matches!(action, "video" | "record") {
        hide_studio();
    }
    Command::new(studio_path()?)
        .arg(format!("--{action}"))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn hide_studio() -> bool {
    if !flag("Workspace") || !signal("hide") {
        return false;
    }
    for _ in 0..30 {
        if !flag("Workspace") {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(70));
    true
}

fn finish(hwnd: HWND, dir: &Path, p: &Profile, frame: Frame) -> Status {
    let encode = !p.clipboard_only;
    let bytes = if encode {
        Some(output::encode(&frame, &p.format)?)
    } else {
        None
    };
    let copied = if p.clipboard || p.clipboard_only {
        let dib = output::dib(&frame)?;
        clipboard::copy(hwnd, &dib, bytes.as_deref().filter(|_| p.format == "png"))
    } else {
        Ok(())
    };
    if let Some(data) = bytes {
        let name = LocalTime::now().file_name(&p.pattern)?;
        let dest = output::save(&p.folder, &name, &p.format, &data).map_err(|e| {
            if copied.is_ok() && p.clipboard {
                format!("Copied to the clipboard. Could not save the image. {e}")
            } else {
                e
            }
        })?;
        if let Err(e) = output::mark_owned(dir, &dest) {
            log(dir, &e);
        }
        signal("saved");
        match p.after.as_str() {
            "Edit" | "Pin" => {
                Command::new(studio_path()?)
                    .arg(if p.after == "Edit" {
                        "--editor"
                    } else {
                        "--pin"
                    })
                    .arg(&dest)
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
            "Workspace" => studio("workspace")?,
            "Notify" => {
                copied?;
                return Ok(Some(format!(
                    "Saved {}",
                    dest.file_name().unwrap().to_string_lossy()
                )));
            }
            _ => {}
        }
        if let Err(e) = copied {
            return Ok(Some(format!("Saved to disk. {e}")));
        }
    } else {
        copied?;
    }
    if p.sound {
        unsafe {
            MessageBeep(MB_OK);
        }
    }
    Ok(None)
}
fn take(hwnd: HWND, dir: &Path, action: &str) -> Status {
    let p = Profile::load(dir)?;
    // Freeze the actual desktop. Hiding the workspace before BitBlt also
    // captures the Windows fade animation and its partially transparent frame.
    if action == "delay" {
        thread::sleep(Duration::from_secs(p.delay as u64))
    }
    let direct = match action {
        "all" => Some(capture::desktop()),
        "window" => Some(capture::active_window()),
        "monitor" => Some(capture::monitor()),
        "repeat" if capture::visible(p.last) => Some(p.last),
        _ => None,
    };
    let mut auto_scroll = action == "scroll";
    let mut frame = if let Some(rect) = direct {
        capture::grab(rect, p.cursor)?
    } else {
        let selection = if matches!(action, "region" | "alternate" | "delay" | "repeat") {
            capture::pick_screenshot(p.cursor)
        } else {
            capture::pick(p.cursor, action == "color")
        }?;
        let Some(result) = selection else {
            return Ok(None);
        };
        if let Some(color) = result.color {
            clipboard::text(hwnd, &color)?;
            return Ok(None);
        }
        auto_scroll |= result.auto_scroll;
        result.frame
    };
    let rect = frame.rect;
    if auto_scroll || matches!(action, "manual" | "horizontal") {
        drop(frame);
        let Some(stitched) = scroll::scroll(rect, !auto_scroll, action == "horizontal")? else {
            return Ok(None);
        };
        frame = stitched;
    }
    let result = finish(hwnd, dir, &p, frame);
    if result.is_ok() {
        if let Err(e) = output::remember(dir, rect) {
            log(dir, &e);
        }
    }
    result
}
fn notification(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}
fn add_icon(hwnd: HWND, hicon: HICON, tip: &str) -> bool {
    let mut data = notification(hwnd);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    data.uCallbackMessage = ICON_MSG;
    data.hIcon = hicon;
    data.szTip = fixed(tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 || Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}
fn notice(hwnd: HWND, message: &str) {
    let mut data = notification(hwnd);
    data.uFlags = NIF_INFO;
    data.szInfoTitle = fixed("Silicon");
    data.szInfo = fixed(message);
    data.dwInfoFlags = NIIF_INFO;
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg != 0 && msg == TASKBAR.load(Ordering::Relaxed) {
        PostMessageW(hwnd, TRAY_REFRESH, 0, 0);
        return 0;
    }
    // Shell callbacks may arrive as SendMessage instead of queued messages.
    // Queue the action so it cannot re-enter the menu or capture state.
    match msg {
        ICON_MSG => {
            if l as u32 == WM_LBUTTONUP {
                PostMessageW(hwnd, RUN, 4, 0);
            }
            if l as u32 == WM_RBUTTONUP {
                PostMessageW(hwnd, TRAY_MENU, 0, 0);
            }
            0
        }
        WM_CLOSE => {
            PostMessageW(hwnd, RUN, 20, 0);
            0
        }
        WM_ENDSESSION if w != 0 => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}
struct Service {
    #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
    updates: crate::update::Updates,
    window: HWND,
    icon: HICON,
    dir: PathBuf,
    registered: Vec<usize>,
    keys: Vec<String>,
    busy: bool,
    paused: bool,
    tip: String,
    rx: mpsc::Receiver<Status>,
    tx: mpsc::Sender<Status>,
}
impl Service {
    // The shell can lag behind Run entries on sign-in. Shortcut registration
    // remains valid even while Explorer is starting or restarting.
    fn refresh_tray(&self) {
        unsafe {
            if add_icon(self.window, self.icon, &self.tip) {
                KillTimer(self.window, 3);
            } else {
                SetTimer(self.window, 3, 2000, None);
            }
        }
    }
    fn unregister(&mut self) {
        for id in self.registered.drain(..) {
            unsafe {
                UnregisterHotKey(self.window, 300 + id as i32);
            }
        }
    }
    fn bind(&mut self, p: Profile) -> Result<(), String> {
        self.unregister();
        self.keys = p.keys;
        let mut status = vec![std::process::id().to_string(), String::new()];
        let mut conflicts = Vec::new();
        for (i, key) in self.keys.iter().enumerate() {
            if key.is_empty() {
                continue;
            }
            let success = profile::shortcut(key).is_some_and(|(mods, vk)| unsafe {
                RegisterHotKey(self.window, i as i32 + 300, mods | MOD_NOREPEAT, vk) != 0
            });
            if success {
                self.registered.push(i);
                if i == 0 {
                    status[1] = key.clone();
                }
                status.push(format!("{} = {}", COMMANDS[i].0, key));
            } else {
                conflicts.push(format!("{} ({key})", COMMANDS[i].1));
            }
        }
        self.tip = if status[1].is_empty() {
            "Silicon · Screen capture".to_string()
        } else {
            format!("Silicon   /   {}", status[1])
        };
        self.refresh_tray();
        if !conflicts.is_empty() {
            notice(
                self.window,
                &format!("Shortcut already in use. {}", conflicts.join(", ")),
            );
            status.extend(conflicts.into_iter().map(|s| format!("Unavailable: {s}")));
        }
        fs::write(self.dir.join("ready.txt"), status.join("\r\n") + "\r\n")
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    unsafe fn popup(&self) -> Option<usize> {
        let m = CreatePopupMenu();
        if m.is_null() {
            return None;
        }
        let recording = flag("Recording");
        for id in [
            0, 3, 10, 11, 2, 12, 5, 16, 17, 99, 8, 9, 13, 18, 99, 7, 6, 99, 4, 14, 15, 19, 99, 20,
        ] {
            if id == 99 {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
                continue;
            }
            let mut label = if recording && (id == 6 || id == 7) {
                "Stop recording".to_string()
            } else {
                COMMANDS[id].1.to_owned()
            };
            if let Some(k) = self.keys.get(id).filter(|s| !s.is_empty()) {
                label.push('\t');
                label.push_str(k);
            }
            AppendMenuW(m, MF_STRING, id + 1, wide(&label).as_ptr());
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(self.window);
        let n = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            point.x,
            point.y,
            0,
            self.window,
            null(),
        );
        PostMessageW(self.window, WM_NULL, 0, 0);
        DestroyMenu(m);
        if n > 0 {
            Some(n as usize - 1)
        } else {
            None
        }
    }
    fn run(&mut self, id: usize) -> Result<(), String> {
        let Some(&(action, _)) = COMMANDS.get(id) else {
            return Ok(());
        };
        if action == "quit" {
            if self.busy || flag("Recording") || flag("Editing") || flag("Settings") {
                notice(self.window,"Finish your capture or recording and close open editors or settings before quitting.");
                return Ok(());
            }
            signal("quit");
            unsafe { PostQuitMessage(0) };
            return Ok(());
        }
        if self.busy || self.paused {
            return Ok(());
        }
        if matches!(action, "record" | "video" | "region" | "alternate") && flag("Recording") {
            return studio("record");
        }
        if matches!(
            action,
            "workspace"
                | "editor"
                | "pin"
                | "settings"
                | "android"
                | "record"
                | "video"
                | "ocr"
                | "barcode"
        ) {
            return studio(action);
        }
        self.busy = true;
        let tx = self.tx.clone();
        let handle = self.window as usize;
        let dir = self.dir.clone();
        let start = thread::Builder::new()
            .name("Silicon capture".into())
            .spawn(move || {
                let status = std::panic::catch_unwind(|| take(handle as HWND, &dir, action))
                    .unwrap_or_else(|_| {
                        Err("The selection could not be completed. Try a smaller area.".into())
                    });
                let _ = tx.send(status);
                unsafe {
                    PostMessageW(handle as HWND, DONE, 0, 0);
                }
            });
        if let Err(e) = start {
            self.busy = false;
            return Err(e.to_string());
        }
        Ok(())
    }
    fn handle(&mut self, msg: &MSG, taskbar: u32) -> Result<(), String> {
        unsafe {
            match msg.message {
                WM_HOTKEY if msg.wParam >= 300 => self.run(msg.wParam - 300)?,
                RUN => self.run(msg.wParam)?,
                TRAY_MENU => {
                    if let Some(id) = self.popup() {
                        // Let the compositor remove the popup before freezing the screen.
                        windows_sys::Win32::Graphics::Dwm::DwmFlush();
                        self.run(id)?
                    }
                }
                TRAY_REFRESH => self.refresh_tray(),
                WM_TIMER if msg.wParam == 3 => self.refresh_tray(),
                DONE => {
                    self.busy = false;
                    if let Ok(result) = self.rx.try_recv() {
                        if let Some(text) = result? {
                            notice(self.window, &text);
                        }
                    }
                }
                SUSPEND => {
                    self.paused = true;
                    self.unregister();
                    SetTimer(self.window, 2, 1500, None);
                }
                WM_TIMER if msg.wParam == 2 && self.paused && !flag("Settings") => {
                    self.paused = false;
                    KillTimer(self.window, 2);
                    self.bind(Profile::load(&self.dir)?)?;
                }
                RELOAD => {
                    #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
                    self.updates.reload(&self.dir);
                    self.paused = false;
                    KillTimer(self.window, 2);
                    self.bind(Profile::load(&self.dir)?)?;
                }
                #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
                n if n == WM_APP + 67 || (n == WM_TIMER && msg.wParam == 4) => {
                    if self
                        .updates
                        .tick(&self.dir, n == WM_APP + 67, self.paused || self.busy)
                    {
                        self.paused = true;
                        PostQuitMessage(0);
                    }
                }
                n if n != 0 && n == taskbar => self.refresh_tray(),
                _ => {
                    TranslateMessage(msg);
                    DispatchMessageW(msg);
                }
            }
        }
        Ok(())
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.unregister();
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &notification(self.window));
            DestroyWindow(self.window);
        }
        let _ = fs::remove_file(self.dir.join("ready.txt"));
    }
}
// Installer preflight. Do not stop a tray process if it owns a visible window.
fn visibility(pid: u32) -> i32 {
    struct State {
        pid: u32,
        visible: bool,
    }
    unsafe extern "system" fn inspect(window: HWND, arg: LPARAM) -> i32 {
        let state = &mut *(arg as *mut State);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if state.pid == pid && IsWindowVisible(window) != 0 {
            state.visible = true;
            return 0;
        }
        1
    }
    let mut state = State {
        pid,
        visible: false,
    };
    let ok = unsafe { EnumWindows(Some(inspect), (&mut state as *mut State) as LPARAM) };
    if state.visible {
        10
    } else if ok == 0 {
        2
    } else {
        0
    }
}
pub fn main() {
    #[cfg(feature = "distribution")]
    if let Some(arg @ ("--setup-signin" | "--remove-signin")) = std::env::args().nth(1).as_deref() {
        // The per-user installer must never open Studio or contact the live tray.
        let result = if arg == "--setup-signin" {
            crate::signin::initialize()
        } else {
            crate::signin::uninstall()
        };
        std::process::exit(i32::from(result.is_err()));
    }
    #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
    if std::env::args().nth(1).as_deref() == Some("--apply-update") {
        return crate::update::apply();
    }
    if std::env::args().nth(1).as_deref() == Some("--check-visible") {
        let status = std::env::args()
            .nth(2)
            .and_then(|pid| pid.parse::<u32>().ok())
            .filter(|&pid| pid > 0)
            .map(visibility)
            .unwrap_or(2);
        std::process::exit(status);
    }
    if let Err(e) = start() {
        if let Ok(dir) = profile::data_dir() {
            log(&dir, &e);
        }
        if !std::env::args().any(|a| a == "--tray") {
            warn(&e)
        }
        std::process::exit(1);
    }
}
fn start() -> Result<(), String> {
    let arg = std::env::args().nth(1);
    let action = arg
        .as_deref()
        .unwrap_or("--workspace")
        .trim_start_matches('-');
    let launch = if action == "tray" {
        None
    } else {
        Some(profile::index(action).ok_or_else(|| "Unknown Silicon command.".to_string())?)
    };
    let dir = profile::data_dir()?;
    let mutex =
        Handle(unsafe { CreateMutexW(null(), 0, w!("Local\\Silicon.Capture.Singleton.v1")) });
    let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if mutex.0.is_null() {
        return Err(error());
    }
    if existing {
        let Some(id) = launch else { return Ok(()) };
        for _ in 0..60 {
            let hwnd = unsafe { FindWindowW(CLASS, null()) };
            if !hwnd.is_null() {
                unsafe {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    AllowSetForegroundWindow(pid);
                    if PostMessageW(hwnd, RUN, id, 0) == 0 {
                        return Err(error());
                    }
                }
                return Ok(());
            }
            thread::sleep(Duration::from_millis(40));
        }
        return Err("Another Silicon instance is still starting.".into());
    }
    if action == "quit" {
        return Ok(());
    }
    if !dir.join("Settings.xml").exists() {
        if !Command::new(studio_path()?)
            .arg("--init")
            .status()
            .map_err(|e| e.to_string())?
            .success()
        {
            return Err("Failed to initialize Silicon settings.".into());
        }
    }
    // Only a plain cold launch may suppress the library. The existing-tray
    // path above always treats a second plain launch as an open request.
    let profile = Profile::load(&dir)?;
    let launch = if arg.is_none() && profile.start_minimized && !profile.welcome_pending {
        None
    } else {
        launch
    };
    unsafe {
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 1usize as _);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hIcon: icon,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(error());
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Silicon"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(error());
        }
        let (tx, rx) = mpsc::channel();
        let mut app = Service {
            #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
            updates: crate::update::Updates::new(&dir),
            window,
            icon,
            dir,
            rx,
            tx,
            busy: false,
            paused: false,
            registered: Vec::new(),
            keys: Vec::new(),
            tip: String::new(),
        };
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR.store(taskbar, Ordering::Relaxed);
        app.bind(profile)?;
        #[cfg(feature = "distribution")]
        if matches!(action, "tray" | "workspace" | "settings") {
            if let Err(reason) = crate::signin::initialize() {
                log(&app.dir, &reason);
            }
        }
        #[cfg(all(feature = "distribution", target_arch = "x86_64"))]
        SetTimer(window, 4, 5000, None);
        if let Some(id) = launch {
            PostMessageW(window, RUN, id, 0);
        }
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(error()),
                0 => break,
                _ => (),
            }
            if let Err(e) = app.handle(&msg, taskbar) {
                log(&app.dir, &e);
                notice(window, &e);
            }
        }
    }
    Ok(())
}
