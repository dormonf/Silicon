//! Native frozen desktop capture. All coordinates crossing the public boundary are
//! physical screen pixels, including negative virtual-desktop coordinates.
use std::mem::size_of;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[path = "capture/accessibility.rs"]
mod accessibility;
#[path = "capture/draw.rs"]
mod draw;
#[path = "capture/gdi.rs"]
mod gdi;
#[cfg(test)]
#[path = "capture/hosted.rs"]
mod hosted;
#[cfg(test)]
#[path = "capture/hosted_code.rs"]
mod hosted_code;
#[cfg(test)]
#[path = "capture/hosted_controls.rs"]
mod hosted_controls;
#[cfg(test)]
#[path = "capture/hosted_discord.rs"]
mod hosted_discord;
#[cfg(test)]
#[path = "capture/hosted_excel.rs"]
mod hosted_excel;
#[cfg(test)]
#[path = "capture/hosted_explorer.rs"]
mod hosted_explorer;
#[cfg(test)]
#[path = "capture/hosted_webexcel.rs"]
mod hosted_webexcel;
#[path = "capture/overlay.rs"]
mod overlay;
#[path = "capture/regions.rs"]
mod regions;

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone)]
pub struct Frame {
    pub rect: Rect,
    /// Top-down, tightly packed opaque BGRA, four bytes per pixel.
    pub bgra: Vec<u8>,
}

pub struct Selection {
    pub frame: Frame,
    pub color: Option<String>,
    pub auto_scroll: bool,
}

impl Rect {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    fn from_win(r: RECT) -> Self {
        Self::new(
            r.left,
            r.top,
            r.right.saturating_sub(r.left),
            r.bottom.saturating_sub(r.top),
        )
    }
    fn native(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.right(),
            bottom: self.bottom(),
        }
    }
    fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }
    fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }
    fn valid(self) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some()
            && self.y.checked_add(self.h).is_some()
    }
    fn contains(self, p: POINT) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    fn covers(self, other: Self) -> bool {
        other.valid()
            && other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }
    fn intersection(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self::new(
            x,
            y,
            self.right().min(other.right()).saturating_sub(x).max(0),
            self.bottom().min(other.bottom()).saturating_sub(y).max(0),
        )
    }
    fn local(self, origin: Self) -> Self {
        Self::new(self.x - origin.x, self.y - origin.y, self.w, self.h)
    }
    fn grow(self, n: i32) -> Self {
        Self::new(self.x - n, self.y - n, self.w + n * 2, self.h + n * 2)
    }
    fn drag(a: POINT, b: POINT) -> Self {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs() + 1,
            (a.y - b.y).abs() + 1,
        )
    }
    fn clamp_point(self, p: POINT) -> POINT {
        POINT {
            x: p.x.clamp(self.x, self.right() - 1),
            y: p.y.clamp(self.y, self.bottom() - 1),
        }
    }
}

pub fn desktop() -> Rect {
    unsafe {
        Rect::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

pub fn visible(rect: Rect) -> bool {
    desktop().covers(rect)
        && unsafe { !MonitorFromRect(&rect.native(), MONITOR_DEFAULTTONULL).is_null() }
}

fn cursor_position() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}

fn monitor_at(p: POINT) -> Rect {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            Rect::from_win(info.rcMonitor)
        } else {
            desktop()
        }
    }
}

fn dpi_at(p: POINT) -> i32 {
    let (mut x, mut y) = (96, 96);
    unsafe {
        GetDpiForMonitor(
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST),
            MDT_EFFECTIVE_DPI,
            &mut x,
            &mut y,
        );
    }
    x.clamp(96, 384) as i32
}

pub fn monitor() -> Rect {
    monitor_at(cursor_position())
}

fn window_class(hwnd: HWND) -> String {
    let mut class = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    String::from_utf16_lossy(&class[..n.max(0) as usize])
}

fn is_tray_window(class: &str) -> bool {
    matches!(
        class,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Silicon.Capture.Host.v1"
            | "#32768"
    )
}

fn window_bounds(hwnd: HWND, screen: Rect) -> Option<Rect> {
    unsafe {
        if hwnd.is_null()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || matches!(
                window_class(hwnd).as_str(),
                "Progman" | "WorkerW" | "SysShadow"
            )
        {
            return None;
        }
        let mut cloak = 0u32;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloak as *mut u32).cast(),
            4,
        ) == 0
            && cloak != 0
        {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut r as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) != 0
            && GetWindowRect(hwnd, &mut r) == 0
        {
            return None;
        }
        let rect = Rect::from_win(r).intersection(screen);
        rect.valid().then_some(rect)
    }
}

pub fn active_window() -> Rect {
    let foreground = unsafe { GetForegroundWindow() };
    let screen = desktop();
    if !foreground.is_null() && !is_tray_window(&window_class(foreground)) {
        return window_bounds(foreground, screen).unwrap_or_else(monitor);
    }
    // TrackPopupMenu may leave focus on the notification area or the hidden
    // launcher. Use the foremost real application, not the taskbar strip.
    Targets::collect(screen)
        .windows
        .into_iter()
        .find_map(|(hwnd, bounds)| {
            let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            (style & WS_EX_TOOLWINDOW == 0 && !is_tray_window(&window_class(hwnd)))
                .then_some(bounds)
        })
        .unwrap_or_else(monitor)
}

struct Targets {
    screen: Rect,
    windows: Vec<(HWND, Rect)>,
}

impl Targets {
    fn collect(screen: Rect) -> Self {
        unsafe extern "system" fn visit(hwnd: HWND, state: LPARAM) -> i32 {
            let targets = &mut *(state as *mut Targets);
            if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
                && hwnd != GetShellWindow()
            {
                if let Some(bounds) = window_bounds(hwnd, targets.screen) {
                    if bounds.w >= 8 && bounds.h >= 8 {
                        targets.windows.push((hwnd, bounds));
                    }
                }
            }
            1
        }
        let mut targets = Self {
            screen,
            windows: vec![],
        };
        // EnumWindows is synchronous, before the selector has its own HWND.
        unsafe {
            EnumWindows(Some(visit), (&mut targets as *mut Self) as LPARAM);
        }
        targets
    }

    fn window_at(&self, point: POINT) -> Option<(HWND, Rect)> {
        self.windows
            .iter()
            .copied()
            .find(|(_, r)| r.contains(point))
    }

    fn snap(
        &self,
        point: POINT,
        display: Rect,
        whole: bool,
        force_display: bool,
    ) -> (Rect, &'static str) {
        if force_display || point.y < display.y + 3 {
            return (display, "DISPLAY");
        }
        if whole {
            if let Some((_, outer)) = self.window_at(point) {
                return (outer, "WINDOW");
            }
        }
        (display, "DISPLAY")
    }
}

pub fn grab(rect: Rect, cursor: bool) -> Result<Frame, String> {
    if !visible(rect) {
        return Err("That area is outside the current displays. Select the region again.".into());
    }
    let pointer = if cursor {
        gdi::Pointer::snapshot()
    } else {
        None
    };
    let mut bitmap = gdi::Surface::freeze(rect)?;
    if let Some(pointer) = pointer {
        pointer.draw(bitmap.dc, rect);
    }
    bitmap.frame(rect, rect)
}

/// Call on a dedicated, per-monitor DPI-aware thread. No input hooks, nested
/// application dispatcher or modification of the parent thread's message queue.
pub fn pick(cursor: bool, color_mode: bool) -> Result<Option<Selection>, String> {
    overlay::run(cursor, color_mode, false)
}

/// Only regular screenshot requests advertise one-click scrolling. A picker
/// used to choose OCR, recording, color or manual stitch bounds never does.
pub fn pick_screenshot(cursor: bool) -> Result<Option<Selection>, String> {
    overlay::run(cursor, false, true)
}

fn color_text([b, g, r, _]: [u8; 4], rgb: bool) -> String {
    if rgb {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negative_origins_and_inclusive_drag() {
        let screen = Rect::new(-2560, -600, 6400, 2760);
        let a = POINT { x: -20, y: -160 };
        let b = POINT { x: 40, y: 50 };
        let drag = Rect::drag(a, b);
        assert_eq!(drag, Rect::drag(b, a));
        assert_eq!(drag.local(screen), Rect::new(2540, 440, 61, 211));
        assert!(screen.covers(drag));
        assert!(drag.contains(a) && drag.contains(b));
        assert!(!drag.contains(POINT { x: 41, y: 50 }));
        assert_eq!(Rect::drag(a, a), Rect::new(-20, -160, 1, 1));
        assert!(!screen.covers(Rect::new(i32::MAX - 1, 0, 60, 80)));
        assert!(!screen.covers(Rect::default()));
    }
    #[test]
    fn display_and_whole_window_shortcuts() {
        let display = Rect::new(-1920, -200, 1920, 1080);
        let outer = Rect::new(-1830, -200, 900, 890);
        let targets = Targets {
            screen: display,
            windows: vec![(null_mut(), outer)],
        };
        let inside = POINT { x: -1500, y: 10 };
        assert_eq!(
            targets.snap(inside, display, true, false),
            (outer, "WINDOW")
        );
        assert_eq!(
            targets.snap(inside, display, false, true),
            (display, "DISPLAY")
        );
        assert_eq!(
            targets.snap(POINT { x: -1600, y: -199 }, display, false, false),
            (display, "DISPLAY")
        );
        assert_eq!(
            outer.intersection(Rect::new(-1940, -260, 200, 120)),
            Rect::new(-1830, -200, 90, 60)
        );
    }
    #[test]
    fn correct_bgra_channel_order() {
        assert_eq!(color_text([13, 100, 255, 0], false), "#FF640D");
        assert_eq!(color_text([32, 27, 24, 255], true), "rgb(24, 27, 32)");
    }
    #[test]
    fn popup_and_host_are_not_active_capture_targets() {
        for class in [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Silicon.Capture.Host.v1",
            "#32768",
        ] {
            assert!(is_tray_window(class));
        }
        assert!(!is_tray_window("CabinetWClass"));
    }
}
