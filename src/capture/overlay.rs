use super::{
    draw::{self, Canvas, View},
    gdi::{win_error, Pointer},
    regions::Hover,
    *,
};
use std::{
    cell::RefCell,
    ptr::null,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{System::LibraryLoader::GetModuleHandleW, UI::Input::KeyboardAndMouse::*},
};

const CLASS_NAME: *const u16 = w!("Silicon.FrozenSelector.v1");
static CLASS: OnceLock<Result<(), String>> = OnceLock::new();
thread_local! {
    // The application creates a dedicated picking thread. Never share a bitmap,
    // input queue, window handle or references to mutable state with the tray.
    static ACTIVE: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

struct Picker {
    canvas: Canvas,
    pointer: Option<Pointer>,
    targets: Targets,
    hover: Hover,
    view: View,
    anchor: Option<POINT>,
    pressed_region: Rect,
    allow_scroll: bool,
    scroll_press: Option<Rect>,
    scroll_path: Option<Instant>,
    auto_scroll: bool,
    ready: bool,
    finished: bool,
    accepted: bool,
}

fn key_down(key: u16) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

fn still_click(anchor: POINT, point: POINT) -> bool {
    (point.x - anchor.x).abs() < 3 && (point.y - anchor.y).abs() < 3
}

// Keep the existing affordance reachable across intervening nested elements.
// This is a short directional grace period, not a persistent selection lock.
fn approaching(button: Rect, from: POINT, to: POINT) -> bool {
    if button.contains(to) {
        return true;
    }
    let x = i64::from(button.x + button.w / 2 - from.x);
    let y = i64::from(button.y + button.h / 2 - from.y);
    let dx = i64::from(to.x - from.x);
    let dy = i64::from(to.y - from.y);
    let dot = x * dx + y * dy;
    let cross = (dx * y - dy * x).abs();
    dot > 0 && 2 * dot > dx * dx + dy * dy && cross <= dot
}

impl Picker {
    fn new(cursor: bool, color: bool, allow_scroll: bool) -> Result<Self, String> {
        let screen = desktop();
        if !screen.valid() {
            return Err("No desktop is available in this Windows session.".into());
        }
        let pointer = if color { None } else { Pointer::snapshot() };
        let canvas = Canvas::new(screen)?;
        let targets = Targets::collect(screen);
        let point = screen.clamp_point(cursor_position());
        let mut picker = Self {
            canvas,
            pointer,
            targets,
            hover: Hover::default(),
            view: View {
                screen,
                point,
                display: monitor_at(point),
                dpi: dpi_at(point),
                selected: Rect::default(),
                cursor: cursor && !color,
                color,
                rgb: false,
                help: true,
                dragging: false,
                scrollable: false,
                zoom: 9,
                mode: "REGION",
                position: None,
            },
            anchor: None,
            pressed_region: Rect::default(),
            allow_scroll: allow_scroll && !color,
            scroll_press: None,
            scroll_path: None,
            auto_scroll: false,
            ready: false,
            finished: false,
            accepted: false,
        };
        picker.update(point);
        Ok(picker)
    }

    fn update(&mut self, point: POINT) {
        self.scroll_path = None;
        if let Some(anchor) = self.anchor {
            if self.scroll_press.is_some() && still_click(anchor, point) {
                self.view.point = point;
                return;
            }
            // Once the pointer has dragged off a button, returning to the
            // origin on release cannot rearm scrolling.
            self.scroll_press = None;
        }
        let view = &mut self.view;
        view.point = view.screen.clamp_point(point);
        let p = view.point;
        if !view.display.contains(p) {
            view.display = monitor_at(p);
            view.dpi = dpi_at(p);
        }
        view.dragging = self.anchor.is_some();
        let (bounds, kind) = if view.color {
            (Rect::new(p.x, p.y, 1, 1), "COLOR")
        } else if let Some(anchor) = self.anchor {
            (Rect::drag(anchor, p), "REGION")
        } else {
            self.hover.select(
                &self.targets,
                &self.canvas.frozen,
                *view,
                key_down(VK_SHIFT),
                key_down(VK_CONTROL),
            )
        };
        view.selected = bounds.intersection(view.screen);
        view.mode = kind;
        view.scrollable = self.allow_scroll
            && !view.dragging
            && !matches!(kind, "WINDOW" | "DISPLAY")
            && self.hover.scroll_target(view.selected);
        view.position = if view.color || view.dragging {
            None
        } else {
            self.hover.position(view.selected)
        };
    }

    fn move_pointer(&mut self, p: POINT) {
        let v = self.view;
        if self.anchor.is_none()
            && !key_down(VK_SHIFT)
            && !key_down(VK_CONTROL)
            && v.display.contains(p)
            && v.selected.contains(p)
            && v.scroll_button()
                .is_some_and(|r| approaching(r, v.point, p))
        {
            self.view.point = p;
            self.scroll_path = Some(Instant::now());
            return;
        }
        self.update(p);
    }

    fn invalidate(&self, hwnd: HWND, previous: View) {
        for rect in draw::changes(previous, self.view) {
            unsafe {
                InvalidateRect(hwnd, &rect.native(), 0);
            }
        }
    }

    fn finish(&mut self, hwnd: HWND, accept: bool) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.accepted = accept && self.view.selected.valid();
        // Deactivation and cancellation may be synchronous messages sent while
        // the worker is blocked in GetMessageW. Wake just this window's queue.
        unsafe {
            PostMessageW(hwnd, WM_NULL, 0, 0);
        }
    }

    fn selection(mut self) -> Result<Option<Selection>, String> {
        if !self.accepted {
            return Ok(None);
        }
        let v = self.view;
        let color = if v.color {
            Some(color_text(
                self.canvas
                    .frozen
                    .pixel(v.point.x - v.screen.x, v.point.y - v.screen.y),
                v.rgb,
            ))
        } else {
            None
        };
        if v.cursor {
            if let Some(icon) = self.pointer {
                icon.draw(self.canvas.frozen.dc, v.screen);
            }
        }
        let frame = self.canvas.frozen.frame(v.screen, v.selected)?;
        Ok(Some(Selection {
            frame,
            color,
            auto_scroll: self.auto_scroll,
        }))
    }

    fn mouse_point(&self, lp: LPARAM) -> POINT {
        // Mouse LPARAM is signed client space. Use the actual cursor for virtual
        // desktops wider than the signed LPARAM coordinate fields.
        let s = self.view.screen;
        if s.w > i16::MAX as i32 || s.h > i16::MAX as i32 {
            return cursor_position();
        }
        POINT {
            x: s.x + (lp as i16 as i32),
            y: s.y + ((lp >> 16) as i16 as i32),
        }
    }

    unsafe fn handle(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let old = self.view;
        match msg {
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => {
                self.canvas.paint(hwnd, self.view, self.pointer.as_ref());
                return Some(0);
            }
            WM_CLOSE | WM_CANCELMODE | WM_RBUTTONDOWN | WM_DESTROY => self.finish(hwnd, false),
            WM_DISPLAYCHANGE | WM_DPICHANGED if self.ready => self.finish(hwnd, false),
            WM_ACTIVATEAPP if self.ready && wp == 0 => self.finish(hwnd, false),
            WM_CAPTURECHANGED if self.anchor.is_some() && lp != hwnd as isize => {
                self.finish(hwnd, false)
            }
            WM_TIMER if wp == 1 => {
                if GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
                    self.finish(hwnd, false);
                } else if !old.color && self.anchor.is_none() && !old.scroll_hot() {
                    let settled = self
                        .scroll_path
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(200));
                    if (self.scroll_path.is_none() || settled) && (self.hover.poll(old) || settled)
                    {
                        self.update(old.point);
                        self.invalidate(hwnd, old);
                    }
                }
                return Some(0);
            }
            WM_MOUSEMOVE => {
                let p = self.mouse_point(lp);
                if p.x == old.point.x && p.y == old.point.y {
                    return Some(0);
                }
                self.move_pointer(p);
            }
            WM_LBUTTONDOWN => {
                let p = self.mouse_point(lp);
                // Hit-test only the button that was already on screen. A
                // newly discovered scroll pane must never steal a normal click.
                self.scroll_press = old
                    .scroll_button()
                    .filter(|b| b.contains(p) && !key_down(VK_CONTROL) && !key_down(VK_SHIFT));
                if self.scroll_press.is_some() {
                    self.view.point = p;
                } else if p.x != old.point.x || p.y != old.point.y {
                    self.update(p);
                }
                self.pressed_region = self.view.selected;
                self.anchor = Some(self.view.point);
                self.view.dragging = self.scroll_press.is_none();
                SetCapture(hwnd);
            }
            WM_LBUTTONUP => {
                let Some(anchor) = self.anchor else {
                    return Some(0);
                };
                self.update(self.mouse_point(lp));
                let p = self.view.point;
                self.anchor = None;
                if !self.view.color && still_click(anchor, p) {
                    // Background geometry and modifier changes must never
                    // substitute a different target between press and release.
                    self.view.selected = self.pressed_region;
                    if let Some(button) = self.scroll_press.take() {
                        if !button.contains(p) {
                            ReleaseCapture();
                            self.update(p);
                            self.invalidate(hwnd, old);
                            return Some(0);
                        }
                        self.auto_scroll = true;
                    }
                }
                ReleaseCapture();
                self.finish(hwnd, true);
            }
            WM_MOUSEWHEEL => {
                let movement = ((wp >> 16) as i16 as i32).signum();
                self.view.zoom = (self.view.zoom + 2 * movement).clamp(3, 25);
            }
            WM_KEYUP if wp as u16 == VK_SHIFT || wp as u16 == VK_CONTROL => self.update(old.point),
            WM_KEYDOWN => {
                let key = wp as u16;
                let held = lp & (1 << 30) != 0;
                match key {
                    VK_ESCAPE => self.finish(hwnd, false),
                    VK_RETURN | VK_SPACE => self.finish(hwnd, true),
                    VK_TAB if !old.color && self.anchor.is_none() && !held => {
                        self.hover.cycle(key_down(VK_SHIFT));
                        self.update(old.point);
                    }
                    VK_M if !old.color && !held => self.view.cursor = !old.cursor,
                    VK_H if !held => {
                        if old.color {
                            self.view.rgb = !old.rgb;
                        } else {
                            self.view.help = !old.help;
                        }
                    }
                    VK_SHIFT | VK_CONTROL => self.update(old.point),
                    VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN => {
                        let step = if key_down(VK_SHIFT) { 10 } else { 1 };
                        let mut p = old.point;
                        match key {
                            VK_LEFT => p.x -= step,
                            VK_RIGHT => p.x += step,
                            VK_UP => p.y -= step,
                            _ => p.y += step,
                        }
                        SetCursorPos(p.x, p.y);
                        self.update(cursor_position());
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
        if !self.finished {
            self.invalidate(hwnd, old);
        }
        Some(0)
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Calls like SetCapture can dispatch nested window messages synchronously.
    // On reentry, let Windows handle them without aliasing mutable picker state.
    let handled = ACTIVE.with(|cell| {
        cell.try_borrow_mut()
            .ok()?
            .as_mut()?
            .handle(hwnd, msg, wp, lp)
    });
    handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
}

pub(super) fn run(
    cursor: bool,
    color: bool,
    allow_scroll: bool,
) -> Result<Option<Selection>, String> {
    if ACTIVE.with(|cell| cell.borrow().is_some()) {
        return Err("A selection is already in progress.".into());
    }
    let module = unsafe { GetModuleHandleW(null()) };
    CLASS
        .get_or_init(|| unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                lpszClassName: CLASS_NAME,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                Err(win_error("Could not register the selector window"))
            } else {
                Ok(())
            }
        })
        .clone()?;
    let picker = Picker::new(cursor, color, allow_scroll)?;
    let screen = picker.view.screen;
    ACTIVE.with(|cell| *cell.borrow_mut() = Some(picker));
    let mut error = None;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS_NAME,
            w!("Silicon selection"),
            WS_POPUP,
            screen.x,
            screen.y,
            screen.w,
            screen.h,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            error = Some(win_error("Could not open the selector"));
        } else {
            let shown = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                screen.x,
                screen.y,
                screen.w,
                screen.h,
                SWP_SHOWWINDOW,
            );
            if shown == 0 {
                error = Some(win_error("Could not display the capture overlay"));
            } else if screen != desktop() {
                error = Some("The display layout changed. Select a region again.".to_owned());
            } else {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
                UpdateWindow(hwnd);
                SetTimer(hwnd, 1, 85, None);
            }
            ACTIVE.with(|cell| {
                if let Some(state) = cell.borrow_mut().as_mut() {
                    state.ready = true;
                }
            });
            let mut message = MSG::default();
            while error.is_none()
                && ACTIVE.with(|cell| cell.borrow().as_ref().is_some_and(|p| !p.finished))
            {
                let status = GetMessageW(&mut message, null_mut(), 0, 0);
                if status <= 0 {
                    if status < 0 {
                        error = Some(win_error("Could not read selection input"));
                    }
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            KillTimer(hwnd, 1);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            DestroyWindow(hwnd);
        }
    }
    let state = ACTIVE.with(|cell| cell.borrow_mut().take());
    if let Some(error) = error {
        return Err(error);
    }
    state
        .ok_or("The capture session ended unexpectedly.")?
        .selection()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_grace_allows_reaching_scroll_button_but_not_drag_activation() {
        let button = Rect::new(-475, -50, 50, 50);
        let start = POINT { x: -1320, y: 760 };
        let halfway = POINT { x: -860, y: 352 };
        let end = POINT { x: -450, y: -25 };
        assert!(approaching(button, start, halfway));
        assert!(approaching(button, halfway, end));
        assert!(!approaching(button, halfway, start));
        assert!(!approaching(button, halfway, POINT { x: -790, y: 522 }));
        assert!(still_click(end, POINT { x: -449, y: -27 }));
        assert!(!still_click(end, POINT { x: -447, y: -25 }));
        assert!(!still_click(start, end));
    }
}
