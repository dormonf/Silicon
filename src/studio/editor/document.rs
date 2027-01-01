use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) type Pt = [i32; 2];
pub(super) const LIMIT: u64 = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Tool {
    Select,
    Arrow,
    Box,
    Oval,
    Pen,
    Line,
    Text,
    Callout,
    Step,
    Highlight,
    Focus,
    Lens,
    Pixelate,
    Redact,
    Blur,
    Watermark,
    Crop,
    Image,
}
impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Arrow => "Arrow",
            Self::Box => "Box",
            Self::Oval => "Oval",
            Self::Pen => "Pen",
            Self::Line => "Line",
            Self::Text => "Text",
            Self::Callout => "Callout",
            Self::Step => "Step",
            Self::Highlight => "Highlight",
            Self::Focus => "Focus",
            Self::Lens => "Lens",
            Self::Pixelate => "Pixelate",
            Self::Redact => "Redact",
            Self::Blur => "Blur",
            Self::Watermark => "Watermark",
            Self::Crop => "Crop",
            Self::Image => "Image",
        }
    }
    pub fn text(self) -> bool {
        matches!(
            self,
            Self::Text | Self::Callout | Self::Step | Self::Watermark
        )
    }
    pub fn handles(self) -> bool {
        !matches!(self, Self::Step | Self::Text | Self::Pen | Self::Watermark)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Mark {
    pub tool: Tool,
    pub a: Pt,
    pub b: Pt,
    pub color: [u8; 3],
    pub weight: i32,
    pub size: i32,
    pub text: String,
    pub points: Vec<Pt>,
    #[serde(skip)]
    pub stamp: Option<Arc<RgbaImage>>,
}
impl Mark {
    pub fn shift(&mut self, dx: i32, dy: i32) {
        let shift = |p: &mut Pt| {
            p[0] = p[0].saturating_add(dx).clamp(-100_000, 100_000);
            p[1] = p[1].saturating_add(dy).clamp(-100_000, 100_000);
        };
        shift(&mut self.a);
        shift(&mut self.b);
        self.points.iter_mut().for_each(shift);
    }
    pub fn bounds(&self) -> [i32; 4] {
        let (mut a, mut b) = (self.a, self.b);
        if self.tool == Tool::Step {
            let r = (self.size * (self.text.chars().count().max(2) as i32) / 3)
                .max(self.size * 3 / 4)
                + 4;
            return [a[0] - r, a[1] - r, a[0] + r, a[1] + r];
        }
        if self.tool.text() {
            let anchor = if self.tool == Tool::Callout {
                self.b
            } else {
                self.a
            };
            b = [
                anchor[0]
                    + (self
                        .text
                        .lines()
                        .map(|l| l.chars().count())
                        .max()
                        .unwrap_or(1) as i32
                        * self.size
                        * 3
                        / 5)
                    .max(self.size)
                    + 8,
                anchor[1] + self.text.lines().count().max(1) as i32 * self.size + 10,
            ];
            a = [a[0].min(anchor[0]), a[1].min(anchor[1])];
            b = [b[0].max(self.a[0]), b[1].max(self.a[1])];
        }
        let mut r = bounds(a, b);
        for p in &self.points {
            r[0] = r[0].min(p[0]);
            r[1] = r[1].min(p[1]);
            r[2] = r[2].max(p[0]);
            r[3] = r[3].max(p[1]);
        }
        r
    }
    pub fn hit(&self, p: Pt, pad: i32) -> bool {
        let [l, t, r, b] = self.bounds();
        if p[0] < l - pad || p[0] > r + pad || p[1] < t - pad || p[1] > b + pad {
            return false;
        }
        if matches!(self.tool, Tool::Arrow | Tool::Line) {
            let (vx, vy) = (
                (self.b[0] - self.a[0]) as f32,
                (self.b[1] - self.a[1]) as f32,
            );
            let (x, y) = ((p[0] - self.a[0]) as f32, (p[1] - self.a[1]) as f32);
            let t = ((x * vx + y * vy) / (vx * vx + vy * vy).max(1.)).clamp(0., 1.);
            return (x - t * vx).hypot(y - t * vy) <= (pad + self.weight) as f32;
        }
        true
    }
}

pub(super) fn bounds(a: Pt, b: Pt) -> [i32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[0].max(b[0]),
        a[1].max(b[1]),
    ]
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct State {
    pub crop: [u32; 4],
    pub output: [u32; 2],
    pub layers: Vec<Mark>,
    #[serde(skip)]
    pub revision: u64,
}

#[derive(Clone)]
pub(super) struct Document {
    pub base: Arc<RgbaImage>,
    pub state: State,
}
impl Document {
    pub fn new(image: RgbaImage) -> Self {
        let (w, h) = image.dimensions();
        Self {
            base: Arc::new(image),
            state: State {
                crop: [0, 0, w, h],
                output: [w, h],
                layers: vec![],
                revision: 0,
            },
        }
    }
    pub fn next_step(&self) -> String {
        self.state
            .layers
            .iter()
            .filter(|m| m.tool == Tool::Step)
            .filter_map(|m| m.text.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .to_string()
    }
    pub fn validate(&self) -> Result<(), String> {
        let [x, y, w, h] = self.state.crop;
        let [ow, oh] = self.state.output;
        if !valid_size(w, h)
            || !valid_size(ow, oh)
            || x.saturating_add(w) > self.base.width()
            || y.saturating_add(h) > self.base.height()
        {
            return Err("The image or crop exceeds the editor's size limit.".into());
        }
        let valid_point = |p: &Pt| p.iter().all(|v| (-100_000..=100_000).contains(v));
        if self.state.layers.len() > 10000
            || self.state.layers.iter().any(|m| {
                !(1..=96).contains(&m.weight)
                    || !(5..=256).contains(&m.size)
                    || !valid_point(&m.a)
                    || !valid_point(&m.b)
                    || !m.points.iter().all(valid_point)
                    || m.text.len() > 32768
                    || m.points.len() > 2_000_000
                    || (m.tool == Tool::Image && m.stamp.is_none())
            })
        {
            return Err("The editable project contains invalid annotations.".into());
        }
        Ok(())
    }
}

pub(super) fn valid_size(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= 65535 && h <= 65535 && u64::from(w) * u64::from(h) <= LIMIT
}
pub(super) fn load_image(path: &Path) -> Result<RgbaImage, String> {
    let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
    if !valid_size(w, h) {
        return Err("Choose an image up to 100 megapixels and 65,535 pixels per side.".into());
    }
    image::open(path)
        .map(|v| v.to_rgba8())
        .map_err(|e| e.to_string())
}
pub(super) fn encode(image: &RgbaImage, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    if format == ImageFormat::Jpeg {
        let rgba = image::DynamicImage::ImageRgba8(image.clone());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 96)
            .encode_image(&rgba.to_rgb8())
            .map_err(|e| e.to_string())?;
    } else {
        image
            .write_to(&mut out, format)
            .map_err(|e| e.to_string())?;
    }
    Ok(out.into_inner())
}

pub(super) fn fingerprint(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut sha = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(STANDARD.encode(sha.finalize()))
}
pub(super) fn project_path(dir: &Path, path: &Path) -> PathBuf {
    let id = Sha256::digest(path.to_string_lossy().to_uppercase().as_bytes());
    dir.join("Edits").join(format!("{id:X}.json"))
}

#[derive(Serialize, Deserialize)]
struct Project {
    version: u8,
    file: String,
    original: String,
    state: State,
    stamps: Vec<(usize, String)>,
}
fn from_png(bytes: &[u8]) -> Result<RgbaImage, String> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map(|i| i.to_rgba8())
        .map_err(|e| e.to_string())
}
fn unpack(s: &str) -> Result<RgbaImage, String> {
    from_png(&STANDARD.decode(s).map_err(|e| e.to_string())?)
}
fn project_bytes(doc: &Document, flattened: &[u8]) -> Result<Vec<u8>, String> {
    let mut stamps = Vec::new();
    for (i, m) in doc.state.layers.iter().enumerate() {
        if let Some(p) = &m.stamp {
            stamps.push((i, STANDARD.encode(encode(p, ImageFormat::Png)?)));
        }
    }
    serde_json::to_vec(&Project {
        version: 1,
        file: STANDARD.encode(Sha256::digest(flattened)),
        original: STANDARD.encode(encode(&doc.base, ImageFormat::Png)?),
        state: doc.state.clone(),
        stamps,
    })
    .map_err(|e| e.to_string())
}

pub(super) fn reopen(project: &Path, digest: &str) -> Result<Option<Document>, String> {
    let doc = if project.is_file() {
        let saved: Project = serde_json::from_reader(std::io::BufReader::new(
            fs::File::open(project).map_err(|e| e.to_string())?,
        ))
        .map_err(|e| e.to_string())?;
        if saved.version != 1 || saved.file != digest {
            return Err("This capture changed outside Silicon.".into());
        }
        let mut state = saved.state;
        for (index, png) in saved.stamps {
            let mark = state.layers.get_mut(index).ok_or("Invalid stamp layer")?;
            mark.stamp = Some(Arc::new(unpack(&png)?));
        }
        Document {
            state,
            base: Arc::new(unpack(&saved.original)?),
        }
    } else if project.with_extension("still").is_file() {
        read_previous(&project.with_extension("still"), digest)?
    } else {
        return Ok(None);
    };
    doc.validate()?;
    Ok(Some(doc))
}

// Compatibility with local projects written by the previous Silicon desktop
// editor. Keep its input file intact and use the new format on the next save.
fn read_previous(path: &Path, digest: &str) -> Result<Document, String> {
    struct Reader(std::io::BufReader<fs::File>);
    impl Reader {
        fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
            let mut b = [0; N];
            self.0.read_exact(&mut b).map_err(|e| e.to_string())?;
            Ok(b)
        }
        fn number(&mut self) -> Result<u32, String> {
            Ok(u32::from_le_bytes(self.bytes()?))
        }
        fn coord(&mut self) -> Result<i32, String> {
            Ok(f64::from_le_bytes(self.bytes()?).round() as i32)
        }
        fn point(&mut self) -> Result<Pt, String> {
            Ok([self.coord()?, self.coord()?])
        }
        fn take(&mut self, n: usize) -> Result<Vec<u8>, String> {
            if n > 512 * 1024 * 1024 {
                return Err("Oversized project block".into());
            }
            let mut b = vec![0; n];
            self.0.read_exact(&mut b).map_err(|e| e.to_string())?;
            Ok(b)
        }
        fn string(&mut self) -> Result<String, String> {
            let mut n = 0usize;
            for shift in (0..35).step_by(7) {
                let b = self.bytes::<1>()?[0];
                n |= ((b & 127) as usize) << shift;
                if b & 128 == 0 && n <= 32768 {
                    return String::from_utf8(self.take(n)?).map_err(|e| e.to_string());
                }
            }
            Err("Invalid project string".into())
        }
        fn image(&mut self) -> Result<Option<Arc<RgbaImage>>, String> {
            let n = self.number()? as usize;
            if n == 0 {
                return Ok(None);
            }
            Ok(Some(Arc::new(from_png(&self.take(n)?)?)))
        }
    }
    let mut r = Reader(std::io::BufReader::new(
        fs::File::open(path).map_err(|e| e.to_string())?,
    ));
    if r.string()? != "Stillroom.Edits.1" || r.string()? != digest {
        return Err("The older project does not match this image.".into());
    }
    let base = r.image()?.ok_or("Missing original")?;
    let crop = [r.number()?, r.number()?, r.number()?, r.number()?];
    let output = [r.number()?, r.number()?];
    let count = r.number()?;
    if count > 10000 {
        return Err("Too many layers".into());
    }
    let mut layers = vec![];
    for _ in 0..count {
        let tool = serde_json::from_value(serde_json::Value::String(r.string()?))
            .map_err(|e| e.to_string())?;
        let text = r.string()?;
        let (a, b, weight, size, color) =
            (r.point()?, r.point()?, r.coord()?, r.coord()?, r.bytes()?);
        let count = r.number()?;
        if count > 2_000_000 {
            return Err("Oversized pen stroke".into());
        }
        let points = (0..count)
            .map(|_| r.point())
            .collect::<Result<Vec<_>, _>>()?;
        layers.push(Mark {
            tool,
            a,
            b,
            weight,
            size,
            color,
            text,
            points,
            stamp: r.image()?,
        });
    }
    Ok(Document {
        base,
        state: State {
            crop,
            output,
            layers,
            revision: 0,
        },
    })
}

// A file created by either capture host is editable in place only while the
// original ownership stamp still matches. Unrecognized files are import sources.
pub(super) fn owned(dir: &Path, path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return false;
    }
    has_stamp(dir, path, path)
}
pub(super) fn has_stamp(dir: &Path, path: &Path, current: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = fs::metadata(current) {
            let marker = project_path(dir, path)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let stamp = format!(
                "{}|{}",
                m.len(),
                m.last_write_time() + 504_911_232_000_000_000
            );
            return fs::read_to_string(dir.join("Owned").join(format!("{marker}.txt")))
                .is_ok_and(|s| s == stamp);
        }
    }
    let _ = (dir, path, current);
    false
}
fn stage(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("Choose an output folder.")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = dir.join(format!(".silicon-{}-{nonce}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(tmp)
}
pub(super) fn write_flat(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = stage(path, bytes)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(tmp);
        e.to_string()
    })
}
pub(super) fn persist(
    dir: &Path,
    destination: &Path,
    doc: &Document,
    png: &[u8],
    replace: bool,
) -> Result<(), String> {
    let project = project_path(dir, destination);
    let sidecar = stage(&project, &project_bytes(doc, png)?)?;
    let save = if replace {
        write_flat(destination, png)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)
            .and_then(|mut f| {
                if let Err(e) = f.write_all(png).and_then(|_| f.sync_all()) {
                    drop(f);
                    let _ = fs::remove_file(destination);
                    return Err(e);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())
    };
    if let Err(e) = save {
        let _ = fs::remove_file(sidecar);
        return Err(e);
    }
    fs::rename(&sidecar, &project).map_err(|e| {
        format!(
            "Saved pixels. Layers could not be linked ({e}). Recovery file: {}",
            sidecar.display()
        )
    })?;
    #[cfg(windows)]
    crate::output::mark_owned(dir, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(tool: Tool) -> Mark {
        Mark {
            tool,
            a: [8, 4],
            b: [96, 64],
            color: [255, 100, 13],
            weight: 3,
            size: 18,
            text: "4".into(),
            points: vec![],
            stamp: None,
        }
    }

    #[test]
    fn project_round_trip_restores_pixels_layers_and_embedded_stamps() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("silicon-editor-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("synthetic.png");
        let mut doc = Document::new(RgbaImage::from_pixel(
            120,
            80,
            image::Rgba([56, 108, 178, 255]),
        ));
        doc.state.crop = [8, 4, 96, 64];
        doc.state.output = [48, 32];
        let mut stamp = mark(Tool::Image);
        stamp.stamp = Some(Arc::new(RgbaImage::from_pixel(
            4,
            5,
            image::Rgba([1, 2, 3, 128]),
        )));
        let mut pen = mark(Tool::Pen);
        pen.points = vec![[21, 8], [73, 15]];
        doc.state.layers = vec![mark(Tool::Step), pen, stamp];
        // The public PNG and private original must remain independent.
        let pixels = RgbaImage::from_pixel(48, 32, image::Rgba([23, 32, 41, 255]));
        let png = encode(&pixels, ImageFormat::Png).unwrap();
        persist(&root, &path, &doc, &png, false).unwrap();
        let sidecar = project_path(&root, &path);
        let hash = fingerprint(&path).unwrap();
        let saved = reopen(&sidecar, &hash).unwrap().unwrap();
        assert_eq!(saved.base, doc.base);
        assert_eq!(saved.state.crop, doc.state.crop);
        assert_eq!(saved.state.output, [48, 32]);
        assert_eq!(saved.next_step(), "5");
        assert_eq!(saved.state.layers[1].points, doc.state.layers[1].points);
        assert_eq!(saved.state.layers[2].stamp, doc.state.layers[2].stamp);
        assert!(reopen(&sidecar, "different").is_err());
        assert!(persist(&root, &path, &doc, b"replacement", false).is_err());
        assert_eq!(load_image(&path).unwrap(), pixels);
        assert!(reopen(&sidecar, &hash).unwrap().is_some());
        let export = root.join("flattened.png");
        write_flat(&export, &png).unwrap();
        assert_eq!(load_image(&export).unwrap(), pixels);
        assert!(!project_path(&root, &export).exists());
        assert_eq!(fingerprint(&path).unwrap(), hash);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn geometry_and_validation_reject_invalid_edits() {
        let mut arrow = mark(Tool::Arrow);
        assert!(arrow.hit([52, 34], 2));
        assert!(!arrow.hit([52, 4], 2));
        arrow.shift(-8, -4);
        assert_eq!(arrow.bounds(), [0, 0, 88, 60]);
        let mut doc = Document::new(RgbaImage::new(100, 80));
        doc.state.layers.push(arrow);
        doc.validate().unwrap();
        doc.state.crop = [5, 4, 96, 72];
        assert!(doc.validate().is_err());
        doc.state.crop = [5, 4, 95, 72];
        doc.state.output = [0, 1];
        assert!(doc.validate().is_err());
        doc.state.output = [10, 10];
        doc.state.layers.push(mark(Tool::Image));
        assert!(doc.validate().is_err());
        assert!(!valid_size(65536, 1));
        assert!(!valid_size(40000, 40000));
    }
}
