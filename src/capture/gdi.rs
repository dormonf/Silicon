use super::*;
use std::slice;

pub(super) fn win_error(action: &str) -> String {
    format!("{}: {}", action, std::io::Error::last_os_error())
}

/// A top-down DIB and its owning memory DC. The bitmap remains selected for the
/// lifetime of the surface, and its pixels are read only after a GDI flush.
pub(super) struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    original: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

fn byte_count(w: i32, h: i32) -> Result<usize, String> {
    let len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4));
    len.filter(|n| w > 0 && h > 0 && *n <= isize::MAX as usize && *n <= u32::MAX as usize)
        .ok_or_else(|| "The selected dimensions are invalid or too large.".into())
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Result<Self, String> {
        let bytes = byte_count(w, h)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: bytes as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(win_error("Windows could not create a capture surface"));
            }
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                let error = win_error("Windows could not allocate the screenshot");
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return Err(error);
            }
            let original = SelectObject(dc, bitmap);
            if original.is_null() || original as isize == -1 {
                let error = win_error("Could not select the screenshot bitmap");
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                dc,
                bitmap,
                original,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }

    pub fn freeze(area: Rect) -> Result<Self, String> {
        let surface = Self::new(area.w, area.h)?;
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err(win_error("Cannot access the current desktop"));
            }
            let copied = BitBlt(
                surface.dc,
                0,
                0,
                area.w,
                area.h,
                screen,
                area.x,
                area.y,
                SRCCOPY | CAPTUREBLT,
            );
            let error = (copied == 0).then(|| win_error("Windows could not copy the desktop"));
            ReleaseDC(null_mut(), screen);
            if let Some(error) = error {
                return Err(error);
            }
            GdiFlush();
        }
        Ok(surface)
    }

    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return [0, 0, 0, 255];
        }
        let offset = (y as usize * self.w as usize + x as usize) * 4;
        // Read only from the original, already-flushed frozen desktop.
        unsafe { self.bits.add(offset).cast::<[u8; 4]>().read() }
    }

    pub fn frame(&mut self, source: Rect, area: Rect) -> Result<Frame, String> {
        if self.w != source.w || self.h != source.h || !source.covers(area) {
            return Err("The display layout changed. Select a region again.".into());
        }
        let source_len = byte_count(self.w, self.h)?;
        let bytes = unsafe {
            GdiFlush();
            slice::from_raw_parts(self.bits.cast_const(), source_len)
        };
        copy_frame(bytes, source, area)
    }
}

fn copy_frame(bytes: &[u8], source: Rect, area: Rect) -> Result<Frame, String> {
    if !source.covers(area) || bytes.len() != byte_count(source.w, source.h)? {
        return Err("The requested area does not fit the capture surface.".into());
    }
    let cut = area.local(source);
    let width = cut.w as usize * 4;
    let mut bgra = Vec::new();
    bgra.try_reserve_exact(byte_count(cut.w, cut.h)?)
        .map_err(|_| "Not enough memory for this screenshot.")?;
    for y in cut.y..cut.bottom() {
        let start = (y as usize * source.w as usize + cut.x as usize) * 4;
        bgra.extend_from_slice(&bytes[start..start + width]);
    }
    // GDI screen copies use BGRX. In particular, X is often zero. Do not
    // accidentally export a transparent screenshot to PNG or the clipboard.
    for alpha in bgra.iter_mut().skip(3).step_by(4) {
        *alpha = 255;
    }
    Ok(Frame { rect: area, bgra })
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.original);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub(super) struct Pointer {
    icon: HICON,
    x: i32,
    y: i32,
}

impl Pointer {
    pub fn snapshot() -> Option<Self> {
        let mut cursor = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
                return None;
            }
            let icon = CopyIcon(cursor.hCursor);
            if icon.is_null() {
                return None;
            }
            let mut info = ICONINFO::default();
            if GetIconInfo(icon, &mut info) == 0 {
                DestroyIcon(icon);
                return None;
            }
            if !info.hbmMask.is_null() {
                DeleteObject(info.hbmMask);
            }
            if !info.hbmColor.is_null() {
                DeleteObject(info.hbmColor);
            }
            Some(Self {
                icon,
                x: cursor.ptScreenPos.x - info.xHotspot as i32,
                y: cursor.ptScreenPos.y - info.yHotspot as i32,
            })
        }
    }

    pub fn draw(&self, dc: HDC, source: Rect) {
        unsafe {
            DrawIconEx(
                dc,
                self.x - source.x,
                self.y - source.y,
                self.icon,
                0,
                0,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_uses_physical_origin_and_opaque_alpha() {
        let source = Rect::new(-101, -80, 3, 2);
        let pixels: Vec<u8> = (0..24).collect();
        let cut = Rect::new(-100, -80, 2, 2);
        let frame = copy_frame(&pixels, source, cut).unwrap();
        assert_eq!(frame.rect, cut);
        assert_eq!(
            frame.bgra,
            [4, 5, 6, 255, 8, 9, 10, 255, 16, 17, 18, 255, 20, 21, 22, 255]
        );
        assert!(copy_frame(&pixels, source, cut.grow(1)).is_err());
        assert!(copy_frame(&pixels[..23], source, cut).is_err());
        assert!(byte_count(i32::MAX, 32).is_err());
    }
}
