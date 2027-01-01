use super::{
    gdi::{Pointer, Surface},
    *,
};
use windows_sys::core::w;

// Win32 COLORREF values are 0x00BBGGRR.
const ORANGE: u32 = 0x000D64FF;
const CHARCOAL: u32 = 0x00201B18;
const WHITE: u32 = 0x00FFFFFF;
const SECONDARY: u32 = 0x00615952;
const RULE: u32 = 0x00DEDAD6;
const KEY_BG: u32 = 0x00F7F4F2;

#[derive(Copy, Clone)]
pub(super) struct View {
    pub screen: Rect,
    pub display: Rect,
    pub selected: Rect,
    pub point: POINT,
    pub dpi: i32,
    pub zoom: i32,
    pub cursor: bool,
    pub color: bool,
    pub rgb: bool,
    pub help: bool,
    pub dragging: bool,
    pub scrollable: bool,
    pub mode: &'static str,
    pub position: Option<(usize, usize)>,
}

impl View {
    // Input is in physical screen coordinates. Convert once at paint time.
    // Keep the target on the pointer's monitor for a split-DPI window.
    pub(super) fn scroll_button(self) -> Option<Rect> {
        if !self.scrollable || self.color || self.dragging || self.selected.h < 100 {
            return None;
        }
        let pane = self.selected.intersection(self.display);
        let (size, gap) = (self.px(34), self.px(10));
        if pane.w < size + 3 * gap || pane.h < size + 3 * gap {
            return None;
        }
        Some(Rect::new(
            pane.right() - gap - size,
            pane.y + gap,
            size,
            size,
        ))
    }
    pub(super) fn scroll_hot(self) -> bool {
        self.scroll_button().is_some_and(|r| r.contains(self.point))
    }
    fn px(self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    fn local_point(self) -> POINT {
        POINT {
            x: self.point.x - self.screen.x,
            y: self.point.y - self.screen.y,
        }
    }
    fn box_at(self, anchor: Rect, x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::new(
            anchor.x + self.px(x),
            anchor.y + self.px(y),
            self.px(w),
            self.px(h),
        )
    }
}

pub(super) fn lens(v: View) -> Rect {
    let display = v.display.local(v.screen);
    let p = v.local_point();
    let (w, h, margin) = (v.px(216), v.px(166), v.px(23));
    let x = if p.x + margin + w < display.right() {
        p.x + margin
    } else {
        p.x - margin - w
    };
    let y = if p.y + margin + h < display.bottom() {
        p.y + margin
    } else {
        p.y - margin - h
    };
    let primary = Rect::new(
        x.min(display.right() - w - 2).max(display.x + 2),
        y.min(display.bottom() - h - 2).max(display.y + 2),
        w,
        h,
    );
    if let Some(button) = v.scroll_button() {
        let avoid = button.local(v.screen).grow(v.px(4));
        if primary.intersection(avoid).valid() {
            for (x, y) in [
                (p.x - margin - w, primary.y),
                (p.x + margin, primary.y),
                (primary.x, p.y - margin - h),
                (primary.x, p.y + margin),
                (primary.x, avoid.bottom()),
                (primary.x, avoid.y - h),
            ] {
                let other = Rect::new(x, y, w, h);
                if display.covers(other) && !other.contains(p) && !other.intersection(avoid).valid()
                {
                    return other;
                }
            }
        }
    }
    primary
}

pub(super) fn guide(v: View) -> Option<Rect> {
    if !v.help || v.dragging {
        return None;
    }
    let display = v.display.local(v.screen);
    let glass = lens(v);
    let p = v.local_point();
    let above = p.y.min(glass.y) - display.y;
    let below = display.bottom() - p.y.max(glass.bottom());
    if above.max(below) < v.px(72) || display.w < v.px(380) {
        return None;
    }
    let width = v
        .px(if v.color { 550 } else { 722 })
        .min(display.w - v.px(24));
    let height = v.px(44);
    let y = if above >= below {
        display.y + v.px(18)
    } else {
        display.bottom() - height - v.px(18)
    };
    let mut bar = Rect::new(display.x + (display.w - width) / 2, y, width, height);
    if let Some(button) = v.scroll_button() {
        let avoid = button.local(v.screen).grow(v.px(5));
        if bar.intersection(avoid).valid() {
            for top in [
                avoid.bottom(),
                avoid.y - height,
                display.bottom() - height - v.px(18),
                display.y + v.px(18),
            ] {
                bar.y = top;
                if display.covers(bar)
                    && !bar.intersection(avoid).valid()
                    && !bar.intersection(glass).valid()
                    && !bar.grow(v.px(5)).contains(p)
                {
                    return Some(bar);
                }
            }
            return None;
        }
    }
    Some(bar)
}

fn add_outside(out: &mut Vec<Rect>, rect: Rect, keep: Rect) {
    if !keep.valid() {
        out.push(rect);
        return;
    }
    // The common interior has exactly the same undimmed pixels in both views.
    // Four thin bands cover the changed shade, both strokes, and corner grips.
    out.extend([
        Rect::new(rect.x, rect.y, rect.w, keep.y - rect.y),
        Rect::new(rect.x, keep.bottom(), rect.w, rect.bottom() - keep.bottom()),
        Rect::new(rect.x, keep.y, keep.x - rect.x, keep.h),
        Rect::new(keep.right(), keep.y, rect.right() - keep.right(), keep.h),
    ]);
}

pub(super) fn changes(old: View, new: View) -> Vec<Rect> {
    let desktop = Rect::new(0, 0, new.screen.w, new.screen.h);
    if old.screen != new.screen
        || old.display != new.display
        || old.dpi != new.dpi
        || old.color != new.color
        || old.cursor != new.cursor
    {
        return vec![desktop];
    }
    let mut dirty = Vec::with_capacity(12);
    if !new.color && old.selected != new.selected {
        let prior = old.selected.local(old.screen);
        let next = new.selected.local(new.screen);
        let border = new.px(5) + 2;
        let keep = prior.intersection(next).grow(-border);
        add_outside(&mut dirty, prior.grow(border), keep);
        add_outside(&mut dirty, next.grow(border), keep);
    }
    dirty.extend([lens(old).grow(2), lens(new).grow(2)]);
    if old.scroll_button() != new.scroll_button() || old.scroll_hot() != new.scroll_hot() {
        for button in [old.scroll_button(), new.scroll_button()]
            .into_iter()
            .flatten()
        {
            dirty.push(button.local(new.screen).grow(2));
        }
    }
    let (before, after) = (guide(old), guide(new));
    if before != after {
        dirty.extend(before);
        dirty.extend(after);
    }
    for r in &mut dirty {
        *r = r.intersection(desktop);
    }
    dirty.retain(|r| r.valid());
    dirty
}

// RGNDATA is a header followed by a variable number of RECTs. A small bounded
// buffer handles normal drags. Complex external invalidation can safely fall
// back to PAINTSTRUCT's bounding rectangle.
#[repr(C)]
struct UpdateRegion {
    header: RGNDATAHEADER,
    rects: [RECT; 64],
}
impl UpdateRegion {
    unsafe fn read(&mut self, hwnd: HWND) -> &[RECT] {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_null() {
            return &[];
        }
        let parts = if GetUpdateRgn(hwnd, region, 0) == COMPLEXREGION {
            self.parts(region)
        } else {
            &[]
        };
        DeleteObject(region);
        parts
    }
    unsafe fn parts(&mut self, region: HRGN) -> &[RECT] {
        let ok = GetRegionData(region, size_of::<Self>() as u32, (self as *mut Self).cast()) != 0;
        let count = self.header.nCount as usize;
        if ok && count <= self.rects.len() {
            &self.rects[..count]
        } else {
            &[]
        }
    }
}

struct Font(HFONT);
impl Font {
    fn new(dpi: i32, size: i32, weight: i32, mono: bool) -> Self {
        unsafe {
            Self(CreateFontW(
                -((dpi * size + 48) / 96),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                if mono { w!("Consolas") } else { w!("Segoe UI") },
            ))
        }
    }
}
impl Drop for Font {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

struct Fonts {
    dpi: i32,
    body: Font,
    strong: Font,
    numeric: Font,
}
impl Fonts {
    fn new(dpi: i32) -> Self {
        Self {
            dpi,
            body: Font::new(dpi, 13, 400, false),
            strong: Font::new(dpi, 13, 650, false),
            numeric: Font::new(dpi, 15, 700, true),
        }
    }
}

unsafe fn fill(dc: HDC, r: Rect, color: u32) {
    if !r.valid() {
        return;
    }
    SetDCBrushColor(dc, color);
    FillRect(dc, &r.native(), GetStockObject(DC_BRUSH));
}

unsafe fn edge(dc: HDC, r: Rect, n: i32, color: u32) {
    if !r.valid() {
        return;
    }
    let n = n.min(r.w).min(r.h).max(1);
    fill(dc, Rect::new(r.x, r.y, r.w, n), color);
    fill(dc, Rect::new(r.x, r.bottom() - n, r.w, n), color);
    fill(dc, Rect::new(r.x, r.y, n, r.h), color);
    fill(dc, Rect::new(r.right() - n, r.y, n, r.h), color);
}

unsafe fn text(dc: HDC, r: Rect, content: &str, font: &Font, color: u32) {
    aligned_text(dc, r, content, font, color, DT_LEFT);
}
unsafe fn aligned_text(dc: HDC, r: Rect, content: &str, font: &Font, color: u32, align: u32) {
    let wide: Vec<u16> = content.encode_utf16().collect();
    let old = SelectObject(dc, font.0);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let mut box_ = r.native();
    DrawTextW(
        dc,
        wide.as_ptr(),
        wide.len() as i32,
        &mut box_,
        align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    if !old.is_null() {
        SelectObject(dc, old);
    }
}

unsafe fn slashes(dc: HDC, r: Rect, v: View) {
    let pen = CreatePen(PS_SOLID, v.px(3), ORANGE);
    if pen.is_null() {
        return;
    }
    let old = SelectObject(dc, pen);
    for i in 0..3 {
        let x = r.x + v.px(i * 6);
        MoveToEx(dc, x, r.bottom(), null_mut());
        LineTo(dc, x + v.px(7), r.y);
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}

// Flat, clipped corners match the tray icon. Paint exclusively into the
// scratch DC, never the frozen image used for the captured pixels.
unsafe fn scroll_badge(dc: HDC, v: View, r: Rect) {
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
    let shape = |points: &[(i32, i32)], color: u32| {
        let coords: Vec<POINT> = points
            .iter()
            .map(|&(x, y)| POINT {
                x: r.x + v.px(x),
                y: r.y + v.px(y),
            })
            .collect();
        SetDCBrushColor(dc, color);
        Polygon(dc, coords.as_ptr(), coords.len() as i32);
    };
    let hot = v.scroll_hot();
    shape(
        &[(0, 5), (5, 0), (34, 0), (34, 29), (29, 34), (0, 34)],
        CHARCOAL,
    );
    shape(
        &[(2, 6), (6, 2), (32, 2), (32, 28), (28, 32), (2, 32)],
        if hot { WHITE } else { ORANGE },
    );
    shape(
        &[
            (15, 7),
            (19, 7),
            (19, 17),
            (24, 12),
            (27, 15),
            (17, 25),
            (7, 15),
            (10, 12),
            (15, 17),
        ],
        CHARCOAL,
    );
    fill(
        dc,
        v.box_at(r, 10, 26, 14, 2),
        if hot { ORANGE } else { CHARCOAL },
    );
    SelectObject(dc, brush);
    SelectObject(dc, pen);
}

pub(super) struct Canvas {
    pub frozen: Surface,
    scratch: Surface,
    tint: Surface,
    fonts: Fonts,
}

impl Canvas {
    pub fn new(screen: Rect) -> Result<Self, String> {
        let frozen = Surface::freeze(screen)?;
        let scratch = Surface::new(screen.w, screen.h)?;
        let tint = Surface::new(1, 1)?;
        unsafe {
            fill(tint.dc, Rect::new(0, 0, 1, 1), CHARCOAL);
        }
        Ok(Self {
            frozen,
            scratch,
            tint,
            fonts: Fonts::new(96),
        })
    }

    pub unsafe fn paint(&mut self, hwnd: HWND, v: View, pointer: Option<&Pointer>) {
        // Query before BeginPaint validates the update region. Drawing only
        // rcPaint would fill the entire bounding box of a hollow selection.
        let mut update = UpdateRegion {
            header: RGNDATAHEADER::default(),
            rects: [RECT::default(); 64],
        };
        let pieces = update.read(hwnd);
        let mut ps = PAINTSTRUCT::default();
        let destination = BeginPaint(hwnd, &mut ps);
        let parts = if pieces.is_empty() {
            std::slice::from_ref(&ps.rcPaint)
        } else {
            pieces
        };
        for &part in parts {
            let dirty = Rect::from_win(part).intersection(Rect::new(0, 0, v.screen.w, v.screen.h));
            if !dirty.valid() || destination.is_null() {
                continue;
            }
            self.composite(dirty, v, pointer);
            BitBlt(
                destination,
                dirty.x,
                dirty.y,
                dirty.w,
                dirty.h,
                self.scratch.dc,
                dirty.x,
                dirty.y,
                SRCCOPY,
            );
        }
        EndPaint(hwnd, &ps);
    }

    unsafe fn composite(&mut self, dirty: Rect, v: View, pointer: Option<&Pointer>) {
        if self.fonts.dpi != v.dpi {
            self.fonts = Fonts::new(v.dpi);
        }
        let dc = self.scratch.dc;
        let saved = SaveDC(dc);
        IntersectClipRect(dc, dirty.x, dirty.y, dirty.right(), dirty.bottom());
        BitBlt(
            dc,
            dirty.x,
            dirty.y,
            dirty.w,
            dirty.h,
            self.frozen.dc,
            dirty.x,
            dirty.y,
            SRCCOPY,
        );
        if !v.color {
            let inside = v.selected.local(v.screen);
            let clip = SaveDC(dc);
            ExcludeClipRect(dc, inside.x, inside.y, inside.right(), inside.bottom());
            GdiAlphaBlend(
                dc,
                dirty.x,
                dirty.y,
                dirty.w,
                dirty.h,
                self.tint.dc,
                0,
                0,
                1,
                1,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 106,
                    AlphaFormat: 0,
                },
            );
            RestoreDC(dc, clip);
            if v.cursor {
                if let Some(icon) = pointer {
                    icon.draw(dc, v.screen);
                }
            }
            edge(dc, inside.grow(v.px(2)), v.px(3), CHARCOAL);
            edge(dc, inside.grow(v.px(1)), v.px(2), ORANGE);
            if inside.w > v.px(30) && inside.h > v.px(30) {
                for x in [inside.x, inside.right() - 1] {
                    for y in [inside.y, inside.bottom() - 1] {
                        let corner = Rect::new(x - v.px(3), y - v.px(3), v.px(7), v.px(7));
                        fill(dc, corner, WHITE);
                        edge(dc, corner, v.px(1), CHARCOAL);
                    }
                }
            }
        }
        if lens(v).intersection(dirty).valid() {
            self.paint_lens(dc, v);
        }
        if let Some(r) = guide(v).filter(|r| r.intersection(dirty).valid()) {
            self.paint_guide(dc, v, r);
        }
        if let Some(button) = v.scroll_button() {
            let local = button.local(v.screen);
            if local.intersection(dirty).valid() {
                scroll_badge(dc, v, local);
            }
        }
        RestoreDC(dc, saved);
    }

    unsafe fn paint_guide(&self, dc: HDC, v: View, r: Rect) {
        fill(dc, r, WHITE);
        edge(dc, r, 1, CHARCOAL);
        slashes(dc, v.box_at(r, 15, 14, 20, 16), v);
        let intro = if v.color {
            "Pick a color"
        } else {
            "Click or drag"
        };
        let divider = 142;
        text(
            dc,
            v.box_at(r, 48, 0, divider - 54, 44),
            intro,
            &self.fonts.strong,
            CHARCOAL,
        );
        fill(dc, v.box_at(r, divider, 12, 1, 20), RULE);
        // Specify the key width and label width separately. Keep complete
        // shortcut pairs on smaller displays and never truncate Escape.
        let shortcuts: &[(&str, i32, &str, i32)] = if v.color && r.w < v.px(542) {
            &[("Enter", 44, "Select", 39), ("Esc", 32, "Cancel", 44)]
        } else if v.color {
            &[
                ("Arrows", 55, "Nudge", 42),
                ("Wheel", 49, "Zoom", 37),
                ("H", 22, "Format", 45),
                ("Esc", 32, "Cancel", 44),
            ]
        } else if r.w < v.px(540) {
            &[("Tab", 32, "Region", 45), ("Esc", 32, "Cancel", 44)]
        } else if r.w < v.px(710) {
            &[
                ("Tab", 32, "Region", 45),
                ("Shift", 39, "Window", 52),
                ("Ctrl", 34, "Display", 45),
                ("Esc", 32, "Cancel", 44),
            ]
        } else {
            &[
                ("Tab", 32, "Region", 45),
                ("Shift", 39, "Window", 52),
                ("Ctrl", 34, "Display", 45),
                (
                    "M",
                    23,
                    if v.cursor { "Cursor on" } else { "Cursor off" },
                    63,
                ),
                ("H", 22, "Hide", 30),
                ("Esc", 32, "Cancel", 44),
            ]
        };
        let mut x = divider + 12;
        for &(key, kw, label, lw) in shortcuts {
            let cap = v.box_at(r, x, 10, kw, 24);
            fill(dc, cap, KEY_BG);
            edge(dc, cap, v.px(1), RULE);
            aligned_text(dc, cap, key, &self.fonts.strong, CHARCOAL, DT_CENTER);
            text(
                dc,
                v.box_at(r, x + kw + 5, 0, lw + 3, 44),
                label,
                &self.fonts.body,
                SECONDARY,
            );
            x += kw + lw + 15;
        }
    }

    unsafe fn paint_lens(&self, dc: HDC, v: View) {
        let r = lens(v);
        let p = v.local_point();
        fill(dc, r, WHITE);
        edge(dc, r, 1, CHARCOAL);
        let inner = v.box_at(r, 8, 8, 200, 96);
        let zoom = v.px(v.zoom).max(3);
        let (cx, cy) = (inner.x + inner.w / 2, inner.y + inner.h / 2);
        let (rx, ry) = (inner.w / (2 * zoom) + 2, inner.h / (2 * zoom) + 2);
        let src = Rect::new(p.x - rx, p.y - ry, rx * 2 + 1, ry * 2 + 1)
            .intersection(Rect::new(0, 0, v.screen.w, v.screen.h));
        let clip = SaveDC(dc);
        IntersectClipRect(dc, inner.x, inner.y, inner.right(), inner.bottom());
        fill(dc, inner, CHARCOAL);
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchBlt(
            dc,
            cx - zoom / 2 + (src.x - p.x) * zoom,
            cy - zoom / 2 + (src.y - p.y) * zoom,
            src.w * zoom,
            src.h * zoom,
            self.frozen.dc,
            src.x,
            src.y,
            src.w,
            src.h,
            SRCCOPY,
        );
        let target = Rect::new(cx - zoom / 2, cy - zoom / 2, zoom, zoom);
        edge(dc, target.grow(2), 1, CHARCOAL);
        edge(dc, target.grow(1), 1, WHITE);
        edge(dc, target, 1, ORANGE);
        RestoreDC(dc, clip);
        edge(dc, inner, 1, RULE);
        if v.color {
            let pixel = self.frozen.pixel(p.x, p.y);
            let swatch = v.box_at(r, 10, 113, 18, 18);
            fill(
                dc,
                swatch,
                u32::from_le_bytes([pixel[2], pixel[1], pixel[0], 0]),
            );
            edge(dc, swatch, 1, CHARCOAL);
            text(
                dc,
                v.box_at(r, 36, 109, 173, 26),
                &color_text(pixel, v.rgb),
                &self.fonts.numeric,
                CHARCOAL,
            );
            let hint = if v.rgb {
                "H   Switch to HEX"
            } else {
                "H   Switch to RGB"
            };
            text(
                dc,
                v.box_at(r, 10, 135, 185, 23),
                hint,
                &self.fonts.body,
                SECONDARY,
            );
        } else {
            text(
                dc,
                v.box_at(r, 10, 108, 197, 27),
                &format!("{} × {} px", v.selected.w, v.selected.h),
                &self.fonts.numeric,
                CHARCOAL,
            );
            let description = if v.scroll_hot() {
                "Capture scrolling area".to_string()
            } else if let Some((index, count)) = v.position {
                format!("{}    {index} of {count}", v.mode)
            } else {
                v.mode.to_string()
            };
            text(
                dc,
                v.box_at(r, 10, 135, 154, 23),
                &description,
                &self.fonts.body,
                SECONDARY,
            );
        }
        let scale = v.box_at(r, 170, 135, 38, 23);
        fill(dc, scale, KEY_BG);
        aligned_text(
            dc,
            scale,
            &format!("{}×", v.zoom),
            &self.fonts.strong,
            CHARCOAL,
            DT_CENTER,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only render synthetic memory surfaces. Never freeze the desktop here.
    #[test]
    fn review_overlay_at_two_display_scales() {
        for dpi in [96, 144] {
            let u = |x: i32| x * dpi / 96;
            let screen = Rect::new(0, 0, u(900), u(490));
            let mut canvas = Canvas {
                frozen: Surface::new(screen.w, screen.h).unwrap(),
                scratch: Surface::new(screen.w, screen.h).unwrap(),
                tint: Surface::new(1, 1).unwrap(),
                fonts: Fonts::new(dpi),
            };
            let v = View {
                screen,
                display: screen,
                selected: Rect::new(u(172), u(89), u(530), u(315)),
                point: POINT {
                    x: u(615),
                    y: u(220),
                },
                dpi,
                zoom: 9,
                cursor: false,
                color: false,
                rgb: false,
                help: true,
                dragging: false,
                scrollable: true,
                mode: "PANE",
                position: Some((2, 4)),
            };
            unsafe {
                let dc = canvas.frozen.dc;
                fill(canvas.tint.dc, Rect::new(0, 0, 1, 1), CHARCOAL);
                fill(dc, screen, KEY_BG);
                fill(dc, v.selected, WHITE);
                let bx = |x, y, w, h| v.box_at(v.selected, x, y, w, h);
                let title = Font::new(dpi, 22, 650, false);
                text(dc, bx(28, 20, 300, 36), "Weekly activity", &title, CHARCOAL);
                text(
                    dc,
                    bx(28, 58, 400, 24),
                    "Screen captures    /    Last 14 days",
                    &canvas.fonts.body,
                    SECONDARY,
                );
                for i in 0..5 {
                    fill(dc, bx(28, 103 + i * 44, 473, 1), RULE);
                }
                for i in 0..14 {
                    let height = 38 + (57 * i + 32) % 128;
                    fill(
                        dc,
                        bx(34 + 33 * i, 279 - height, 22, height),
                        if i == 12 { 0x00905A22 } else { 0x00DCAB7A },
                    );
                }
                GdiFlush();
                let frozen = canvas.frozen.frame(screen, screen).unwrap().bgra;
                canvas.composite(screen, v, None);
                GdiFlush();
                assert!(canvas.frozen.frame(screen, screen).unwrap().bgra == frozen);
                let frame = canvas.scratch.frame(screen, screen).unwrap();
                assert!(frame.bgra != frozen);
                if std::env::var("SILICON_REVIEW_OVERLAY").as_deref() == Ok("1")
                    && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
                {
                    std::fs::create_dir_all("build/ui-review").unwrap();
                    std::fs::write(
                        format!("build/ui-review/Selection-{}.png", dpi * 100 / 96),
                        crate::output::encode(&frame, "png").unwrap(),
                    )
                    .unwrap();
                }
            }
        }
    }

    #[test]
    fn annotations_and_dimming_never_touch_frozen_pixels() {
        // Pure memory DCs and deterministic pixels. No HWND, screen read,
        // input listener or write to the user's clipboard.
        let screen = Rect::new(-800, -60, 800, 460);
        let area = Rect::new(0, 0, screen.w, screen.h);
        let mut canvas = Canvas {
            frozen: Surface::new(screen.w, screen.h).unwrap(),
            scratch: Surface::new(screen.w, screen.h).unwrap(),
            tint: Surface::new(1, 1).unwrap(),
            fonts: Fonts::new(96),
        };
        let v = View {
            screen,
            display: screen,
            selected: Rect::new(-700, 40, 300, 230),
            point: POINT { x: -420, y: 210 },
            dpi: 96,
            zoom: 9,
            cursor: false,
            color: false,
            rgb: false,
            help: true,
            dragging: false,
            scrollable: true,
            mode: "SCROLL",
            position: None,
        };
        unsafe {
            fill(canvas.frozen.dc, area, WHITE);
            fill(canvas.tint.dc, Rect::new(0, 0, 1, 1), CHARCOAL);
            GdiFlush();
            canvas.composite(area, v, None);
            GdiFlush();
        }
        assert_eq!(&canvas.scratch.pixel(175, 160)[..3], &[255, 255, 255]);
        assert_eq!(&canvas.scratch.pixel(100, 160)[..3], &[13, 100, 255]);
        assert!(canvas.scratch.pixel(5, 155)[0] < 200);
        assert_eq!(&canvas.frozen.pixel(100, 160)[..3], &[255, 255, 255]);
        let button = v.scroll_button().unwrap().local(screen);
        assert_eq!(
            &canvas.scratch.pixel(button.x + 8, button.y + 8)[..3],
            &[13, 100, 255]
        );
        assert_eq!(
            &canvas.frozen.pixel(button.x + 8, button.y + 8)[..3],
            &[255, 255, 255]
        );
        let frame = canvas.frozen.frame(screen, v.selected).unwrap();
        assert!(frame.bgra.iter().all(|b| *b == 255));

        // Exercise actual GDI region coalescing on a memory surface, including
        // crossing the anchor, changing guide placement and a small drag.
        let mut before = v;
        let anchor = POINT { x: -700, y: 40 };
        for (x, y, dragging) in [
            (-396, 280, true),
            (-389, 288, true),
            (-220, 355, true),
            (-790, 2, true),
            (-320, 255, false),
            (-31, -42, false),
        ] {
            let next = View {
                point: POINT { x, y },
                dragging,
                selected: Rect::drag(anchor, POINT { x, y }),
                mode: "REGION",
                ..v
            };
            unsafe {
                let region = CreateRectRgn(0, 0, 0, 0);
                for part in changes(before, next) {
                    let piece = CreateRectRgnIndirect(&part.native());
                    CombineRgn(region, region, piece, RGN_OR);
                    DeleteObject(piece);
                }
                let mut update = UpdateRegion {
                    header: RGNDATAHEADER::default(),
                    rects: [RECT::default(); 64],
                };
                let slices = update.parts(region);
                DeleteObject(region);
                assert!(!slices.is_empty());
                for &piece in slices {
                    canvas.composite(Rect::from_win(piece), next, None);
                }
                let partial = canvas.scratch.frame(screen, screen).unwrap();
                canvas.composite(area, next, None);
                let complete = canvas.scratch.frame(screen, screen).unwrap();
                assert!(
                    partial.bgra == complete.bgra,
                    "Incremental rendering differed at ({x}, {y})"
                );
            }
            before = next;
        }
    }

    #[test]
    fn dragging_preserves_interior_and_limits_redraw() {
        let screen = Rect::new(-2560, 0, 6400, 2160);
        let old = View {
            screen,
            display: Rect::new(0, 0, 3840, 2160),
            selected: Rect::new(-500, 100, 3500, 1760),
            point: POINT { x: 2999, y: 1859 },
            dpi: 144,
            zoom: 9,
            cursor: false,
            color: false,
            rgb: false,
            dragging: true,
            scrollable: false,
            help: true,
            mode: "REGION",
            position: None,
        };
        let new = View {
            selected: Rect::new(-500, 100, 3502, 1762),
            point: POINT { x: 3001, y: 1861 },
            ..old
        };
        let strips = changes(old, new);
        assert!(!strips.iter().any(|r| r.contains(POINT { x: 3400, y: 600 })));
        let pixels: i32 = strips.iter().map(|r| r.w * r.h).sum();
        assert!(pixels < screen.w * screen.h / 12);
        let cross = View {
            display: Rect::new(-2560, 0, 2560, 1440),
            dpi: 96,
            ..new
        };
        assert_eq!(changes(new, cross), [Rect::new(0, 0, 6400, 2160)]);
    }

    #[test]
    fn guide_and_magnifier_stay_on_one_display_without_overlap() {
        let screen = Rect::new(-2560, -180, 4480, 1620);
        for display in [
            Rect::new(-2560, -180, 2560, 1440),
            Rect::new(0, 0, 1920, 1080),
        ] {
            let local = display.local(screen);
            for dpi in [96, 120, 144, 192, 240] {
                for (x, y) in [(1, 1), (92, 30), (50, 50), (10, 90), (99, 99)] {
                    let point = POINT {
                        x: display.x + display.w * x / 100,
                        y: display.y + display.h * y / 100,
                    };
                    let v = View {
                        screen,
                        display,
                        selected: display,
                        point,
                        dpi,
                        zoom: 9,
                        cursor: false,
                        color: false,
                        rgb: false,
                        help: true,
                        dragging: false,
                        scrollable: true,
                        mode: "DISPLAY",
                        position: None,
                    };
                    let glass = lens(v);
                    assert!(local.covers(glass));
                    assert!(!glass.contains(v.local_point()));
                    let button = v.scroll_button().unwrap();
                    assert!(display.covers(button));
                    let badge = button.local(screen);
                    assert!(!glass.intersection(badge).valid());
                    let hot = View {
                        point: POINT {
                            x: button.x + 2,
                            y: button.y + 2,
                        },
                        ..v
                    };
                    assert!(hot.scroll_hot());
                    assert!(!lens(hot).intersection(badge).valid());
                    let drag = View {
                        dragging: true,
                        ..hot
                    };
                    assert!(drag.scroll_button().is_none());
                    assert!(changes(hot, drag).iter().any(|part| part.covers(badge)));
                    assert!(View { color: true, ..v }.scroll_button().is_none());
                    if let Some(help) = guide(v) {
                        assert!(local.covers(help));
                        assert!(!glass.intersection(help).valid());
                        assert!(!badge.intersection(help).valid());
                    }
                }
            }
        }
    }
}
