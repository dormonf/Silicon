//! Native image editor. Only flattened pixels leave the private project store.
mod canvas;
mod controls;
mod dialogs;
mod document;
mod render;

use ab_glyph::FontArc;
use document::*;
use eframe::egui::{self, Color32, Pos2, TextureHandle, Vec2};
use image::{imageops, ImageFormat, RgbaImage};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Duration,
};

const INK: Color32 = Color32::from_rgb(24, 27, 32);
const ORANGE: Color32 = Color32::from_rgb(255, 100, 13);
const RULE: Color32 = Color32::from_rgb(218, 222, 227);
const MUTED: Color32 = Color32::from_rgb(80, 91, 105);
const WHITE: Color32 = Color32::WHITE;
type ResultOf<T> = Result<T, String>;

/// Called after the workspace moves a file. File metadata survives a rename,
/// so the old ownership record can be verified against the new file first.
pub fn renamed(old: &Path, new: &Path) -> Result<(), String> {
    let dir = super::data_dir();
    let old_project = project_path(&dir, old);
    let new_project = project_path(&dir, new);
    if old_project == new_project {
        return Ok(());
    }
    let owned_before = document::has_stamp(&dir, old, new);
    for ext in ["json", "still"] {
        let from = old_project.with_extension(ext);
        let to = new_project.with_extension(ext);
        if from.is_file() {
            if to.exists() {
                let archive = to.with_extension(format!(
                    "{}.{}.bak",
                    ext,
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                ));
                fs::rename(&to, archive).map_err(|e| e.to_string())?;
            }
            fs::rename(from, to).map_err(|e| e.to_string())?;
        }
    }
    if owned_before {
        #[cfg(windows)]
        crate::output::mark_owned(&dir, new)?;
        let prior = dir
            .join("Owned")
            .join(crate::output::marker_name(&old.to_string_lossy()));
        if prior.is_file() {
            fs::remove_file(prior).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

enum Gesture {
    Pan {
        anchor: Pos2,
        offset: Vec2,
    },
    Draw(Mark),
    Adjust {
        index: usize,
        anchor: Pt,
        handle: u8,
        mark: Mark,
    },
}
enum Dialog {
    Text {
        index: Option<usize>,
        mark: Mark,
    },
    Resize {
        w: u32,
        h: u32,
        lock: bool,
    },
    Frame {
        photo: Arc<RgbaImage>,
        values: render::Frame,
        last: Option<render::Frame>,
        preview: Option<TextureHandle>,
    },
    Masks(Vec<Mark>),
    Extract(String),
    Close,
}
struct Scan {
    revision: u64,
    rx: mpsc::Receiver<ResultOf<Vec<[u32; 4]>>>,
}
pub struct Editor {
    path: PathBuf,
    digest: String,
    can_replace: bool,
    doc: Document,
    font: FontArc,
    undo: Vec<Document>,
    redo: Vec<Document>,
    sequence: u64,
    saved: u64,
    tool: Tool,
    selected: Option<usize>,
    ink: [u8; 3],
    weight: i32,
    size: i32,
    gesture: Option<Gesture>,
    texture: Option<TextureHandle>,
    scale: f32,
    fit: bool,
    pan: Vec2,
    sidebar: bool,
    compact_layers: bool,
    dialog: Option<Dialog>,
    scan: Option<Scan>,
    status: String,
    error: bool,
    close: bool,
}

impl Editor {
    pub fn open(path: &Path) -> ResultOf<Self> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let digest = fingerprint(&path)?;
        let dir = super::data_dir();
        let project = project_path(&dir, &path);
        let mut can_replace = owned(&dir, &path);
        let mut status = "Drag to draw. V selects a layer. Hold Space to pan.".to_string();
        let doc = match reopen(&project, &digest) {
            Ok(Some(d)) => d,
            Ok(None) => Document::new(load_image(&path)?),
            Err(e) => {
                can_replace = false;
                status = format!("{e} Opened flat pixels. Saving will make a copy.");
                Document::new(load_image(&path)?)
            }
        };
        Ok(Self {
            path,
            digest,
            can_replace,
            doc,
            font: render::font()?,
            undo: vec![],
            redo: vec![],
            sequence: 0,
            saved: 0,
            tool: Tool::Arrow,
            selected: None,
            ink: [225, 48, 58],
            weight: 4,
            size: 22,
            gesture: None,
            texture: None,
            scale: 1.,
            fit: true,
            pan: Vec2::ZERO,
            sidebar: true,
            compact_layers: false,
            dialog: None,
            scan: None,
            status,
            error: false,
            close: false,
        })
    }
    fn dirty(&self) -> bool {
        self.doc.state.revision != self.saved
    }
    fn note(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.error = false;
    }
    fn warn(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.error = true;
    }
    fn report(&mut self, result: ResultOf<()>) {
        if let Err(e) = result {
            self.warn(e)
        }
    }
    fn change(&mut self) {
        self.undo.push(self.doc.clone());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.sequence += 1;
        self.doc.state.revision = self.sequence;
        self.texture = None;
        self.error = false;
    }
    fn undo(&mut self, redo: bool) {
        self.gesture = None;
        let previous = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(item) = previous {
            let old = std::mem::replace(&mut self.doc, item);
            let resized =
                self.doc.state.crop != old.state.crop || self.doc.state.output != old.state.output;
            if redo {
                self.undo.push(old)
            } else {
                self.redo.push(old)
            }
            self.selected = None;
            self.texture = None;
            if resized {
                self.fit = true;
                self.pan = Vec2::ZERO
            }
            self.note(if redo {
                "Edit restored."
            } else {
                "Edit undone."
            });
        }
    }
    fn select(&mut self, index: Option<usize>) {
        self.selected = index;
        if let Some(m) = index.and_then(|i| self.doc.state.layers.get(i)) {
            self.ink = m.color;
            self.weight = m.weight;
            self.size = m.size;
        }
    }
    fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.gesture = None;
        self.selected = None;
        self.note(match tool {
            Tool::Select => "Drag a layer or its endpoints. Double-click a label to edit.",
            Tool::Text | Tool::Watermark => "Click to place a label. Ctrl+Enter applies text.",
            Tool::Step => "Click to add the next number. Double-click to change it.",
            Tool::Redact => {
                "Opaque covers are applied last. The original stays in the private project."
            }
            Tool::Pixelate | Tool::Blur => {
                "Change stroke width for strength. Use Redact for secrets."
            }
            Tool::Callout => "Drag from the pointer to the text box.",
            Tool::Crop => "Drag a crop rectangle. Reset crop restores the whole image.",
            Tool::Focus => "Drag over the area to keep bright.",
            _ => "Drag to draw. Shift constrains the shape. V selects a layer.",
        });
    }
    fn mark(&self, p: Pt) -> Mark {
        Mark {
            tool: self.tool,
            a: p,
            b: p,
            color: if self.tool == Tool::Highlight && self.ink == [225, 48, 58] {
                [255, 216, 45]
            } else {
                self.ink
            },
            weight: self.weight,
            size: self.size,
            text: String::new(),
            points: vec![],
            stamp: None,
        }
    }
    fn add(&mut self, m: Mark) {
        self.change();
        self.doc.state.layers.push(m);
        self.selected = Some(self.doc.state.layers.len() - 1);
    }
    fn duplicate(&mut self) {
        if let Some(i) = self.selected {
            let mut m = self.doc.state.layers[i].clone();
            m.shift(14, 14);
            if m.tool == Tool::Step {
                m.text = self.doc.next_step()
            }
            self.add(m);
            self.tool = Tool::Select;
        }
    }
    fn remove(&mut self) {
        if let Some(i) = self.selected.take() {
            self.change();
            self.doc.state.layers.remove(i);
        }
    }
    fn reorder(&mut self, forward: bool) {
        if let Some(i) = self.selected {
            let n = if forward {
                (i + 1).min(self.doc.state.layers.len() - 1)
            } else {
                i.saturating_sub(1)
            };
            if i != n {
                self.change();
                self.doc.state.layers.swap(i, n);
                self.selected = Some(n);
            }
        }
    }
    fn edit_label(&mut self) {
        if let Some(i) = self.selected {
            let m = &self.doc.state.layers[i];
            if m.tool.text() {
                self.dialog = Some(Dialog::Text {
                    index: Some(i),
                    mark: m.clone(),
                })
            }
        }
    }
    fn crop(&mut self, a: Pt, b: Pt) {
        let [x, y, r, d] = bounds(a, b);
        let (w, h) = ((r - x) as u32, (d - y) as u32);
        if w < 2 || h < 2 {
            return;
        }
        let [_, _, cw, ch] = self.doc.state.crop;
        let [ow, oh] = self.doc.state.output;
        self.change();
        self.doc.state.crop = [x as u32, y as u32, w, h];
        self.doc.state.output = [
            (w as f64 * ow as f64 / cw as f64).round().max(1.) as u32,
            (h as f64 * oh as f64 / ch as f64).round().max(1.) as u32,
        ];
        self.fit = true;
        self.pan = Vec2::ZERO;
        self.set_tool(Tool::Select);
    }
    fn uncrop(&mut self) {
        self.change();
        let (w, h) = self.doc.base.dimensions();
        self.doc.state.crop = [0, 0, w, h];
        self.doc.state.output = [w, h];
        self.fit = true;
        self.pan = Vec2::ZERO;
        self.set_tool(Tool::Select);
    }
    fn convert(&self) -> ResultOf<RgbaImage> {
        render::flatten(&self.doc, &self.font, true)
    }
    fn save(&mut self, copy: bool, finish: bool) -> ResultOf<()> {
        let photo = self.convert()?;
        if self.dirty() {
            let replace =
                self.can_replace && fingerprint(&self.path).is_ok_and(|s| s == self.digest);
            let dest = if replace {
                self.path.clone()
            } else {
                let folder = super::folder();
                fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
                (0..10000)
                    .map(|n| {
                        folder.join(if n == 0 {
                            format!("{stem} - edited.png")
                        } else {
                            format!("{stem} - edited_{n:02}.png")
                        })
                    })
                    .find(|p| !p.exists())
                    .ok_or("Choose a different output name.")?
            };
            let bytes = encode(&photo, ImageFormat::Png)?;
            persist(&super::data_dir(), &dest, &self.doc, &bytes, replace)?;
            self.path = dest;
            self.digest = fingerprint(&self.path)?;
            self.can_replace = true;
            self.saved = self.doc.state.revision;
            super::signal("saved");
            self.note(if replace {
                "Edits saved."
            } else {
                "Saved a new editable PNG. The source is unchanged."
            });
        }
        if copy {
            super::copy_image(&photo)?;
            self.note("Image copied.")
        }
        if finish {
            self.close = true
        }
        Ok(())
    }
    fn copy(&mut self) -> ResultOf<()> {
        super::copy_image(&self.convert()?)?;
        self.note("Flat image copied.");
        Ok(())
    }
    fn export(&mut self, image: Option<&RgbaImage>) -> ResultOf<()> {
        let stem = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let suffix = if image.is_some() { "framed" } else { "flat" };
        let mut picker = rfd::FileDialog::new()
            .set_title("Export a flat copy")
            .set_file_name(format!("{stem} - {suffix}.png"))
            .add_filter("PNG image", &["png"])
            .add_filter("JPEG image", &["jpg", "jpeg"])
            .add_filter("Bitmap", &["bmp"])
            .add_filter("TIFF image", &["tif", "tiff"])
            .add_filter("WebP image", &["webp"]);
        let preferred = PathBuf::from(crate::prefs::get(&super::xml(), "SaveAsFolder"));
        if preferred.is_dir() {
            picker = picker.set_directory(preferred)
        } else if let Some(folder) = self.path.parent() {
            picker = picker.set_directory(folder)
        }
        let Some(path) = picker.save_file() else {
            return Ok(());
        };
        if path
            .to_string_lossy()
            .eq_ignore_ascii_case(&self.path.to_string_lossy())
        {
            return Err("Choose another name to keep the original and its layers.".into());
        }
        let format = ImageFormat::from_path(&path).map_err(|e| e.to_string())?;
        let plain;
        let pixels = if let Some(img) = image {
            img
        } else {
            plain = self.convert()?;
            &plain
        };
        write_flat(&path, &encode(pixels, format)?)?;
        super::signal("saved");
        self.note(format!("Exported {}", path.display()));
        Ok(())
    }
    fn insert(&mut self, img: RgbaImage, background: bool) -> ResultOf<()> {
        if !valid_size(img.width(), img.height()) {
            return Err("Choose a smaller image.".into());
        }
        if background {
            let (w, h) = self.doc.base.dimensions();
            let base = if (w, h) == img.dimensions() {
                img
            } else {
                imageops::resize(&img, w, h, imageops::FilterType::Lanczos3)
            };
            self.change();
            self.doc.base = Arc::new(base);
            self.can_replace = false;
            self.note("Background replaced. Saving makes a new copy.");
        } else {
            let [x, y, w, h] = self.doc.state.crop;
            let s = (w as f32 * 0.6 / img.width() as f32)
                .min(h as f32 * 0.6 / img.height() as f32)
                .min(1.);
            let (sw, sh) = (
                (img.width() as f32 * s).round().max(1.) as u32,
                (img.height() as f32 * s).round().max(1.) as u32,
            );
            let a = [(x + (w - sw) / 2) as i32, (y + (h - sh) / 2) as i32];
            let mut m = self.mark(a);
            m.tool = Tool::Image;
            m.b = [a[0] + sw as i32, a[1] + sh as i32];
            m.stamp = Some(Arc::new(img));
            self.add(m);
            self.tool = Tool::Select;
            self.note("Drag to move. Drag the endpoints to resize.");
        }
        Ok(())
    }
    fn pick_image(&mut self, background: bool) -> ResultOf<()> {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(
                "Image",
                &["png", "jpeg", "jpg", "bmp", "gif", "tif", "tiff", "webp"],
            )
            .pick_file()
        {
            self.insert(load_image(&p)?, background)?;
        }
        Ok(())
    }
    fn paste(&mut self) -> ResultOf<()> {
        let data = arboard::Clipboard::new()
            .map_err(|e| e.to_string())?
            .get_image()
            .map_err(|_| "The clipboard has no image.")?;
        let img = RgbaImage::from_raw(
            data.width as u32,
            data.height as u32,
            data.bytes.into_owned(),
        )
        .ok_or("Invalid clipboard image.")?;
        self.insert(img, false)
    }
    fn scan(&mut self) -> ResultOf<()> {
        if self.scan.is_some() {
            return Ok(());
        }
        let img = self.convert()?;
        let (tx, rx) = mpsc::channel();
        self.scan = Some(Scan {
            revision: self.doc.state.revision,
            rx,
        });
        self.note("Looking for private data on this PC…");
        std::thread::spawn(move || {
            let _ = tx.send(super::ocr_boxes(&img));
        });
        Ok(())
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.gesture.is_some() {
            return;
        }
        let Some(scan) = self.scan.take() else { return };
        match scan.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                self.scan = Some(scan);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(_) => self.warn("The OCR worker stopped. Try again."),
            Ok(Err(e)) => self.warn(e),
            Ok(Ok(_)) if scan.revision != self.doc.state.revision => {
                self.warn("The image changed. Scan again.")
            }
            Ok(Ok(areas)) => {
                let [x, y, w, h] = self.doc.state.crop;
                let [ow, oh] = self.doc.state.output;
                let map = |p: u32, start: u32, len: u32, out: u32| {
                    start as i32 + ((p.min(out) as u64 * len as u64) / out as u64) as i32
                };
                let mut masks = vec![];
                for [l, t, r, b] in areas {
                    let mut m = self.mark([
                        map(l.saturating_sub(3), x, w, ow),
                        map(t.saturating_sub(3), y, h, oh),
                    ]);
                    m.b = [
                        map(l.saturating_add(r).saturating_add(4), x, w, ow),
                        map(t.saturating_add(b).saturating_add(4), y, h, oh),
                    ];
                    m.tool = Tool::Redact;
                    if m.b[0] > m.a[0] && m.b[1] > m.a[1] {
                        masks.push(m)
                    }
                }
                if masks.is_empty() {
                    self.note("No matches detected. Inspect manually before sharing.")
                } else {
                    self.dialog = Some(Dialog::Masks(masks))
                }
            }
        }
    }
    fn ask_close(&mut self) {
        if self.dirty() {
            self.dialog = Some(Dialog::Close)
        } else {
            self.close = true
        }
    }
    pub fn can_close(&mut self) -> bool {
        if !self.close {
            self.ask_close();
        }
        self.close
    }
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        self.poll(ctx);
        if self.dialog.is_none() {
            self.shortcuts(ctx)
        }
        self.controls(ctx);
        self.canvas(ctx);
        self.dialogs(ctx);
        if self.scan.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.close
    }
}
