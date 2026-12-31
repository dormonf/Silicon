use super::{accessibility::Probe, draw::View, gdi::Surface, *};
use crate::snap::{self, Kind, Region};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
};

fn client_bounds(root: HWND, outer: Rect) -> Rect {
    let mut r = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        if GetClientRect(root, &mut r) == 0 || ClientToScreen(root, &mut origin) == 0 {
            return outer;
        }
    }
    snap::clip(Rect::new(origin.x, origin.y, r.right, r.bottom), outer).unwrap_or(outer)
}

fn renderer(class: &str) -> bool {
    matches!(
        class,
        "Chrome_RenderWidgetHostHWND" | "Internet Explorer_Server" | "MozillaContentWindowClass"
    )
}

// Chromium and Gecko also host mail clients, IDEs and chat programs. Only
// use a web browser's special viewport preference for the actual browser.
// Other apps still participate in all of the ordinary document hit testing.
fn browser(hwnd: HWND) -> bool {
    let class = window_class(hwnd);
    if class == "IEFrame" {
        return true;
    }
    if !class.starts_with("Chrome_WidgetWin_")
        && !matches!(
            class.as_str(),
            "MozillaWindowClass" | "CefBrowserWindow" | "ApplicationFrameWindow"
        )
    {
        return false;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        ok != 0 && snap::browser_executable(&String::from_utf16_lossy(&path[..n as usize]))
    }
}

fn vertical_scroll(hwnd: HWND) -> bool {
    let mut info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE,
        ..Default::default()
    };
    unsafe {
        GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VSCROLL != 0
            && GetScrollInfo(hwnd, SB_VERT, &mut info) != 0
            && info.nMax > info.nMin
            && i64::from(info.nMax) - i64::from(info.nMin) + 1 > i64::from(info.nPage)
    }
}

fn window_chrome(hwnd: HWND, outer: Rect, client: Rect, regions: &mut Vec<Region>) {
    let mut title = TITLEBARINFO {
        cbSize: size_of::<TITLEBARINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetTitleBarInfo(hwnd, &mut title) } != 0 && title.rgstate[0] & 0x8000 == 0 {
        let rect = Rect::from_win(title.rcTitleBar).intersection(outer);
        if rect.valid() && rect.y <= outer.y + outer.h / 5 && rect.h < outer.h / 3 {
            regions.push(Region::new(rect, Kind::Title));
        }
    }
    if vertical_scroll(hwnd) {
        regions.push(Region::new(client, Kind::Scrollable))
    }
}

fn render_targets(root: HWND) -> Vec<Region> {
    struct ChildList {
        count: usize,
        hits: Vec<Region>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, state: LPARAM) -> i32 {
        let list = &mut *(state as *mut ChildList);
        list.count += 1;
        if list.count > 160 {
            return 0;
        }
        if IsWindowVisible(hwnd) != 0 && renderer(&window_class(hwnd)) {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r) != 0 {
                list.hits
                    .push(Region::new(Rect::from_win(r), Kind::Renderer));
            }
        }
        1
    }
    let mut list = ChildList {
        count: 0,
        hits: Vec::new(),
    };
    unsafe {
        EnumChildWindows(root, Some(visit), (&mut list as *mut ChildList) as LPARAM);
    }
    list.hits
}

fn native_children(root: HWND, outer: Rect, point: POINT, hits: &mut Vec<Region>) {
    let (mut parent, mut bounds) = (root, outer);
    for _ in 0..12 {
        let mut local = point;
        let mut r = RECT::default();
        unsafe {
            if ScreenToClient(parent, &mut local) == 0 {
                break;
            }
            let child =
                ChildWindowFromPointEx(parent, local, CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT);
            if child.is_null() || child == parent || GetWindowRect(child, &mut r) == 0 {
                break;
            }
            let part = bounds.intersection(Rect::from_win(r));
            if part.w < 6 || part.h < 6 || !part.contains(point) {
                break;
            }
            let class = window_class(child);
            let kind = if renderer(&class) {
                Kind::Renderer
            } else {
                snap::native_kind(
                    &class,
                    GetWindowLongW(child, GWL_STYLE) as u32 & (WS_VSCROLL | WS_HSCROLL) != 0,
                )
            };
            hits.push(Region::new(part, kind));
            if vertical_scroll(child) {
                hits.push(Region::new(part, Kind::Scrollable));
            }
            parent = child;
            bounds = part;
        }
    }
}

struct Focus {
    hwnd: HWND,
    outer: Rect,
    client: Rect,
    browser: bool,
    divider: Option<i32>,
    visual: snap::visual::Layout,
    scrollable: Vec<Region>,
    gutter: i32,
    native: Vec<Region>,
    accessible: Vec<Region>,
    probe: Option<Probe>,
    last_point: Option<(i32, i32)>,
}

impl Focus {
    fn new(hwnd: HWND, outer: Rect, v: View, frozen: &Surface) -> Self {
        let client = client_bounds(hwnd, outer);
        let browser = browser(hwnd);
        let point = (v.point.x, v.point.y);
        let probe = Probe::start(hwnd as usize, outer, point, browser);
        let mut native = if browser {
            render_targets(hwnd)
        } else {
            vec![]
        };
        window_chrome(hwnd, outer, client, &mut native);
        let visual = snap::visual::Layout::scan(client, v.dpi, |x, y| {
            frozen.pixel(x - v.screen.x, y - v.screen.y)
        });
        let divider = if browser
            && !native
                .iter()
                .any(|h| h.rect.y > client.y && h.rect.w > client.w / 2 && h.rect.h > client.h / 2)
        {
            snap::browser_divider(client, v.dpi, |x, y| {
                frozen.pixel(x - v.screen.x, y - v.screen.y)
            })
        } else {
            None
        };
        Self {
            hwnd,
            outer,
            client,
            browser,
            divider,
            visual,
            scrollable: Vec::new(),
            gutter: 0,
            native,
            accessible: vec![],
            last_point: probe.as_ref().map(|_| point),
            probe,
        }
    }

    fn poll(&mut self, point: (i32, i32), dpi: i32) -> bool {
        let mut changed = false;
        // Discard the old query on a deliberate move. A delayed answer from a
        // different pane must never change the outline under a stationary mouse.
        if self.last_point.is_some_and(|p| !snap::near(p, point, dpi)) {
            self.probe = None;
        }
        if let Some(probe) = &self.probe {
            let (result, finished) = probe.poll();
            if let Some(hits) = result {
                changed = self.accessible != hits;
                self.accessible = hits;
            }
            if finished {
                self.probe = None;
            }
        }
        // At most one asynchronous probe per timer interval. None of the COM
        // calls can hold up mouse movement, dragging, an immediate click or Esc.
        if self.probe.is_none() && self.last_point != Some(point) {
            self.probe = Probe::start(self.hwnd as usize, self.outer, point, self.browser);
            if self.probe.is_some() {
                self.last_point = Some(point);
            }
        }
        changed
    }

    fn choices(&mut self, v: View) -> Vec<Region> {
        let mut hits = self.native.clone();
        hits.extend_from_slice(&self.accessible);
        native_children(self.hwnd, self.outer, v.point, &mut hits);
        self.scrollable.clear();
        self.scrollable
            .extend(hits.iter().copied().filter(|h| h.kind == Kind::Scrollable));
        self.gutter = unsafe { GetSystemMetricsForDpi(SM_CXVSCROLL, v.dpi as u32) }.max(2);
        let point = (v.point.x, v.point.y);
        hits.extend(
            self.visual
                .at(point)
                .into_iter()
                .map(|r| Region::new(r, Kind::Visual)),
        );
        let context = snap::Context {
            window: self.outer,
            client: self.client,
            display: v.display,
            point: (v.point.x, v.point.y),
            browser: self.browser,
            dpi: v.dpi,
            scrollbar: self.gutter,
            divider: self.divider,
        };
        snap::choices(&context, &hits)
    }
}

#[derive(Default)]
pub(super) struct Hover {
    focus: Option<Focus>,
    items: Vec<Region>,
    chosen: Option<Region>,
    point: (i32, i32),
    chosen_at: (i32, i32),
    reverse_held: bool,
}

impl Hover {
    #[cfg(test)]
    pub(super) fn uia_hits(&self) -> &[Region] {
        self.focus.as_ref().map_or(&[], |f| f.accessible.as_slice())
    }
    pub fn poll(&mut self, v: View) -> bool {
        self.focus
            .as_mut()
            .is_some_and(|f| f.poll((v.point.x, v.point.y), v.dpi))
    }
    pub fn scroll_target(&self, selection: Rect) -> bool {
        self.focus
            .as_ref()
            .is_some_and(|f| snap::scroll_target(selection, &f.scrollable, f.gutter))
    }
    pub fn cycle(&mut self, reverse: bool) {
        if let Some(current) = self.chosen.or_else(|| self.items.first().copied()) {
            self.chosen = snap::cycle(&self.items, current.rect, reverse);
            self.chosen_at = self.point;
            self.reverse_held = reverse;
        }
    }
    pub fn select(
        &mut self,
        targets: &Targets,
        frozen: &Surface,
        v: View,
        shift: bool,
        control: bool,
    ) -> (Rect, &'static str) {
        self.point = (v.point.x, v.point.y);
        if self.chosen.is_some() && !snap::near(self.point, self.chosen_at, v.dpi) {
            self.chosen = None;
            self.reverse_held = false;
        }
        if !shift {
            self.reverse_held = false;
        }
        let Some((hwnd, outer)) = targets.window_at(v.point) else {
            *self = Self::default();
            return (v.display, "DISPLAY");
        };
        if self
            .focus
            .as_ref()
            .is_none_or(|f| f.hwnd != hwnd || f.outer != outer)
        {
            self.chosen = None;
            self.focus = Some(Focus::new(hwnd, outer, v, frozen));
        }
        self.items = self
            .focus
            .as_mut()
            .map(|f| f.choices(v))
            .unwrap_or_default();
        let forced = shift && !self.reverse_held;
        if control || forced || v.point.y < v.display.y + 3 {
            return targets.snap(v.point, v.display, forced, control);
        }
        self.chosen = self
            .chosen
            .filter(|selected| self.items.iter().any(|h| h.rect == selected.rect));
        self.chosen
            .or_else(|| self.items.first().copied())
            .map(|h| (h.rect, h.name()))
            .unwrap_or((outer, "WINDOW"))
    }
    pub fn position(&self, selected: Rect) -> Option<(usize, usize)> {
        if self.items.len() < 2 {
            return None;
        }
        self.items
            .iter()
            .position(|r| r.rect == selected)
            .map(|i| (i + 1, self.items.len()))
    }
}
