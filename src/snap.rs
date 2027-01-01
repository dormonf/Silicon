//! Platform-independent hit testing. Rectangles from Win32, UI Automation and
//! the frozen image all arrive in physical desktop pixels. Never scale them a
//! second time, even when a window straddles two different monitors.
use crate::capture::Rect;
#[cfg(test)]
mod cases;
pub(crate) mod visual;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Page,
    Title,
    Document,
    Renderer,
    Toolbar,
    Editor,
    Scroll,
    // An independent capability flag for a matching region. Never a Tab stop.
    Scrollable,
    Media,
    Panel,
    Control,
    Item,
    Visual,
    Client,
    Window,
    Display,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub rect: Rect,
    pub kind: Kind,
}

impl Region {
    pub fn new(rect: Rect, kind: Kind) -> Self {
        Self { rect, kind }
    }
    pub fn name(self) -> &'static str {
        match self.kind {
            Kind::Page | Kind::Renderer => "PAGE",
            Kind::Document => "DOCUMENT",
            Kind::Editor => "EDITOR",
            Kind::Scroll | Kind::Scrollable => "SCROLL",
            Kind::Title => "TITLE",
            Kind::Toolbar => "TOOLBAR",
            Kind::Media => "MEDIA",
            Kind::Panel => "PANEL",
            Kind::Control => "CONTROL",
            Kind::Item => "ITEM",
            Kind::Visual => "PANE",
            Kind::Client => "CLIENT",
            Kind::Window => "WINDOW",
            Kind::Display => "DISPLAY",
        }
    }
}

fn end_x(r: Rect) -> i32 {
    r.x.saturating_add(r.w)
}
fn end_y(r: Rect) -> i32 {
    r.y.saturating_add(r.h)
}
fn area(r: Rect) -> i64 {
    i64::from(r.w.max(0)) * i64::from(r.h.max(0))
}
pub(crate) fn contains(r: Rect, (x, y): (i32, i32)) -> bool {
    x >= r.x && x < end_x(r) && y >= r.y && y < end_y(r)
}
pub(crate) fn clip(r: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (r.x.max(b.x), r.y.max(b.y));
    let (w, h) = (
        end_x(r).min(end_x(b)).saturating_sub(x),
        end_y(r).min(end_y(b)).saturating_sub(y),
    );
    (w >= 5 && h >= 5).then_some(Rect { x, y, w, h })
}

// Class names are not app identities. In particular, Chromium's outer frame
// and renderer are also used inside native desktop applications.
pub(crate) fn browser_executable(path: &str) -> bool {
    matches!(
        path.rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "chrome.exe"
            | "chromium.exe"
            | "msedge.exe"
            | "brave.exe"
            | "vivaldi.exe"
            | "opera.exe"
            | "opera_gx.exe"
            | "firefox.exe"
            | "waterfox.exe"
            | "floorp.exe"
            | "librewolf.exe"
            | "zen.exe"
            | "arc.exe"
            | "iexplore.exe"
            | "thorium.exe"
            | "duckduckgo.exe"
            | "microsoftedge.exe"
    )
}

pub(crate) fn native_kind(class: &str, scroll: bool) -> Kind {
    let lower = class.to_ascii_lowercase();
    match lower.as_str() {
        "edit" | "scintilla" | "richedit" | "rlyedit" | "richeditd2dpt" | "combobox"
        | "comboboxex32" => Kind::Editor,
        s if s.starts_with("richedit") || s.starts_with("windowsforms10.edit.") => Kind::Editor,
        "toolbarwindow32" | "rebarwindow32" | "msctls_statusbar32" | "systabcontrol32"
        | "msctls_trackbar32" | "netuihwnd" => Kind::Toolbar,
        "systreeview32" | "syslistview32" | "sysheader32" | "listbox" | "combolbox"
        | "shelldll_defview" | "systreeview" | "datagridview" => Kind::Scroll,
        "button" | "syslink" | "msctls_updown32" => Kind::Control,
        "static" | "scrollbar" | "tooltips_class32" => Kind::Item,
        "_wwg" | "excel7" | "paneclassdc" | "avpageview" | "pdfviewwndclass"
        | "consolewindowclass" => Kind::Document,
        _ if scroll => Kind::Scroll,
        _ => Kind::Panel,
    }
}

// A document rectangle can describe the CSS client area. Expand only small
// gutters on its sides or bottom. A docked sidebar, DevTools panel or status
// bar wider than a system scrollbar stays outside the screenshot.
fn with_scrollbars(mut r: Rect, client: Rect, scrollbar: i32) -> Rect {
    let gutter = scrollbar.max(0);
    // Equal insets on both sides and the bottom are a frame around
    // the rendered page. Its scrollbar is already inside the document.
    let inset = r.x - client.x;
    if inset > 0 && inset == end_x(client) - end_x(r) && inset == end_y(client) - end_y(r) {
        return r;
    }
    if r.x - client.x <= gutter {
        r.w += r.x - client.x;
        r.x = client.x;
    }
    if end_x(client) - end_x(r) <= gutter {
        r.w = end_x(client) - r.x;
    }
    if end_y(client) - end_y(r) <= gutter {
        r.h = end_y(client) - r.y;
    }
    r
}

fn viewport(
    client: Rect,
    hits: &[Region],
    scrollbar: i32,
    divider: Option<i32>,
    point: (i32, i32),
) -> Option<Rect> {
    // Use measured content first. A large root document takes precedence over
    // iframes, article subregions and the site's own header or video player.
    let largest = |kind: Kind| {
        hits.iter()
            .filter(|h| h.kind == kind)
            .filter_map(|h| clip(h.rect, client))
            .filter(|&r| contains(with_scrollbars(r, client, scrollbar), point))
            .filter(|r| {
                i64::from(r.w) * 4 >= i64::from(client.w)
                    && i64::from(r.h) * 4 >= i64::from(client.h)
            })
            .max_by_key(|r| area(*r))
    };
    let document = largest(Kind::Document);
    let renderer = largest(Kind::Renderer).filter(|r| r.y > client.y);
    let chrome = hits
        .iter()
        .filter(|h| h.kind == Kind::Toolbar)
        .filter_map(|h| clip(h.rect, client))
        .filter(|r| {
            i64::from(r.w) * 3 >= i64::from(client.w) && end_y(*r) <= client.y + client.h / 2
        })
        .map(end_y)
        .max();
    let chosen = match (document, renderer) {
        // Some browser accessibility providers report the outer application
        // client as the document. A measured render host is more precise.
        (Some(d), Some(r)) if d.y == client.y && r.w >= d.w / 2 => r,
        (Some(d), _) => d,
        (None, Some(r)) => r,
        (None, None) => {
            // The pointer may be over the bookmarks bar, DevTools or a sidebar
            // beside an actual viewport. Never invent a second full-width page.
            if hits.iter().any(|h| {
                matches!(h.kind, Kind::Document | Kind::Renderer)
                    && clip(h.rect, client).is_some_and(|r| {
                        r.y > client.y && r.w >= client.w / 4 && r.h >= client.h / 4
                    })
            }) {
                return None;
            }
            let top = chrome.or(divider)?;
            if top <= client.y || top >= end_y(client) {
                return None;
            }
            Rect {
                x: client.x,
                y: top,
                w: client.w,
                h: end_y(client) - top,
            }
        }
    };
    let mut page = with_scrollbars(chosen, client, scrollbar);
    if page.y == client.y {
        if let Some(top) = chrome {
            page.h = end_y(page) - top;
            page.y = top;
        }
    }
    clip(page, client)
}

pub(crate) struct Context {
    pub window: Rect,
    pub client: Rect,
    pub display: Rect,
    pub point: (i32, i32),
    pub browser: bool,
    pub dpi: i32,
    pub scrollbar: i32,
    pub divider: Option<i32>,
}

pub(crate) fn choices(context: &Context, raw: &[Region]) -> Vec<Region> {
    let window = context.window;
    let client = clip(context.client, window).unwrap_or(window);
    let point = context.point;
    let mut result = Vec::with_capacity(12);
    let mut add = |r: Region| {
        if contains(r.rect, point) && !result.iter().any(|old: &Region| old.rect == r.rect) {
            result.push(r);
        }
    };
    // A native non-client caption or a custom UIA title bar selects its owner,
    // even when the title contains nested buttons or has a custom background.
    let title = point.1 < client.y
        || raw.iter().any(|hit| {
            hit.kind == Kind::Title
                && contains(hit.rect, point)
                && hit.rect.h <= (window.h / 3).max(40)
        });
    if title {
        add(Region::new(window, Kind::Window));
    }
    let page = if context.browser {
        viewport(client, raw, context.scrollbar, context.divider, point)
            .filter(|r| contains(*r, point))
    } else {
        None
    };
    if let Some(r) = page {
        add(Region::new(r, Kind::Page));
    }
    let mut nested = Vec::new();
    for hit in raw {
        if matches!(hit.kind, Kind::Title | Kind::Scrollable) {
            continue;
        }
        let Some(rect) = clip(hit.rect, client) else {
            continue;
        };
        if !contains(rect, point) || rect == window || rect == client {
            continue;
        }
        if let Some(p) = page {
            // A duplicate viewport that merely omits the scrollbar should not
            // consume another Tab stop. A truly nested document remains useful.
            if rect == p
                || (matches!(hit.kind, Kind::Document | Kind::Renderer)
                    && with_scrollbars(rect, client, context.scrollbar) == p)
            {
                continue;
            }
        }
        // A render host embedded in a mail client, IDE or side pane is still a
        // useful capture target. It is not necessarily the entire application.
        let kind = if hit.kind == Kind::Renderer && !context.browser {
            Kind::Document
        } else {
            hit.kind
        };
        nested.push(Region::new(rect, kind));
    }
    let dpi = context.dpi.clamp(72, 480);
    let px = |n: i32| (n * dpi + 48) / 96;
    let meaningful = |r: Rect| r.w >= px(68) && r.h >= px(44);
    let extended = |r: Rect| i128::from(area(r)) * 100 >= i128::from(area(client)) * 88;
    let in_group = nested
        .iter()
        .any(|r| matches!(r.kind, Kind::Toolbar | Kind::Scroll) && !extended(r.rect));
    // A details row can expose individual metadata columns as Edit controls
    // even without an inline edit in progress. Keep these as Tab stops. Do
    // not demote an ordinary search box or the editor of a split document.
    let rows: Vec<Rect> = nested
        .iter()
        .filter_map(|hit| {
            let row = hit.rect;
            (hit.kind == Kind::Item
                && row.h <= px(64)
                && nested.iter().any(|group| {
                    group.kind == Kind::Scroll
                        && meaningful(group.rect)
                        && group.rect.h >= row.h.saturating_mul(3)
                        && clip(row, group.rect) == Some(row)
                }))
            .then_some(row)
        })
        .collect();
    let rank = |r: &Region| {
        let rect = r.rect;
        let large = meaningful(rect);
        let tier = match r.kind {
            Kind::Editor | Kind::Control | Kind::Media
                if rows.iter().any(|&row| clip(rect, row) == Some(rect)) =>
            {
                6
            }
            Kind::Editor if rect.w >= px(56) && rect.h >= px(15) => 0,
            Kind::Media if large => 0,
            Kind::Toolbar if rect.w >= px(80) || rect.h >= px(80) => 1,
            Kind::Scroll | Kind::Document | Kind::Renderer if large && !extended(rect) => 1,
            Kind::Panel if large && !extended(rect) => 1,
            Kind::Control
                if !in_group && rect.w >= px(48) && rect.h >= px(18) && !extended(rect) =>
            {
                2
            }
            Kind::Visual if large => 3,
            Kind::Document | Kind::Renderer | Kind::Scroll if large => 4,
            Kind::Panel | Kind::Control if large => 5,
            // Text runs, glyphs and list rows remain reachable through Tab.
            // A 16px icon should not steal the preview of the surrounding pane.
            Kind::Control | Kind::Media | Kind::Editor => 6,
            _ => 7,
        };
        (tier, area(rect), r.kind == Kind::Panel)
    };
    nested.sort_by_key(rank);
    let leaf = nested.partition_point(|r| rank(r).0 < 6);
    for &region in &nested[..leaf] {
        add(region);
    }
    if client != window {
        add(Region::new(client, Kind::Client));
    }
    add(Region::new(window, Kind::Window));
    for &region in &nested[leaf..] {
        add(region);
    }
    add(Region::new(context.display, Kind::Display));
    result
}

// A marker only applies to its own bounds, with a small allowance for the
// scrollbar a browser's document rectangle may exclude. A scrollable child
// must not make its unrelated parent or sibling appear scrollable.
pub(crate) fn scroll_target(selection: Rect, raw: &[Region], gutter: i32) -> bool {
    let gap = gutter.clamp(0, 96) as u32;
    selection.w >= 32
        && selection.h >= 100
        && raw.iter().any(|h| {
            let r = h.rect;
            h.kind == Kind::Scrollable
                && r.y.abs_diff(selection.y) <= 2
                && r.x.abs_diff(selection.x) <= gap
                && end_x(r).abs_diff(end_x(selection)) <= gap
                && end_y(r).abs_diff(end_y(selection)) <= gap
                && r.w >= selection.w - gap as i32
                && r.h >= selection.h - gap as i32
        })
}

pub(crate) fn near(a: (i32, i32), b: (i32, i32), dpi: i32) -> bool {
    let jitter = ((dpi.clamp(72, 480) * 5 + 48) / 96) as u32;
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)) <= jitter
}

pub(crate) fn cycle(items: &[Region], current: Rect, reverse: bool) -> Option<Region> {
    if items.is_empty() {
        return None;
    }
    let index = items.iter().position(|h| h.rect == current).unwrap_or(0);
    let step = if reverse { items.len() - 1 } else { 1 };
    Some(items[(index + step) % items.len()])
}

// Conservative fallback when a browser does not publish its web document or
// a renderer HWND. Detect a thin, nearly full-width divider below at least two
// distinct rows of controls. Never imply that a browser toolbar has a fixed
// pixel height. Use the frozen shot, not a second copy of the live desktop.
pub(crate) fn browser_divider(
    client: Rect,
    dpi: i32,
    mut pixel: impl FnMut(i32, i32) -> [u8; 4],
) -> Option<i32> {
    if client.w < 120 || client.h < 100 {
        return None;
    }
    const N: usize = 72;
    let row = |y: i32, read: &mut dyn FnMut(i32, i32) -> [u8; 4]| -> [i32; N] {
        std::array::from_fn(|i| {
            let x = client.x + ((2 * i + 1) as i64 * i64::from(client.w) / (2 * N) as i64) as i32;
            let [b, g, r, _] = read(x, y);
            (i32::from(b) + i32::from(g) * 2 + i32::from(r)) / 4
        })
    };
    let mut above = row(client.y, &mut pixel);
    let mut line = row(client.y + 1, &mut pixel);
    let mut bands = 0;
    let reset = (dpi / 32).max(2);
    let mut quiet = reset;
    for y in (client.y + 1)..(client.y + client.h / 2) {
        let below = row(y + 1, &mut pixel);
        let detail = line.windows(2).filter(|p| (p[0] - p[1]).abs() > 24).count();
        if detail >= 6 {
            if quiet >= reset {
                bands += 1;
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
        if bands >= 2 {
            let ridge = (0..N)
                .filter(|&i| {
                    let a = line[i] - above[i];
                    let b = line[i] - below[i];
                    a.abs() >= 9 && b.abs() >= 9 && a.signum() == b.signum()
                })
                .count();
            if ridge * 10 >= N * 9 {
                return Some(y + 1);
            }
        }
        above = line;
        line = below;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    fn region(kind: Kind, rect: Rect) -> Region {
        Region::new(rect, kind)
    }
    fn browser() -> Context {
        Context {
            window: r(-2560, -180, 2560, 1440),
            client: r(-2560, -180, 2560, 1440),
            display: r(-2560, -180, 2560, 1440),
            point: (-1560, 470),
            browser: true,
            dpi: 144,
            scrollbar: 26,
            divider: None,
        }
    }
    #[test]
    fn distinguish_a_page_frame_from_a_scrollbar_on_either_side() {
        let mut c = browser();
        c.window = r(19, 12, 746, 473);
        c.client = r(20, 12, 744, 472);
        c.point = (392, 248);
        c.scrollbar = 17;
        c.dpi = 96;
        let inset = r(24, 92, 736, 388);
        for role in [Kind::Renderer, Kind::Document] {
            assert_eq!(
                choices(&c, &[region(role, inset)])[0],
                region(Kind::Page, inset)
            );
            for x in [20, 35] {
                let content = r(x, 92, 729, 392);
                assert_eq!(
                    choices(&c, &[region(role, content)])[0],
                    region(Kind::Page, r(20, 92, 744, 392))
                );
            }
        }
    }
    #[test]
    fn web_page_includes_header_player_and_scrollbar_but_no_browser_ui() {
        let c = browser();
        let document = r(-2560, 38, 2534, 1222);
        let page = r(-2560, 38, 2560, 1222);
        let video = r(-2160, 250, 1280, 720);
        let regions = choices(
            &c,
            &[
                region(Kind::Toolbar, r(-2560, -84, 2560, 122)),
                region(Kind::Document, document),
                region(Kind::Renderer, page),
                region(Kind::Panel, r(-2560, 38, 2534, 90)),
                region(Kind::Media, video),
            ],
        );
        assert_eq!(regions[0], region(Kind::Page, page));
        assert_eq!(
            cycle(&regions, page, false),
            Some(region(Kind::Media, video))
        );
        assert_eq!(cycle(&regions, video, true), Some(regions[0]));
        assert_eq!(regions.iter().filter(|h| h.rect == document).count(), 0);
    }
    #[test]
    fn nested_editor_and_scroll_are_distinct_and_unique() {
        let mut c = browser();
        let page = r(-2560, 10, 2560, 1250);
        let scroll = r(-1930, 200, 1100, 900);
        let editor = r(-1800, 400, 500, 90);
        let hits = [
            region(Kind::Document, page),
            region(Kind::Scroll, scroll),
            region(Kind::Panel, scroll),
            region(Kind::Editor, editor),
            region(Kind::Control, editor),
        ];
        let list = choices(&c, &hits);
        assert_eq!(
            list.iter().map(|h| h.kind).collect::<Vec<_>>(),
            [Kind::Page, Kind::Editor, Kind::Scroll, Kind::Window]
        );
        c.browser = false;
        assert_eq!(choices(&c, &hits)[0].rect, editor);
        c.point = (-100, -160);
        assert!(!choices(&c, &hits).iter().any(|r| r.kind == Kind::Page));
    }
    #[test]
    fn mixed_dpi_geometry_keeps_sidebar_and_docked_tools_out() {
        let mut c = browser();
        c.window = r(-400, -120, 2200, 1200);
        c.client = r(-394, -116, 2188, 1190);
        c.display = r(0, 0, 1920, 1080);
        c.point = (300, 600);
        for top in [6, 44, 127, 211] {
            let doc = r(-161, top, 1292, 930 - top);
            let list = choices(&c, &[region(Kind::Document, doc)]);
            assert_eq!(list[0].rect, doc);
            assert!(list.iter().all(|hit| contains(hit.rect, c.point)));
        }
    }
    #[test]
    fn measured_toolbar_and_native_viewport_take_priority_over_visual_hint() {
        let mut c = browser();
        c.divider = Some(140);
        let bar = region(Kind::Toolbar, r(-2560, -75, 2560, 124));
        assert_eq!(choices(&c, &[bar])[0].rect.y, 49);
        let renderer = region(Kind::Renderer, r(-2560, 77, 2560, 1183));
        assert_eq!(choices(&c, &[bar, renderer])[0].rect.y, 77);
        assert_eq!(choices(&c, &[])[0].rect.y, 140);
        c.divider = None;
        assert_eq!(choices(&c, &[])[0].kind, Kind::Window);
        assert!(cycle(&[], c.window, false).is_none());
    }
    #[test]
    fn variable_chrome_height_detected_from_synthetic_pixels() {
        let client = r(-1920, -150, 1920, 1080);
        for (height, dpi) in [(77, 96), (146, 144), (223, 192)] {
            let y0 = client.y + height;
            let found = browser_divider(client, dpi, |x, y| {
                let a = y - client.y;
                let text = (a > 8 && a < 19) || (a > height - 33 && a < height - 15);
                let l = if text && ((x + 1920) / 27) % 2 == 1 {
                    25
                } else if y == y0 - 1 {
                    135
                } else if y < y0 {
                    234
                } else {
                    255
                };
                [l, l, l, 255]
            });
            assert_eq!(found, Some(y0));
        }
        assert_eq!(browser_divider(client, 96, |_, _| [21, 21, 21, 255]), None);
    }
}
