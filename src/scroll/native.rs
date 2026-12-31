//! The caller supplies a dedicated, DPI-aware thread. All HWNDs, the message
//! pump, and the status model stay on that thread for the entire capture.
use super::{dimensions, Frame, Progress, Rect, Stitcher, MAX_SCROLLS};
use crate::capture::{grab, visible};
use std::ptr::null_mut;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[path = "status.rs"]
mod status;
use status::{Action, Status};

fn pressed(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
fn input_down() -> bool {
    [
        VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON, VK_MBUTTON,
    ]
    .into_iter()
    .any(pressed)
}
fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}

#[derive(Copy, Clone, PartialEq, Eq)]
struct WindowId {
    root: HWND,
    process: u32,
    thread: u32,
}
fn identify(hwnd: HWND) -> WindowId {
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOT);
        let mut process = 0;
        let thread = GetWindowThreadProcessId(root, &mut process);
        WindowId {
            root,
            process,
            thread,
        }
    }
}

struct Target {
    area: Rect,
    center: POINT,
    current: WindowId,
    corners: [(POINT, WindowId); 4],
    pointer: POINT,
    foreground: HWND,
}

impl Target {
    fn new(area: Rect) -> Result<Self, String> {
        if !visible(area) {
            return Err("Select the scrolling area again on a connected display.".into());
        }
        let center = POINT {
            x: area.x + area.w / 2,
            y: area.y + area.h / 2,
        };
        let current = identify(unsafe { WindowFromPoint(center) });
        if current.root.is_null() || current.thread == 0 {
            return Err("No scrolling window was found at the center of this selection.".into());
        }
        let corners = [
            (2, 2),
            (area.w - 3, 2),
            (2, area.h - 3),
            (area.w - 3, area.h - 3),
        ]
        .map(|(dx, dy)| {
            let p = POINT {
                x: area.x + dx,
                y: area.y + dy,
            };
            (p, identify(unsafe { WindowFromPoint(p) }))
        });
        let pointer = cursor().ok_or("The desktop pointer is unavailable.")?;
        Ok(Self {
            area,
            center,
            current,
            corners,
            pointer,
            foreground: unsafe { GetForegroundWindow() },
        })
    }

    fn same(&self) -> bool {
        visible(self.area)
            && identify(unsafe { WindowFromPoint(self.center) }) == self.current
            && self
                .corners
                .iter()
                .all(|(p, id)| identify(unsafe { WindowFromPoint(*p) }) == *id)
    }

    fn auto_interrupted(&self) -> bool {
        let Some(point) = cursor() else { return true };
        input_down()
            || point.x.abs_diff(self.pointer.x) > 8
            || point.y.abs_diff(self.pointer.y) > 8
            || unsafe { GetForegroundWindow() } != self.foreground
    }

    fn frame(&self) -> Result<Option<Frame>, String> {
        if !self.same() {
            return Ok(None);
        }
        let image = grab(self.area, false)?;
        // A window switched out while the pixels were being copied. Discard
        // this frame instead of including the newly visible application.
        Ok(self.same().then_some(image))
    }

    fn wheel(&self, horizontal: bool, notches: usize) -> bool {
        if self.auto_interrupted() || !self.same() {
            return false;
        }
        let (Ok(x), Ok(y)) = (i16::try_from(self.center.x), i16::try_from(self.center.y)) else {
            return false;
        };
        let pos = (x as u16 as u32 | ((y as u16 as u32) << 16)) as isize;
        let delta = (if horizontal { 120 } else { -120 }) * notches as i32;
        let message = if horizontal {
            WM_MOUSEHWHEEL
        } else {
            WM_MOUSEWHEEL
        };
        // Address the intended content window, never the desktop input queue.
        // No pointer warping or modifier synthesis, even on a failed scroll.
        unsafe {
            let child = WindowFromPoint(self.center);
            if identify(child) != self.current {
                return false;
            }
            SendMessageTimeoutW(
                child,
                message,
                (delta as u16 as usize) << 16,
                pos,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                350,
                null_mut(),
            ) != 0
        }
    }
}

fn wait(status: &Status, auto: Option<&Target>, timeout: Option<Duration>) -> Action {
    let since = Instant::now();
    loop {
        let action = status.poll();
        if pressed(VK_ESCAPE) || auto.is_some_and(Target::auto_interrupted) {
            return Action::Finish;
        }
        if action == Action::Finish
            || action == Action::Cancel
            || (action == Action::Add && timeout.is_none())
        {
            return action;
        }
        if timeout.is_some_and(|duration| since.elapsed() >= duration) {
            return Action::None;
        }
        sleep(Duration::from_millis(15));
    }
}

fn report_partial(reason: &str) {
    let message: Vec<u16> = format!("{reason}\n\nSilicon will keep the part that matched.")
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe {
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            windows_sys::w!("Scrolling capture"),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST,
        );
    }
}

pub(super) fn run(rect: Rect, manual: bool, horizontal: bool) -> Result<Option<Frame>, String> {
    const WINDOW_CHANGED: &str = "Return to the original window, then try again.";
    const AUTO_FAILED: &str =
        "This window did not scroll. Select the moving content or try manual scrolling.";
    const NO_MATCH: &str =
        "The views did not overlap reliably. Exclude sidebars and try a smaller scroll.";
    const LIMIT: &str = "The image reached the size limit. Continue with a second capture.";
    // Wait for the region picker and shortcut to clear before taking a baseline.
    sleep(Duration::from_millis(160));
    for _ in 0..25 {
        if !input_down() {
            break;
        }
        sleep(Duration::from_millis(40));
    }
    if pressed(VK_ESCAPE) || input_down() {
        return Ok(None);
    }
    unsafe {
        DwmFlush();
    }
    let target = Target::new(rect)?;
    let Some(first) = target.frame()? else {
        return Ok(None);
    };
    let mut stitch = Stitcher::new(first, horizontal)?;
    let status = Status::new(rect, target.center, manual, horizontal)?;
    let (length, _) = dimensions(rect, horizontal);
    let mut notches = 1;
    let mut feedback: Option<&str> = None;
    let mut issue = None;
    loop {
        status.show(stitch.total, feedback.take());
        if manual {
            match wait(&status, None, None) {
                Action::Add => (),
                Action::Cancel => return Ok(None),
                _ => break,
            }
            match wait(&status, None, Some(Duration::from_millis(90))) {
                Action::Cancel => return Ok(None),
                Action::Finish => break,
                _ => (),
            }
        } else {
            if status.poll() != Action::None || target.auto_interrupted() || pressed(VK_ESCAPE) {
                break;
            }
            // Hide only when the panel covers one of the protected sample points.
            status.clear_probes(target.center, target.corners.iter().map(|(p, _)| *p));
            if !target.wheel(horizontal, notches) {
                if !target.auto_interrupted() {
                    issue = Some(AUTO_FAILED);
                }
                break;
            }
            status.show(stitch.total, None);
            if wait(&status, Some(&target), Some(Duration::from_millis(420))) != Action::None {
                break;
            }
        }
        status.clear_frame();
        let Some(frame) = target.frame()? else {
            if manual {
                feedback = Some(WINDOW_CHANGED);
                continue;
            }
            break;
        };
        match stitch.add(frame)? {
            Progress::Unchanged if manual => {
                feedback = Some("No movement detected. Scroll a little and retry.")
            }
            Progress::Unchanged => {
                if stitch.pieces.is_empty() {
                    issue = Some(AUTO_FAILED);
                }
                break;
            }
            Progress::NoOverlap if manual => {
                feedback = Some(if horizontal {
                    "No overlap. Scroll left a little and retry."
                } else {
                    "No overlap. Scroll up a little and retry."
                });
            }
            Progress::NoOverlap => {
                issue = Some(NO_MATCH);
                break;
            }
            Progress::Limit => {
                issue = Some(LIMIT);
                break;
            }
            Progress::Added(shift) => {
                if stitch.pieces.len() == 1 {
                    notches = ((length as f64 * 0.42 / shift as f64).round() as usize).clamp(1, 6);
                }
                if stitch.pieces.len() >= MAX_SCROLLS {
                    issue =
                        Some("This capture reached 48 scrolls. Continue with a second capture.");
                    break;
                }
            }
        }
    }
    drop(status);
    if stitch.pieces.is_empty() {
        return match issue {
            Some(problem) => Err(problem.into()),
            None => Ok(None),
        };
    }
    if let Some(reason) = issue {
        report_partial(reason);
    }
    stitch.finish().map(Some)
}
