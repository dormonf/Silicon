use std::{ptr, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_DIB, CF_UNICODETEXT},
    },
};

struct Block(HGLOBAL);
impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}
impl Block {
    fn new(bytes: &[u8]) -> Result<Self, String> {
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
            if block.0.is_null() {
                return Err("Out of clipboard memory".into());
            }
            let address = GlobalLock(block.0);
            if address.is_null() {
                return Err("Could not allocate a clipboard image".into());
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), address.cast(), bytes.len());
            GlobalUnlock(block.0);
            Ok(block)
        }
    }
    fn transfer(mut self, format: u32) -> Result<(), String> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err("Windows could not accept the clipboard data".into());
        }
        self.0 = ptr::null_mut();
        Ok(())
    }
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn acquire(owner: HWND) -> Result<Open, String> {
    for i in 0..12 {
        if unsafe { OpenClipboard(owner) } != 0 {
            let guard = Open;
            if unsafe { EmptyClipboard() } == 0 {
                return Err("Windows could not update the clipboard".into());
            }
            return Ok(guard);
        }
        thread::sleep(Duration::from_millis(4 + i * 3));
    }
    Err("Another app is holding the clipboard.".into())
}
pub fn copy(owner: HWND, dib: &[u8], png: Option<&[u8]>) -> Result<(), String> {
    let bitmap = Block::new(dib)?;
    let encoded = png.and_then(|bytes| Block::new(bytes).ok());
    let _open = acquire(owner)?;
    bitmap.transfer(CF_DIB as u32)?;
    if let Some(p) = encoded {
        let fmt = unsafe { RegisterClipboardFormatW(windows_sys::core::w!("PNG")) };
        if fmt != 0 {
            let _ = p.transfer(fmt);
        }
    }
    Ok(())
}
pub fn text(owner: HWND, value: &str) -> Result<(), String> {
    let bytes: Vec<u8> = value
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let block = Block::new(&bytes)?;
    let _open = acquire(owner)?;
    block.transfer(CF_UNICODETEXT as u32)
}
