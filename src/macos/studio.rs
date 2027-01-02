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
}

fn annotate(mut doc: Document, shapes: &[Shape]) -> Result<Vec<u8>, String> {
    let [w, h] = doc.state.output;
    for s in shapes {
        let tool = match s.kind {
            0 => Tool::Arrow,
            1 => Tool::Box,
            2 => Tool::Oval,
            3 => Tool::Blur,
            4 => Tool::Redact,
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
            stamp: None,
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
/// `pixels` must hold `width * height * 4` bytes and `items` must hold `count` shapes.
#[no_mangle]
unsafe extern "C" fn silicon_render_pixels(
    pixels: *const u8,
    width: u32,
    height: u32,
    items: *const Shape,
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
    if let Ok(data) = annotate(Document::new(image), shapes) {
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
    let bytes = annotate(Document::new(image.clone()), &[]).unwrap();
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
    };
    for kind in 0..3 {
        shape.kind = kind;
        let bytes = annotate(doc.clone(), &[shape]).unwrap();
        let result = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(result.dimensions(), (100, 80));
        assert!(result.pixels().any(|p| p[3] > 0));
        assert_eq!(result.get_pixel(0, 79)[3], 0);
    }
    assert!(annotate(doc.clone(), &[Shape { kind: 5, ..shape }]).is_err());
    assert!(annotate(doc, &[Shape { x: -1, ..shape }]).is_err());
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
    };
    let bytes = annotate(doc, &[line(5, 0x2068de), line(35, 0x1b9d63)]).unwrap();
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
    };
    let render = |image, shapes: &[Shape]| {
        let bytes = annotate(Document::new(image), shapes).unwrap();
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
