use crate::{
    document::{self, Document, Mark, Tool},
    render,
};
extern "C" {
    fn silicon_studio();
}
pub fn run() {
    unsafe { silicon_studio() }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Shape {
    kind: i32,
    x: i32,
    y: i32,
    u: i32,
    v: i32,
    /// 0xRRGGBB. Effects ignore it.
    color: u32,
    /// The canvas keeps these for text and steps. Their pixels arrive as labels.
    size: i32,
    text: i32,
}

/// Text drawn by AppKit, which has the Mac's fonts, emoji and languages. Premultiplied pixels.
#[repr(C)]
#[derive(Clone, Copy)]
struct Label {
    pixels: *const u8,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

fn annotate(
    mut doc: Document,
    shapes: &[Shape],
    labels: &[Option<([i32; 2], image::RgbaImage)>],
) -> Result<Vec<u8>, String> {
    let [w, h] = doc.state.output;
    for (i, s) in shapes.iter().enumerate() {
        let tool = match s.kind {
            0 => Tool::Arrow,
            1 => Tool::Box,
            2 => Tool::Oval,
            3 => Tool::Blur,
            4 => Tool::Redact,
            5 | 6 => Tool::Image,
            _ => return Err("Unknown tool".into()),
        };
        if [s.x, s.u].iter().any(|&x| x < 0 || x >= w as i32)
            || [s.y, s.v].iter().any(|&y| y < 0 || y >= h as i32)
        {
            return Err("Outside image".into());
        }
        let effect = matches!(tool, Tool::Blur | Tool::Redact);
        let (mut a, mut b) = ([s.x, s.y], [s.u, s.v]);
        if effect {
            // Effects stop before their far corner. Include the pixels under the pointer, or a
            // drag to the edge would leave the last row and column readable.
            [a, b] = [
                [a[0].min(b[0]), a[1].min(b[1])],
                [a[0].max(b[0]) + 1, a[1].max(b[1]) + 1],
            ];
        }
        let mut stamp = None;
        if tool == Tool::Image {
            let Some(Some((at, image))) = labels.get(i) else {
                return Err("Missing label".into());
            };
            a = *at;
            b = [at[0] + image.width() as i32, at[1] + image.height() as i32];
            stamp = Some(std::sync::Arc::new(image.clone()));
        }
        let [_, red, green, blue] = s.color.to_be_bytes();
        doc.state.layers.push(Mark {
            tool,
            a,
            b,
            color: [red, green, blue],
            // Strong enough to hide text on a Retina screenshot at a glance.
            weight: if effect { 10 } else { 4 },
            size: 16,
            text: String::new(),
            points: vec![],
            stamp,
        });
    }
    document::encode(
        &render::flatten_inner(&doc, None, true)?,
        image::ImageFormat::Png,
    )
}

// Core Graphics decodes every format upright and supplies premultiplied sRGB.
fn straighten(mut pixels: Vec<u8>) -> Vec<u8> {
    for p in pixels.chunks_exact_mut(4) {
        let a = u32::from(p[3]);
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    pixels
}

/// AppKit copies the PNG synchronously before the Rust buffer is released.
/// `pixels` must hold `width * height * 4` bytes and `items` and `labels` must each
/// hold `count` entries. A label without pixels is empty.
#[no_mangle]
unsafe extern "C" fn silicon_render_pixels(
    pixels: *const u8,
    width: u32,
    height: u32,
    items: *const Shape,
    labels: *const Label,
    count: usize,
    receive: extern "C" fn(*const u8, usize),
) {
    if count > 4096 || pixels.is_null() || !document::valid_size(width, height) {
        return;
    }
    let size = width as usize * height as usize * 4;
    let pixels = straighten(std::slice::from_raw_parts(pixels, size).to_vec());
    let Some(image) = image::RgbaImage::from_raw(width, height, pixels) else {
        return;
    };
    let shapes = if count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(items, count)
    };
    let labels = if count == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(labels, count)
    };
    let labels: Vec<_> = labels
        .iter()
        .map(|l| {
            if l.pixels.is_null() || !document::valid_size(l.width, l.height) {
                return None;
            }
            let size = l.width as usize * l.height as usize * 4;
            let pixels = straighten(std::slice::from_raw_parts(l.pixels, size).to_vec());
            image::RgbaImage::from_raw(l.width, l.height, pixels).map(|image| ([l.x, l.y], image))
        })
        .collect();
    if let Ok(data) = annotate(Document::new(image), shapes, &labels) {
        receive(data.as_ptr(), data.len())
    }
}
#[test]
fn premultiplied_pixels_become_straight_alpha() {
    let pixels = vec![10, 20, 30, 255, 64, 32, 0, 128, 0, 0, 0, 0];
    assert_eq!(
        straighten(pixels),
        [10, 20, 30, 255, 128, 64, 0, 128, 0, 0, 0, 0]
    );
}
#[test]
fn photos_export_without_annotations() {
    let image = image::RgbaImage::from_pixel(30, 20, image::Rgba([9, 99, 199, 255]));
    let bytes = annotate(Document::new(image.clone()), &[], &[]).unwrap();
    assert_eq!(image::load_from_memory(&bytes).unwrap().into_rgba8(), image);
}
#[test]
fn shapes_survive_png_export() {
    let doc = Document::new(image::RgbaImage::new(100, 80));
    let mut shape = Shape {
        kind: 0,
        x: 10,
        y: 10,
        u: 80,
        v: 60,
        color: 0xff5018,
        size: 0,
        text: 0,
    };
    for kind in 0..3 {
        shape.kind = kind;
        let bytes = annotate(doc.clone(), &[shape], &[]).unwrap();
        let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(result.dimensions(), (100, 80));
        assert!(result.pixels().any(|p| p[3] > 0));
        assert_eq!(result.get_pixel(0, 79)[3], 0);
    }
    assert!(annotate(doc.clone(), &[Shape { kind: 5, ..shape }], &[]).is_err());
    assert!(annotate(doc, &[Shape { x: -1, ..shape }], &[]).is_err());
}
#[test]
fn shapes_keep_their_own_colors() {
    let doc = Document::new(image::RgbaImage::from_pixel(60, 40, image::Rgba([255; 4])));
    let line = |x, color| Shape {
        kind: 1,
        x,
        y: 5,
        u: x + 15,
        v: 30,
        color,
        size: 0,
        text: 0,
    };
    let bytes = annotate(doc, &[line(5, 0x2068de), line(35, 0x1b9d63)], &[]).unwrap();
    let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
    assert_eq!(result.get_pixel(5, 18).0, [0x20, 0x68, 0xde, 255]);
    assert_eq!(result.get_pixel(35, 18).0, [0x1b, 0x9d, 0x63, 255]);
}
#[test]
fn effects_cover_the_whole_selection_up_to_the_edge() {
    // One pixel stripes stand in for text.
    let stripes = |a: u8, b: u8| {
        image::RgbaImage::from_fn(80, 60, |x, _| {
            let v = if x % 2 == 0 { a } else { b };
            image::Rgba([v, v, v, 255])
        })
    };
    let drag = |kind| Shape {
        kind,
        x: 79,
        y: 59,
        u: 40,
        v: 30,
        color: 0xffffff,
        size: 0,
        text: 0,
    };
    let render = |image, shapes: &[Shape]| {
        let bytes = annotate(Document::new(image), shapes, &[]).unwrap();
        image::load_from_memory(&bytes).unwrap().into_rgba8()
    };
    let hidden = render(stripes(0, 255), &[drag(4)]);
    let blurred = render(stripes(0, 255), &[drag(3)]);
    for (x, y, p) in hidden.enumerate_pixels() {
        let inside = x >= 40 && y >= 30;
        if inside {
            assert_eq!(p.0, [0, 0, 0, 255]);
            // Neighbors that were black and white are now nearly the same gray.
            let step = blurred.get_pixel(x, y)[0].abs_diff(blurred.get_pixel(x.min(78) + 1, y)[0]);
            assert!(step < 20, "{step} at {x},{y}");
        } else {
            let v = if x % 2 == 0 { 0 } else { 255 };
            assert_eq!(p.0, [v, v, v, 255]);
            assert_eq!(blurred.get_pixel(x, y), p);
        }
    }
    // Nothing of a redacted area reaches the file, even under a blur.
    let mut other = stripes(0, 255);
    for y in 30..60 {
        for x in 40..80 {
            other.put_pixel(x, y, image::Rgba([9, 200, 77, 255]));
        }
    }
    let both = [
        drag(4),
        Shape {
            x: 20,
            y: 10,
            ..drag(3)
        },
    ];
    assert_eq!(render(stripes(0, 255), &both), render(other, &both));
}
#[test]
fn labels_keep_drawing_order_and_stay_under_redactions() {
    let doc = Document::new(image::RgbaImage::from_pixel(60, 40, image::Rgba([255; 4])));
    let shape = |kind, x, u| Shape {
        kind,
        x,
        y: 10,
        u,
        v: 20,
        color: 0x2068de,
        size: 20,
        text: 0,
    };
    let solid = |c| Some(([5, 5], image::RgbaImage::from_pixel(40, 20, image::Rgba(c))));
    let shapes = [shape(5, 5, 5), shape(1, 10, 30), shape(4, 35, 40)];
    let bytes = annotate(
        doc.clone(),
        &shapes,
        &[solid([200, 10, 20, 255]), None, None],
    )
    .unwrap();
    let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
    assert_eq!(result.get_pixel(4, 15).0, [255; 4]);
    assert_eq!(result.get_pixel(20, 15).0, [200, 10, 20, 255]);
    assert_eq!(result.get_pixel(10, 15).0, [0x20, 0x68, 0xde, 255]);
    assert_eq!(result.get_pixel(37, 15).0, [0, 0, 0, 255]);
    assert_eq!(result.get_pixel(44, 24).0, [200, 10, 20, 255]);
    assert_eq!(result.get_pixel(45, 25).0, [255; 4]);
    // Half transparent edges blend with the image.
    let bytes = annotate(doc.clone(), &shapes[..1], &[solid([0, 0, 0, 128])]).unwrap();
    let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
    assert!((126..=129).contains(&result.get_pixel(20, 15)[0]));
    assert!(annotate(doc, &shapes[..1], &[]).is_err());
}
