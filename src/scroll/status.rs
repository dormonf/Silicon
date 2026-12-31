use super::Rect;
use std::cell::Cell;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::*};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: *const u16 = windows_sys::w!("Silicon.Scroll.Progress.1");
const ADD: i32 = 0x1549;
const FINISH: i32 = 0x154a;
const WHITE: u32 = 0xffffff;
const INK: u32 = 0x201b18; // COLORREF is 0x00BBGGRR.
const ORANGE: u32 = 0x0d64ff;
const SECONDARY: u32 = 0x605a55;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    None,
    Add,
    Finish,
    Cancel,
}

#[derive(Clone, Copy)]
struct Model {
    dpi: i32,
    manual: bool,
    horizontal: bool,
    add_key: bool,
    esc_key: bool,
    total: usize,
    feedback: Option<&'static str>,
    action: Action,
}

impl Model {
    fn px(self, value: i32) -> i32 {
        (value * self.dpi + 48) / 96
    }
    fn rect(self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    fn panel(self) -> RECT {
        if self.manual {
            self.rect(0, 0, 390, 102)
        } else {
            self.rect(0, 0, 322, 54)
        }
    }
    fn button(self, action: Action) -> RECT {
        match action {
            Action::Add => self.rect(15, 60, 143, 30),
            Action::Finish if self.manual => self.rect(166, 60, 120, 30),
            Action::Finish => self.rect(201, 11, 108, 32),
            _ => self.rect(294, 60, 82, 30),
        }
    }
    fn click(self, x: i32, y: i32) -> Action {
        if !self.manual {
            return Action::Finish;
        }
        for action in [Action::Add, Action::Finish, Action::Cancel] {
            let r = self.button(action);
            if x >= r.left && y >= r.top && x < r.right && y < r.bottom {
                return action;
            }
        }
        Action::None
    }
}

fn fill(dc: HDC, r: RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        if !brush.is_null() {
            FillRect(dc, &r, brush);
            DeleteObject(brush);
        }
    }
}
fn text(dc: HDC, mut bounds: RECT, content: &str, color: u32, font: HFONT, align: u32) {
    let value: Vec<u16> = content.encode_utf16().collect();
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            value.as_ptr(),
            value.len() as i32,
            &mut bounds,
            align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        if !old.is_null() {
            SelectObject(dc, old);
        }
    }
}
fn font(m: Model, bold: bool) -> HFONT {
    unsafe {
        CreateFontW(
            -m.px(if bold { 13 } else { 12 }),
            0,
            0,
            0,
            if bold { 650 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            windows_sys::w!("Segoe UI"),
        )
    }
}
fn draw(dc: HDC, m: Model) {
    let (bold, regular) = (font(m, true), font(m, false));
    let panel = m.panel();
    fill(dc, panel, INK);
    fill(
        dc,
        RECT {
            left: 1,
            top: 1,
            right: panel.right - 1,
            bottom: panel.bottom - 1,
        },
        WHITE,
    );
    fill(
        dc,
        RECT {
            left: 1,
            top: 1,
            right: m.px(5),
            bottom: panel.bottom - 1,
        },
        ORANGE,
    );
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
    }
    let finish = m.button(Action::Finish);
    fill(dc, finish, INK);
    text(dc, finish, "Finish   Esc", WHITE, bold, DT_CENTER);
    let size = format!("{} px", m.total);
    if m.manual {
        text(
            dc,
            m.rect(15, 7, 255, 23),
            if m.horizontal {
                "HORIZONTAL CAPTURE"
            } else {
                "VERTICAL CAPTURE"
            },
            INK,
            bold,
            DT_LEFT,
        );
        text(dc, m.rect(274, 7, 102, 23), &size, INK, bold, DT_RIGHT);
        let guide = m.feedback.unwrap_or(if m.horizontal {
            "Scroll right about half a view, then add a frame."
        } else {
            "Scroll down about half a view, then add a frame."
        });
        text(
            dc,
            m.rect(15, 29, 361, 24),
            guide,
            SECONDARY,
            regular,
            DT_LEFT,
        );
        let add = m.button(Action::Add);
        fill(dc, add, ORANGE);
        text(
            dc,
            add,
            if m.add_key {
                "Add frame   F8"
            } else {
                "Add frame"
            },
            INK,
            bold,
            DT_CENTER,
        );
        let cancel = m.button(Action::Cancel);
        fill(dc, cancel, 0xefedec);
        text(dc, cancel, "Cancel", INK, bold, DT_CENTER);
    } else {
        text(
            dc,
            m.rect(15, 6, 180, 20),
            &format!("SCROLLING   /   {size}"),
            INK,
            bold,
            DT_LEFT,
        );
        text(
            dc,
            m.rect(15, 25, 180, 21),
            "Move the pointer to finish",
            SECONDARY,
            regular,
            DT_LEFT,
        );
    }
    unsafe {
        DeleteObject(bold);
        DeleteObject(regular);
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Attached only after creation and detached before destruction. The Box
    // holds a stable address; copying the model avoids re-entrant mutable borrows.
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Cell<Model>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    let cell = &*ptr;
    let mut m = cell.get();
    let action = match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if !dc.is_null() {
                draw(dc, m);
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_CLOSE => Action::Finish,
        WM_HOTKEY if w == ADD as usize => Action::Add,
        WM_HOTKEY if w == FINISH as usize => Action::Finish,
        WM_LBUTTONUP => m.click(l as i16 as i32, (l >> 16) as i16 as i32),
        _ => return DefWindowProcW(hwnd, msg, w, l),
    };
    if !matches!(m.action, Action::Cancel | Action::Finish) && action != Action::None {
        m.action = action;
        cell.set(m);
    }
    0
}

pub(super) struct Status {
    hwnd: HWND,
    state: Box<Cell<Model>>,
    bounds: RECT,
    overlap: bool,
}

impl Status {
    pub(super) fn new(
        area: Rect,
        center: POINT,
        manual: bool,
        horizontal: bool,
    ) -> Result<Self, String> {
        unsafe {
            let module = GetModuleHandleW(null());
            static REGISTERED: OnceLock<bool> = OnceLock::new();
            if !REGISTERED.get_or_init(|| {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: module,
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                RegisterClassW(&class) != 0
            }) {
                return Err("Unable to register the scrolling control.".into());
            }
            let monitor = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
            let mut display = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut display) == 0 {
                return Err("The selected display is unavailable.".into());
            }
            let work = display.rcWork;
            let (mut dpi, mut dy) = (96, 96);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) < 0 {
                dpi = 96;
            }
            let mut m = Model {
                dpi: dpi.clamp(72, 768) as i32,
                manual,
                horizontal,
                add_key: false,
                esc_key: false,
                total: 0,
                feedback: None,
                action: Action::None,
            };
            let (w, h, margin) = (m.panel().right, m.panel().bottom, m.px(10));
            let left = work.left + margin;
            let right = (work.right - margin - w).max(left);
            let top = work.top + margin;
            let bottom = (work.bottom - margin - h).max(top);
            let x = (center.x - w / 2).clamp(left, right);
            let y = (center.y - h / 2).clamp(top, bottom);
            let mut bounds = RECT::default();
            let mut overlap = true;
            for (cx, cy) in [
                (x, area.y - h - margin),
                (x, area.y + area.h + margin),
                (area.x + area.w + margin, y),
                (area.x - w - margin, y),
                (x, top),
            ] {
                let (x, y) = (cx.clamp(left, right), cy.clamp(top, bottom));
                bounds = RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                overlap = bounds.left < area.x + area.w
                    && bounds.right > area.x
                    && bounds.top < area.y + area.h
                    && bounds.bottom > area.y;
                if !overlap {
                    break;
                }
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                windows_sys::w!("Silicon scrolling capture"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                w,
                h,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err("Unable to display scrolling controls.".into());
            }
            m.add_key = manual && RegisterHotKey(hwnd, ADD, MOD_NOREPEAT, VK_F8 as u32) != 0;
            m.esc_key = RegisterHotKey(hwnd, FINISH, MOD_NOREPEAT, VK_ESCAPE as u32) != 0;
            let state = Box::new(Cell::new(m));
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&*state as *const Cell<Model>) as isize,
            );
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            Ok(Self {
                hwnd,
                state,
                bounds,
                overlap,
            })
        }
    }
    pub(super) fn show(&self, total: usize, feedback: Option<&'static str>) {
        let mut model = self.state.get();
        model.total = total;
        model.feedback = feedback;
        self.state.set(model);
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
    }
    pub(super) fn clear_probes(&self, center: POINT, corners: impl Iterator<Item = POINT>) {
        let r = self.bounds;
        if std::iter::once(center)
            .chain(corners)
            .any(|p| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
        {
            self.clear_frame();
        }
    }
    pub(super) fn clear_frame(&self) {
        if self.overlap {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
                DwmFlush();
            }
        }
    }
    pub(super) fn poll(&self) -> Action {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Action::Cancel;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let mut model = self.state.get();
        let action = model.action;
        model.action = Action::None;
        self.state.set(model);
        action
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        unsafe {
            let m = self.state.get();
            if m.add_key {
                UnregisterHotKey(self.hwnd, ADD);
            }
            if m.esc_key {
                UnregisterHotKey(self.hwnd, FINISH);
            }
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}
