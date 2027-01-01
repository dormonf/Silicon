use crate::{
    document::{self, Document, Mark, Tool},
    render,
};
use std::{
    ffi::{c_char, CStr},
    path::Path,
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
}

fn annotate(mut doc: Document, shapes: &[Shape]) -> Result<Vec<u8>, String> {
    let [w, h] = doc.state.output;
    for s in shapes {
        let tool = match s.kind {
            0 => Tool::Arrow,
            1 => Tool::Box,
            2 => Tool::Oval,
            _ => return Err("Unknown tool".into()),
        };
        if [s.x, s.u].iter().any(|&x| x < 0 || x >= w as i32)
            || [s.y, s.v].iter().any(|&y| y < 0 || y >= h as i32)
        {
            return Err("Outside image".into());
        }
        doc.state.layers.push(Mark {
            tool,
            a: [s.x, s.y],
            b: [s.u, s.v],
            color: [255, 80, 24],
            weight: 4,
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

// AppKit copies the PNG synchronously before the Rust buffer is released.
#[no_mangle]
unsafe extern "C" fn silicon_render(
    source: *const c_char,
    items: *const Shape,
    count: usize,
    receive: extern "C" fn(*const u8, usize),
) {
    if count > 4096 || count == 0 {
        return;
    }
    let Ok(path) = CStr::from_ptr(source).to_str() else {
        return;
    };
    let Ok(image) = document::load_image(Path::new(path)) else {
        return;
    };
    if let Ok(data) = annotate(
        Document::new(image),
        std::slice::from_raw_parts(items, count),
    ) {
        receive(data.as_ptr(), data.len())
    }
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
