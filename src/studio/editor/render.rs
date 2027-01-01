use super::document::*;
use ab_glyph::FontArc;
use image::{
    imageops::{self, FilterType},
    Pixel, Rgba, RgbaImage,
};
use imageproc::drawing::{
    draw_filled_circle_mut, draw_filled_rect_mut, draw_line_segment_mut, draw_text_mut, text_size,
};
use imageproc::rect::Rect;
use std::{fs, path::PathBuf};

pub(super) fn font() -> Result<FontArc, String> {
    let fonts = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    for file in [
        fonts.join("seguisb.ttf"),
        fonts.join("segoeui.ttf"),
        fonts.join("arial.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
    ] {
        if let Some(face) = fs::read(&file)
            .ok()
            .and_then(|bytes| FontArc::try_from_vec(bytes).ok())
        {
            return Ok(face);
        }
    }
    // eframe's bundled fonts also work in a profile without system font access.
    #[cfg(windows)]
    {
        let defaults = eframe::egui::FontDefinitions::default();
        for data in defaults.font_data.values() {
            if let Ok(face) = FontArc::try_from_vec(data.font.to_vec()) {
                return Ok(face);
            }
        }
    }
    Err("No text font could be loaded.".into())
}
fn rgb(c: [u8; 3]) -> Rgba<u8> {
    Rgba([c[0], c[1], c[2], 255])
}
fn fill(img: &mut RgbaImage, r: [i32; 4], c: Rgba<u8>) {
    let [l, t, r, b] = r;
    // A layer can lie beyond a small crop enlarged for export.
    let (l, t) = (l.max(0), t.max(0));
    let (r, b) = (r.min(img.width() as i32), b.min(img.height() as i32));
    if r > l && b > t {
        draw_filled_rect_mut(
            img,
            Rect::at(l, t).of_size((r - l) as u32, (b - t) as u32),
            c,
        )
    }
}
fn cut(img: &RgbaImage, m: &Mark) -> Option<(u32, u32, u32, u32)> {
    let [l, t, r, b] = bounds(m.a, m.b);
    let x = l.max(0) as u32;
    let y = t.max(0) as u32;
    let right = r.max(0) as u32;
    let bottom = b.max(0) as u32;
    let w = right.min(img.width()).saturating_sub(x);
    let h = bottom.min(img.height()).saturating_sub(y);
    (w > 0 && h > 0).then_some((x, y, w, h))
}
fn line(img: &mut RgbaImage, a: Pt, b: Pt, w: i32, c: Rgba<u8>) {
    let dx = (b[0] - a[0]) as f32;
    let dy = (b[1] - a[1]) as f32;
    let length = dx.hypot(dy).max(1.);
    for i in 0..w {
        let offset = (i as f32 - (w - 1) as f32 * 0.5) / length;
        let sx = a[0] as f32 - dy * offset;
        let sy = a[1] as f32 + dx * offset;
        draw_line_segment_mut(img, (sx, sy), (sx + dx, sy + dy), c);
    }
    if w > 1 {
        for p in [a, b] {
            draw_filled_circle_mut(img, (p[0], p[1]), w / 2, c)
        }
    }
}
fn label(img: &mut RgbaImage, m: &Mark, font: &FontArc) {
    let c = rgb(m.color);
    let [r, g, b] = m.color;
    let contrast = if 299 * r as u32 + 587 * g as u32 + 114 * b as u32 > 155000 {
        rgb([15, 18, 22])
    } else {
        rgb([255; 3])
    };
    let mut size = m.size as f32 * 1.15;
    let mut color = c;
    let mut at = m.a;
    let width = m
        .text
        .lines()
        .map(|s| text_size(size, font, s).0 as i32)
        .max()
        .unwrap_or(1);
    let height = m.text.lines().count().max(1) as i32 * size.ceil() as i32;
    if m.tool == Tool::Step {
        let radius = (width.max(height) / 2 + 6).clamp(8, 512);
        draw_filled_circle_mut(img, (at[0], at[1]), radius + 2, rgb([255; 3]));
        draw_filled_circle_mut(img, (at[0], at[1]), radius, c);
        at = [at[0] - width / 2, at[1] - height / 2];
        color = contrast;
    } else if m.tool == Tool::Callout {
        let [x, y] = m.b;
        let tip = [x + width / 2 + 9, y + height / 2 + 6];
        let dx = (m.a[0] - tip[0]) as f32;
        let dy = (m.a[1] - tip[1]) as f32;
        let d = dx.hypot(dy).max(1.);
        for i in -12..=12 {
            let off = i as f32 / d;
            line(
                img,
                m.a,
                [tip[0] - (off * dy) as i32, tip[1] + (off * dx) as i32],
                2,
                c,
            );
        }
        fill(img, [x, y, x + width + 20, y + height + 12], c);
        at = [x + 10, y + 6];
        color = contrast;
    }
    // Keep glyph alpha independent from the opacity of a watermark.
    size = size.max(1.);
    for (i, s) in m.text.lines().enumerate() {
        let y = at[1] + i as i32 * size.ceil() as i32;
        if m.tool == Tool::Watermark {
            let tw = text_size(size, font, s)
                .0
                .saturating_add(8)
                .min(img.width().saturating_add(512));
            let mut layer = RgbaImage::new(tw, (size.ceil() as u32) + 8);
            draw_text_mut(&mut layer, color, 0, 0, size, font, s);
            for p in layer.pixels_mut() {
                p[3] = (p[3] as u16 * 44 / 100) as u8;
            }
            imageops::overlay(img, &layer, at[0] as i64, y as i64);
        } else {
            draw_text_mut(img, color, at[0], y, size, font, s)
        }
    }
}

fn mark(img: &mut RgbaImage, m: &Mark, font: Option<&FontArc>) {
    let c = rgb(m.color);
    let w = m.weight;
    let [l, t, r, b] = bounds(m.a, m.b);
    match m.tool {
        Tool::Arrow | Tool::Line => {
            if m.tool == Tool::Line {
                line(img, m.a, m.b, w, c);
                return;
            }
            let dx = (m.b[0] - m.a[0]) as f32;
            let dy = (m.b[1] - m.a[1]) as f32;
            let d = dx.hypot(dy).max(1.);
            let head = ((w * 5 + 6) as f32).min(d);
            let (ux, uy) = (dx / d, dy / d);
            let neck = [
                m.b[0] - (ux * head * 0.75) as i32,
                m.b[1] - (uy * head * 0.75) as i32,
            ];
            line(img, m.a, neck, w, c);
            let wing = (head * 0.42).round() as i32;
            for i in -wing..=wing {
                let depth = head * 0.72 + (i.abs() as f32) * 0.67;
                let x = m.b[0] as f32 - ux * depth - uy * i as f32;
                let y = m.b[1] as f32 - uy * depth + ux * i as f32;
                line(img, m.b, [x.round() as i32, y.round() as i32], 2, c);
            }
        }
        Tool::Pen => {
            let mut prev = m.a;
            for &p in m.points.iter().chain(std::iter::once(&m.b)) {
                line(img, prev, p, w, c);
                prev = p
            }
        }
        Tool::Box => {
            for (a, z) in [
                ([l, t], [r, t]),
                ([r, t], [r, b]),
                ([r, b], [l, b]),
                ([l, b], [l, t]),
            ] {
                line(img, a, z, w, c);
            }
        }
        Tool::Oval => {
            let (rx, ry) = ((r - l) as f32 / 2., (b - t) as f32 / 2.);
            let n = ((rx + ry) * 0.85).clamp(36., 10000.) as usize;
            let point = |k: usize| {
                let angle = std::f32::consts::TAU * k as f32 / n as f32;
                [
                    l + ((1. + angle.cos()) * rx).round() as i32,
                    t + ((1. + angle.sin()) * ry).round() as i32,
                ]
            };
            let mut a = point(0);
            for k in 1..=n {
                let z = point(k);
                line(img, a, z, w, c);
                a = z
            }
        }
        Tool::Text | Tool::Callout | Tool::Step | Tool::Watermark => {
            if let Some(face) = font {
                label(img, m, face)
            }
        }
        Tool::Image => {
            if let Some(stamp) = &m.stamp {
                let (width, height) = ((r - l) as u32, (b - t) as u32);
                if valid_size(width, height) {
                    let resized =
                        imageops::resize(stamp.as_ref(), width, height, FilterType::Lanczos3);
                    imageops::overlay(img, &resized, l as i64, t as i64);
                }
            }
        }
        Tool::Redact => fill(img, [l, t, r, b], rgb([0; 3])),
        Tool::Highlight | Tool::Blur | Tool::Pixelate | Tool::Lens => {
            let Some((x, y, width, height)) = cut(img, m) else {
                return;
            };
            if m.tool == Tool::Highlight {
                let tint = Rgba([m.color[0], m.color[1], m.color[2], 98]);
                for yy in y..y + height {
                    for xx in x..x + width {
                        img.get_pixel_mut(xx, yy).blend(&tint)
                    }
                }
                return;
            }
            let patch = imageops::crop_imm(img, x, y, width, height).to_image();
            let z = match m.tool {
                Tool::Blur => imageops::fast_blur(&patch, (w as f32 * 1.6).clamp(2.0, 28.0)),
                Tool::Lens => {
                    let mut enlarged = patch.clone();
                    let (rx, ry) = (width as f32 / 2., height as f32 / 2.);
                    for (xx, yy, p) in enlarged.enumerate_pixels_mut() {
                        let d = ((xx as f32 - rx) / rx).hypot((yy as f32 - ry) / ry);
                        if d <= 1. {
                            *p = if (1. - d) * rx.min(ry) < w as f32 {
                                c
                            } else {
                                *patch.get_pixel(xx / 2 + width / 4, yy / 2 + height / 4)
                            };
                        }
                    }
                    enlarged
                }
                _ => {
                    let block = (w as u32 * 4).max(8);
                    let pixels = imageops::resize(
                        &patch,
                        (width / block).max(1),
                        (height / block).max(1),
                        FilterType::Triangle,
                    );
                    imageops::resize(&pixels, width, height, FilterType::Nearest)
                }
            };
            imageops::replace(img, &z, x as i64, y as i64);
        }
        _ => {}
    }
}

pub(super) fn flatten(doc: &Document, font: &FontArc, output: bool) -> Result<RgbaImage, String> {
    flatten_inner(doc, Some(font), output)
}
pub(super) fn flatten_inner(
    doc: &Document,
    font: Option<&FontArc>,
    output: bool,
) -> Result<RgbaImage, String> {
    doc.validate()?;
    let mut img = doc.base.as_ref().clone();
    let layers = &doc.state.layers;
    let masks: Vec<_> = layers.iter().filter(|l| l.tool == Tool::Redact).collect();
    // Protect the underlying pixels before a lens or blur can sample them.
    for m in &masks {
        mark(&mut img, m, font)
    }
    let focus: Vec<_> = layers
        .iter()
        .filter(|m| m.tool == Tool::Focus)
        .map(|m| m.bounds())
        .collect();
    if !focus.is_empty() {
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (x, y) = (x as i32, y as i32);
            if !focus
                .iter()
                .any(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3])
            {
                p.blend(&Rgba([7, 10, 15, 150]));
            }
        }
    }
    for m in layers.iter().filter(|m| {
        !matches!(
            m.tool,
            Tool::Redact | Tool::Blur | Tool::Pixelate | Tool::Focus
        )
    }) {
        mark(&mut img, m, font);
    }
    for m in layers
        .iter()
        .filter(|m| matches!(m.tool, Tool::Blur | Tool::Pixelate))
    {
        mark(&mut img, m, font)
    }
    for m in &masks {
        mark(&mut img, m, font)
    }
    let [x, y, w, h] = doc.state.crop;
    if x != 0 || y != 0 || w != img.width() || h != img.height() {
        img = imageops::crop_imm(&img, x, y, w, h).to_image()
    }
    let [ow, oh] = doc.state.output;
    if output && (ow != w || oh != h) {
        img = imageops::resize(&img, ow, oh, FilterType::Lanczos3);
        // Keep redactions fully black all the way to the resampled edge.
        for m in &masks {
            let [l, t, r, b] = m.bounds();
            let sx = ow as f64 / w as f64;
            let sy = oh as f64 / h as f64;
            fill(
                &mut img,
                [
                    ((l - x as i32) as f64 * sx).floor() as i32,
                    ((t - y as i32) as f64 * sy).floor() as i32,
                    ((r - x as i32) as f64 * sx).ceil() as i32,
                    ((b - y as i32) as f64 * sy).ceil() as i32,
                ],
                rgb([0; 3]),
            );
        }
    }
    Ok(img)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub pad: u32,
    pub border: u32,
    pub radius: u32,
    pub shadow: u32,
    pub backdrop: [u8; 3],
    pub edge: [u8; 3],
}
impl Default for Frame {
    fn default() -> Self {
        Self {
            pad: 40,
            border: 2,
            radius: 12,
            shadow: 26,
            backdrop: [241, 242, 244],
            edge: [255, 100, 13],
        }
    }
}
impl Frame {
    pub fn size(self, image: &RgbaImage) -> [u32; 2] {
        let extra = 2 * (self.pad + self.border);
        [image.width() + extra, image.height() + extra]
    }
    pub fn draw(self, image: &RgbaImage, preview: bool) -> Result<RgbaImage, String> {
        let [w, h] = self.size(image);
        if !valid_size(w, h) {
            return Err("Reduce the border or padding to stay under 100 megapixels.".into());
        }
        let scale = if preview {
            (620. / w as f32).min(390. / h as f32).min(1.)
        } else {
            1.
        };
        let (ow, oh) = (
            ((w as f32 * scale).round() as u32).max(1),
            ((h as f32 * scale).round() as u32).max(1),
        );
        let (cx, cy) = (w as f32 / 2., h as f32 / 2.);
        let (iw, ih) = (image.width() as f32 / 2., image.height() as f32 / 2.);
        let rad = (self.radius as f32).min(iw).min(ih);
        let depth = (self.pad as f32 * 0.25).min(10.);
        let blur = (self.pad as f32 * 0.6).clamp(1., 32.);
        let distance = |x: f32, y: f32| {
            let a = x.abs() - iw + rad;
            let b = y.abs() - ih + rad;
            a.max(0.).hypot(b.max(0.)) + a.max(b).min(0.) - rad
        };
        let mut out = RgbaImage::new(ow, oh);
        for (x, y, p) in out.enumerate_pixels_mut() {
            let u = (x as f32 + 0.5) / scale - cx;
            let v = (y as f32 + 0.5) / scale - cy;
            let d = distance(u, v);
            *p = rgb(self.backdrop);
            if d <= 0. {
                let sx = ((u + iw) as u32).min(image.width() - 1);
                let sy = ((v + ih) as u32).min(image.height() - 1);
                p.blend(image.get_pixel(sx, sy));
            } else if d <= self.border as f32 {
                *p = rgb(self.edge)
            } else if self.shadow > 0 && self.pad > 0 {
                let s = (1. - (distance(u, v - depth) - self.border as f32).max(0.) / blur)
                    .clamp(0., 1.);
                p.blend(&Rgba([0, 0, 0, (2.55 * self.shadow as f32 * s * s) as u8]));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(tool: Tool, a: Pt, b: Pt) -> Mark {
        Mark {
            tool,
            a,
            b,
            color: [255, 100, 13],
            weight: 3,
            size: 18,
            text: String::new(),
            points: vec![],
            stamp: None,
        }
    }

    #[test]
    fn redaction_survives_lens_blur_crop_and_resampling_without_leaking_pixels() {
        let mut original = RgbaImage::from_pixel(96, 72, rgb([255; 3]));
        fill(&mut original, [28, 20, 46, 36], rgb([0, 255, 25]));
        let mut doc = Document::new(original);
        doc.state.layers = vec![
            mark(Tool::Redact, [46, 36], [28, 20]),
            mark(Tool::Lens, [6, 5], [84, 62]),
            mark(Tool::Blur, [16, 12], [60, 49]),
            mark(Tool::Pixelate, [21, 13], [74, 61]),
            mark(Tool::Arrow, [4, 4], [38, 27]),
        ];
        doc.state.crop = [8, 4, 80, 60];
        doc.state.output = [40, 30];
        let result = flatten_inner(&doc, None, true).unwrap();
        assert_eq!(result.dimensions(), (40, 30));
        for y in 8..16 {
            for x in 10..19 {
                assert_eq!(*result.get_pixel(x, y), rgb([0; 3]));
            }
        }
        assert_eq!(*doc.base.get_pixel(31, 23), rgb([0, 255, 25]));
        // Modifying only pixels hidden by the mask cannot change any exported pixel.
        doc.base = std::sync::Arc::new(RgbaImage::from_pixel(96, 72, rgb([255; 3])));
        assert_eq!(flatten_inner(&doc, None, true).unwrap(), result);
        assert_eq!(
            flatten_inner(&doc, None, false).unwrap().dimensions(),
            (80, 60)
        );
    }

    #[test]
    fn flat_export_preserves_plain_image_and_only_adds_a_frame_on_request() {
        let sample = RgbaImage::from_pixel(40, 30, rgb([35, 68, 92]));
        let doc = Document::new(sample.clone());
        let plain = flatten_inner(&doc, None, true).unwrap();
        assert_eq!(plain, sample);
        let frame = Frame {
            pad: 8,
            border: 2,
            radius: 3,
            shadow: 20,
            backdrop: [62, 50, 40],
            edge: [255, 100, 13],
        };
        let output = frame.draw(&plain, false).unwrap();
        assert_eq!(output.dimensions(), (60, 50));
        assert_eq!(*output.get_pixel(0, 0), rgb(frame.backdrop));
        assert_eq!(*output.get_pixel(30, 8), rgb(frame.edge));
        assert_eq!(*output.get_pixel(30, 25), rgb([35, 68, 92]));
        assert_eq!(frame.draw(&plain, true).unwrap(), output);
    }

    #[test]
    fn off_canvas_shapes_and_effects_are_clipped() {
        let mut doc = Document::new(RgbaImage::from_pixel(32, 32, rgb([255; 3])));
        for tool in [
            Tool::Box,
            Tool::Pen,
            Tool::Oval,
            Tool::Line,
            Tool::Highlight,
            Tool::Lens,
            Tool::Blur,
            Tool::Pixelate,
            Tool::Redact,
        ] {
            doc.state.layers.push(mark(tool, [-10, -10], [6, 6]));
            doc.state.layers.push(mark(tool, [100, 100], [120, 135]));
        }
        let output = flatten_inner(&doc, None, false).unwrap();
        assert_eq!(*output.get_pixel(0, 0), rgb([0; 3]));
        assert_eq!(*output.get_pixel(31, 31), rgb([255; 3]));
    }
}
