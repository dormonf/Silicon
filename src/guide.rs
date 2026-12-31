use base64::Engine;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
pub type Step = (PathBuf, String);
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn esc(s: &str) -> String {
    quick_xml::escape::escape(s).into_owned()
}
pub fn raster_for_studio(im: &image::RgbaImage) -> std::result::Result<Vec<u8>, String> {
    raster(&DynamicImage::ImageRgba8(im.clone()), ImageFormat::Png).map_err(|e| e.to_string())
}
fn raster(im: &DynamicImage, fmt: ImageFormat) -> Result<Vec<u8>> {
    let mut data = Cursor::new(Vec::new());
    im.write_to(&mut data, fmt)?;
    Ok(data.into_inner())
}
fn load(path: &Path) -> Result<DynamicImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(384 << 20);
    reader.limits(limits);
    Ok(reader.decode()?)
}
pub fn generate(steps: &[Step], title: &str, format: &str, ms: u32) -> Result<Vec<u8>> {
    if steps.is_empty() {
        return Err("Select an image first.".into());
    }
    match format {
        "html" => {
            let mut html=format!("<!doctype html><html lang=\"en\"><meta charset=\"UTF-8\"><meta name=viewport content=\"width=device-width\"><title>{0}</title><style>body{{max-width:900px;margin:3rem auto;padding:0 2rem;font:17px system-ui;color:#181b20}}img{{max-width:100%;border:1px solid #ddd}}article{{break-inside:avoid;margin-bottom:3em}}b{{color:#bf4400}}p{{white-space:pre-wrap}}</style><h1>{0}</h1>",esc(title));
            for (i, (file, caption)) in steps.iter().enumerate() {
                let data = raster(&load(file)?, ImageFormat::Png)?;
                html+=&format!("<article><p><b>{:02}</b> &nbsp; {}</p><img alt=\"Step {}\" src=\"data:image/png;base64,{}\"></article>",i+1,esc(caption),i+1,base64::engine::general_purpose::STANDARD.encode(data))
            }
            html.push_str("</html>");
            Ok(html.into_bytes())
        }
        "gif" => {
            use image::codecs::gif::{GifEncoder, Repeat};
            let (w, h) = load(&steps[0].0)?.thumbnail(1600, 1200).dimensions();
            let mut out = Vec::new();
            {
                let mut enc = GifEncoder::new_with_speed(&mut out, 15);
                enc.set_repeat(Repeat::Infinite)?;
                for (file, _) in steps {
                    let scaled = load(file)?.resize(w, h, image::imageops::FilterType::Triangle);
                    let mut frame = image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4]));
                    image::imageops::overlay(
                        &mut frame,
                        &scaled,
                        ((w - scaled.width()) / 2) as i64,
                        ((h - scaled.height()) / 2) as i64,
                    );
                    enc.encode_frame(image::Frame::from_parts(
                        frame,
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(ms.clamp(80, 30000), 1),
                    ))?
                }
            }
            Ok(out)
        }
        "docx" => word(steps, title),
        "pdf" => pdf(steps, title),
        _ => Err("Unsupported guide format.".into()),
    }
}
fn word(steps: &[Step], title: &str) -> Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let ns = "http://schemas.openxmlformats.org";
    zip.start_file("[Content_Types].xml", opts)?;
    write!(
        zip,
        r#"<Types xmlns="{ns}/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#
    )?;
    zip.start_file("_rels/.rels", opts)?;
    write!(
        zip,
        r#"<Relationships xmlns="{ns}/package/2006/relationships"><Relationship Id="rId1" Type="{ns}/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#
    )?;
    let mut rel = format!(r#"<Relationships xmlns="{ns}/package/2006/relationships">"#);
    let mut doc = format!(
        r#"<w:document xmlns:w="{ns}/wordprocessingml/2006/main" xmlns:r="{ns}/officeDocument/2006/relationships" xmlns:wp="{ns}/drawingml/2006/wordprocessingDrawing" xmlns:a="{ns}/drawingml/2006/main" xmlns:pic="{ns}/drawingml/2006/picture"><w:body>"#
    );
    for (idx, (path, caption)) in steps.iter().enumerate() {
        let i = idx + 1;
        let im = load(path)?;
        let s = (5_800_000. / im.width() as f64).min(7_000_000. / im.height() as f64);
        let (x, y) = (
            (im.width() as f64 * s) as u32,
            (im.height() as f64 * s) as u32,
        );
        zip.start_file(format!("word/media/{i}.png"), opts)?;
        zip.write_all(&raster(&im, ImageFormat::Png)?)?;
        rel += &format!(
            r#"<Relationship Id="rId{i}" Type="{ns}/officeDocument/2006/relationships/image" Target="media/{i}.png"/>"#
        );
        if idx > 0 {
            doc += r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
        }
        doc += &format!(
            r#"<w:p><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t>{}</w:t></w:r></w:p><w:p><w:r><w:t>{i:02}    {}</w:t></w:r></w:p>"#,
            esc(title),
            esc(caption)
        );
        doc += &format!(
            r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="{x}" cy="{y}"/><wp:docPr id="{i}" name="Step {i}"/><a:graphic><a:graphicData uri="{ns}/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{i}" name="Step {i}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId{i}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{x}" cy="{y}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        );
    }
    rel += "</Relationships>";
    doc += "</w:body></w:document>";
    zip.start_file("word/document.xml", opts)?;
    zip.write_all(doc.as_bytes())?;
    zip.start_file("word/_rels/document.xml.rels", opts)?;
    zip.write_all(rel.as_bytes())?;
    Ok(zip.finish()?.into_inner())
}
fn stream(props: &str, bytes: &[u8]) -> Vec<u8> {
    let mut v = format!("<< {props} /Length {} >>\nstream\n", bytes.len()).into_bytes();
    v.extend(bytes);
    v.extend(b"\nendstream");
    v
}
fn pdf(steps: &[Step], title: &str) -> Result<Vec<u8>> {
    let literal = |s: &str| {
        s.chars()
            .map(|c| {
                if c.is_ascii_graphic() || c == ' ' {
                    c
                } else {
                    '?'
                }
            })
            .collect::<String>()
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)")
    };
    let kids = (0..steps.len())
        .map(|i| format!("{} 0 R ", 4 + i * 3))
        .collect::<String>();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count {} /Kids [ {kids}] >>", steps.len()).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    for (i, (path, caption)) in steps.iter().enumerate() {
        let im = load(path)?;
        let file = raster(&DynamicImage::ImageRgb8(im.to_rgb8()), ImageFormat::Jpeg)?;
        let (w, h) = im.dimensions();
        let scale = (530. / w as f32).min(570. / h as f32);
        let (pw, ph) = (w as f32 * scale, h as f32 * scale);
        let pic = 5 + i * 3;
        let data = pic + 1;
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> /XObject << /Photo {pic} 0 R >> >> /Contents {data} 0 R >>").into_bytes());
        objects.push(stream(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"),&file));
        let mut content=format!("1 .39 .05 rg 41 750 36 5 re f 0.1 0.11 0.13 rg BT /F1 18 Tf 41 719 Td ({:02}  {}) Tj /F1 11 Tf 0 -24 Td ",i+1,literal(&title.chars().take(50).collect::<String>()));
        let chars: Vec<_> = caption.chars().collect();
        for line in chars.chunks(84).take(5) {
            content += &format!(
                "({}) Tj 0 -15 Td ",
                literal(&line.iter().collect::<String>())
            )
        }
        content += &format!(
            "ET q {pw:.2} 0 0 {ph:.2} {:.2} {:.2} cm /Photo Do Q",
            (612. - pw) / 2.,
            610. - ph
        );
        objects.push(stream("", content.as_bytes()));
    }
    let mut out = b"%PDF-1.4\n%\xFF\xFF\xFE\xFE\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        writeln!(out, "{} 0 obj", i + 1)?;
        out.extend(obj);
        out.extend(b"\nendobj\n")
    }
    let pos = out.len();
    writeln!(out, "xref\n0 {}\n0000000000 65535 f ", objects.len() + 1)?;
    for o in offsets {
        writeln!(out, "{o:010} 00000 n ")?
    }
    writeln!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{pos}\n%%EOF",
        objects.len() + 1
    )?;
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_guide_formats() {
        let path = std::env::temp_dir().join(format!("silicon-guide-{}.png", std::process::id()));
        image::RgbImage::from_pixel(80, 50, image::Rgb([255, 100, 13]))
            .save(&path)
            .unwrap();
        let pages = vec![
            (path.clone(), "<demo>".into()),
            (path.clone(), "second".into()),
        ];
        let word = generate(&pages, "A & B", "docx", 100).unwrap();
        let mut z = zip::ZipArchive::new(Cursor::new(word)).unwrap();
        assert!(z.by_name("word/media/2.png").is_ok());
        let html = String::from_utf8(generate(&pages, "test", "html", 100).unwrap()).unwrap();
        assert!(html.contains("&lt;demo&gt;"));
        let pdf = generate(&pages, "guide", "pdf", 100).unwrap();
        assert!(pdf.starts_with(b"%PDF") && pdf.ends_with(b"%%EOF\n"));
        let gif = generate(&pages, "guide", "gif", 300).unwrap();
        assert!(image::load_from_memory(&gif).is_ok());
        let _ = std::fs::remove_file(path);
    }
}
