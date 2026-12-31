use image::{DynamicImage, RgbaImage};
use std::path::PathBuf;
use windows::{
    core::{factory, Interface, HSTRING},
    ApplicationModel::DataTransfer::*,
    Foundation::TypedEventHandler,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::{IStorageItem, StorageFile, Streams::DataWriter},
    Win32::{
        Foundation::HWND,
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        UI::Shell::IDataTransferManagerInterop,
    },
};
use windows_collections::IIterable;
type Reading = (String, Vec<[u32; 4]>);
fn detect(im: &RgbaImage) -> windows::core::Result<Reading> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let side = OcrEngine::MaxImageDimension()?;
    let s = (side as f32 / im.width().max(im.height()) as f32).min(1.);
    let (w, h) = (
        ((im.width() as f32 * s) as u32).max(1),
        ((im.height() as f32 * s) as u32).max(1),
    );
    let image = if s < 1. {
        image::imageops::resize(im, w, h, image::imageops::FilterType::Triangle)
    } else {
        im.clone()
    };
    let mut pixels = image.into_raw();
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    let bytes = DataWriter::new()?;
    bytes.WriteBytes(&pixels)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(
        &bytes.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
    )?;
    let result = engine.RecognizeAsync(&bmp)?.get()?;
    let mut lines = Vec::new();
    let mut boxes = Vec::new();
    for line in result.Lines()? {
        let text = line.Text()?.to_string();
        let lower = text.to_lowercase();
        let sensitive = lower.contains('@')
            || text.chars().filter(|c| c.is_ascii_digit()).count() >= 7
            || [
                "password",
                "passcode",
                "secret",
                "authorization",
                "api key",
                "private key",
                "ssn",
                "access token",
            ]
            .iter()
            .any(|k| lower.contains(k));
        if sensitive {
            let (mut x, mut y, mut x2, mut y2) = (w as f32, h as f32, 0f32, 0f32);
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                x = x.min(r.X);
                y = y.min(r.Y);
                x2 = x2.max(r.X + r.Width);
                y2 = y2.max(r.Y + r.Height)
            }
            if x2 > x && y2 > y {
                let (x, y) = ((x / s) as u32, (y / s) as u32);
                let (x, y) = (x.saturating_sub(5), y.saturating_sub(5));
                boxes.push([
                    x,
                    y,
                    ((x2 / s).ceil() as u32 + 5).min(im.width()) - x,
                    ((y2 / s).ceil() as u32 + 5).min(im.height()) - y,
                ]);
            }
        }
        lines.push(text);
    }
    Ok((lines.join("\r\n"), boxes))
}
fn read(im: &RgbaImage) -> Result<Reading, String> {
    std::thread::scope(|scope| {
        scope
            .spawn(move || unsafe {
                RoInitialize(RO_INIT_MULTITHREADED).map_err(|e| e.to_string())?;
                let r = detect(im).map_err(|e| {
                    format!("Windows OCR is unavailable. Check the installed language pack. {e}")
                });
                RoUninitialize();
                r
            })
            .join()
            .unwrap_or_else(|_| Err("OCR stopped unexpectedly.".into()))
    })
}
pub fn ocr(im: &RgbaImage) -> Result<String, String> {
    let text = read(im)?.0;
    if text.trim().is_empty() {
        Err("No text found in this image.".into())
    } else {
        Ok(text)
    }
}
pub fn ocr_boxes(im: &RgbaImage) -> Result<Vec<[u32; 4]>, String> {
    Ok(read(im)?.1)
}
pub fn barcode(im: &RgbaImage) -> Result<String, String> {
    let gray = DynamicImage::ImageRgba8(im.clone()).into_luma8();
    rxing::helpers::detect_in_luma(gray.into_raw(), im.width(), im.height(), None)
        .map(|r| r.getText().to_owned())
        .map_err(|_| "No readable QR code or barcode was found.".into())
}
pub struct Share(DataTransferManager, i64);
impl Drop for Share {
    fn drop(&mut self) {
        let _ = self.0.RemoveDataRequested(self.1);
    }
}
pub fn share(
    hwnd: windows_sys::Win32::Foundation::HWND,
    paths: &[PathBuf],
) -> windows::core::Result<Share> {
    let hwnd = HWND(hwnd);
    let interop: IDataTransferManagerInterop = factory::<DataTransferManager, _>()?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    let mut files = Vec::new();
    for file in paths {
        let item = StorageFile::GetFileFromPathAsync(&HSTRING::from(file.as_os_str()))?.get()?;
        files.push(windows::core::AgileReference::new(&item)?);
    }
    let title = if files.len() == 1 {
        paths[0]
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    } else {
        format!("{} captures from Silicon", files.len())
    };
    let handler =
        TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let args = args.ok()?;
            let data = args.Request()?.Data()?;
            data.Properties()?.SetTitle(&HSTRING::from(&title))?;
            let items: IIterable<IStorageItem> = files
                .iter()
                .map(|f| f.resolve()?.cast::<IStorageItem>().map(Some))
                .collect::<windows::core::Result<Vec<_>>>()?
                .into();
            data.SetStorageItemsReadOnly(&items)
        });
    let token = manager.DataRequested(&handler)?;
    let session = Share(manager, token);
    unsafe {
        interop.ShowShareUIForWindow(hwnd)?;
    }
    Ok(session)
}
