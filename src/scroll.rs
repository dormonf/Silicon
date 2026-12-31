//! Scrolling capture. Matching and composition neither access the desktop nor
//! require Win32. Run the standalone tests on Linux with rustc --test --edition
//! 2021 src/scroll.rs (or run cargo test as part of the Windows application).
#[cfg(windows)]
use crate::capture::{Frame, Rect};
#[cfg(windows)]
#[path = "scroll/native.rs"]
mod native;

// A host-independent fixture for standalone tests of the pixel engine.
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
#[cfg(not(windows))]
pub struct Frame {
    pub rect: Rect,
    pub bgra: Vec<u8>,
}

pub fn scroll(rect: Rect, manual: bool, horizontal: bool) -> Result<Option<Frame>, String> {
    validate(rect, horizontal)?;
    #[cfg(windows)]
    return native::run(rect, manual, horizontal);
    #[cfg(not(windows))]
    {
        let _ = manual;
        Err("Live scrolling capture requires Windows.".into())
    }
}

const MAX_PX: usize = 48_000_000;
const MAX_LENGTH: usize = 30_000;
const MAX_SCROLLS: usize = 48;

fn dimensions(rect: Rect, horizontal: bool) -> (usize, usize) {
    let (w, h) = (rect.w.max(0) as usize, rect.h.max(0) as usize);
    if horizontal {
        (w, h)
    } else {
        (h, w)
    }
}

fn validate(rect: Rect, horizontal: bool) -> Result<(), String> {
    let (length, cross) = dimensions(rect, horizontal);
    if length < 100 || cross < 32 {
        return Err(
            "Select a larger area inside the scrolling content. Leave out the scrollbar.".into(),
        );
    }
    if rect.x.checked_add(rect.w).is_none()
        || rect.y.checked_add(rect.h).is_none()
        || length >= MAX_LENGTH.min(MAX_PX / cross)
    {
        return Err("The selection is too large for scrolling capture.".into());
    }
    Ok(())
}

struct Samples {
    pitch: usize,
    length: usize,
    pixels: Vec<u32>,
}

impl Samples {
    // Keep full resolution along the scroll axis. The cross-axis reads are
    // evenly spaced inside the region so neither outer edge is privileged.
    fn read(frame: &Frame, horizontal: bool) -> Result<Self, String> {
        let (length, cross) = dimensions(frame.rect, horizontal);
        if length.checked_mul(cross).and_then(|n| n.checked_mul(4)) != Some(frame.bgra.len()) {
            return Err("Scrolling capture returned an incomplete frame.".into());
        }
        let width = frame.rect.w as usize;
        let pitch = cross.min(112);
        let mut pixels = Vec::with_capacity(pitch * length);
        let offsets: Vec<usize> = (0..pitch)
            .map(|i| (2 * i + 1) * cross / (2 * pitch))
            .map(|i| if horizontal { i * width } else { i })
            .collect();
        let step = if horizontal { 1 } else { width };
        for y in 0..length {
            for offset in &offsets {
                let j = 4 * (y * step + offset);
                let p = &frame.bgra[j..j + 3];
                pixels.push(u32::from_le_bytes([p[0], p[1], p[2], 0]));
            }
        }
        Ok(Self {
            pitch,
            length,
            pixels,
        })
    }
}

#[inline]
fn difference(a: u32, b: u32) -> u32 {
    if a == b {
        return 0;
    }
    let delta = (a & 255).abs_diff(b & 255)
        + ((a >> 8) & 255).abs_diff((b >> 8) & 255)
        + (a >> 16).abs_diff(b >> 16);
    if delta <= 8 {
        0
    } else {
        delta.min(180)
    }
}

// How much of the actual movement would this shift explain? Unchanged
// backgrounds and fixed UI are excluded from the evidence for a translation.
fn similarity(
    a: &Samples,
    b: &Samples,
    start: usize,
    end: usize,
    shift: usize,
    density: usize,
) -> f64 {
    let step = ((end - start - shift) / density).max(1);
    let stride = if density < 100 { 3 } else { 1 };
    let (mut aligned, mut raw, mut evidence) = (0_u64, 0_u64, 0);
    let delta = shift * a.pitch;
    for y in (start + step / 2..end - shift).step_by(step) {
        let base = y * a.pitch;
        for j in (base + y % stride..base + a.pitch).step_by(stride) {
            let d = difference(a.pixels[j], b.pixels[j])
                + difference(a.pixels[j + delta], b.pixels[j + delta]);
            if d <= 8 {
                continue;
            }
            raw += d as u64;
            aligned += difference(a.pixels[j + delta], b.pixels[j]) as u64;
            evidence += 1;
        }
    }
    if evidence < 6 || raw < 200 {
        return -1.;
    }
    1. - 2. * aligned as f64 / raw as f64 - 0.055 * shift as f64 / a.length as f64
}

#[derive(Debug, PartialEq, Eq)]
enum Overlap {
    Same,
    Uncertain,
    Found { shift: usize, seam: usize },
}

fn compare(a: &Samples, b: &Samples, used: usize) -> Overlap {
    let w = a.pitch;
    let (mut start, mut end, mut changed) = (a.length, 0, 0);
    for y in 0..a.length {
        let mut hits = 0;
        for j in y * w..(y + 1) * w {
            if difference(a.pixels[j], b.pixels[j]) > 16 {
                hits += 1;
                if hits >= (w / 55).max(1) {
                    start = start.min(y);
                    end = y + 1;
                    changed += 1;
                    break;
                }
            }
        }
    }
    if changed < 3 {
        return Overlap::Same;
    }
    let span = end - start;
    let limit = span.saturating_sub(20).min(a.length * 87 / 100);
    let mut candidates = Vec::new();
    for shift in 1..=limit {
        let score = similarity(a, b, start, end, shift, 58);
        if score > 0.16 {
            candidates.push((score, shift));
        }
    }
    candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let (mut shift, mut best) = (0, 0.55);
    let mut perfect = 0;
    for &(_, d) in candidates.iter().take(12) {
        let score = similarity(a, b, start, end, d, 240);
        // Repeating rows with two perfect offsets have no trustworthy join.
        if score + 0.055 * d as f64 / a.length as f64 > 0.99999 {
            perfect += 1;
        }
        if score > best {
            best = score;
            shift = d;
        }
    }
    if shift == 0 || perfect > 1 {
        return Overlap::Uncertain;
    }
    // Search the inner half of the overlap for a quiet five-row seam. Keep
    // each seam strictly after the prefix already committed by the last pair.
    let mid = (start + end - 1 - shift) / 2;
    let radius = (span - shift) / 4;
    let low = (mid - radius).max((used + 1).saturating_sub(shift));
    let high = mid + radius;
    let seam = (low..=high).min_by_key(|&y| {
        let mut error = y.abs_diff(mid) * 6;
        for j in (y - 2) * w..(y + 3) * w {
            error += difference(a.pixels[j + shift * w], b.pixels[j]) as usize;
        }
        error
    });
    match seam {
        Some(seam) => Overlap::Found { shift, seam },
        None => Overlap::Uncertain,
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Progress {
    Unchanged,
    NoOverlap,
    Limit,
    Added(usize),
}

struct Piece {
    length: usize,
    pixels: Vec<u8>,
}

struct Stitcher {
    last: Frame,
    samples: Samples,
    horizontal: bool,
    pieces: Vec<Piece>,
    start: usize,
    total: usize,
    max_length: usize,
}

fn bytes(n: usize) -> Result<Vec<u8>, String> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(n)
        .map_err(|_| "Not enough memory for the scrolling capture.".to_string())?;
    Ok(buffer)
}

impl Stitcher {
    fn new(frame: Frame, horizontal: bool) -> Result<Self, String> {
        validate(frame.rect, horizontal)?;
        let (total, cross) = dimensions(frame.rect, horizontal);
        let samples = Samples::read(&frame, horizontal)?;
        Ok(Self {
            last: frame,
            samples,
            horizontal,
            pieces: vec![],
            start: 0,
            total,
            max_length: MAX_LENGTH.min(MAX_PX / cross),
        })
    }

    // Commit only the rows/columns that will survive the join. No transposed
    // screen bitmap or full-screen copy of every scroll is retained.
    fn add(&mut self, frame: Frame) -> Result<Progress, String> {
        if self.last.rect != frame.rect {
            return Err("The selected area changed during capture.".into());
        }
        if self.pieces.len() >= MAX_SCROLLS {
            return Ok(Progress::Limit);
        }
        let after = Samples::read(&frame, self.horizontal)?;
        let (shift, seam) = match compare(&self.samples, &after, self.start) {
            Overlap::Same => return Ok(Progress::Unchanged),
            Overlap::Uncertain => return Ok(Progress::NoOverlap),
            Overlap::Found { shift, seam } => (shift, seam),
        };
        if self.total + shift > self.max_length {
            return Ok(Progress::Limit);
        }
        let end = seam + shift;
        let length = end - self.start;
        let (_, cross) = dimensions(frame.rect, self.horizontal);
        let mut pixels = bytes(length * cross * 4)?;
        let stride = frame.rect.w as usize * 4;
        if self.horizontal {
            for row in self.last.bgra.chunks_exact(stride) {
                pixels.extend_from_slice(&row[self.start * 4..end * 4]);
            }
        } else {
            pixels.extend_from_slice(&self.last.bgra[self.start * stride..end * stride]);
        }
        self.pieces.push(Piece { length, pixels });
        self.samples = after;
        self.last = frame;
        self.total += shift;
        self.start = seam;
        Ok(Progress::Added(shift))
    }

    fn finish(self) -> Result<Frame, String> {
        let mut rect = self.last.rect;
        let (_, cross) = dimensions(rect, self.horizontal);
        let mut bgra = bytes(cross * self.total * 4)?;
        let stride = rect.w as usize * 4;
        if self.horizontal {
            rect.w = self.total as i32;
            for (y, row) in self.last.bgra.chunks_exact(stride).enumerate() {
                for piece in &self.pieces {
                    let n = piece.length * 4;
                    bgra.extend_from_slice(&piece.pixels[y * n..(y + 1) * n]);
                }
                bgra.extend_from_slice(&row[self.start * 4..]);
            }
        } else {
            rect.h = self.total as i32;
            for piece in self.pieces {
                bgra.extend_from_slice(&piece.pixels);
            }
            bgra.extend_from_slice(&self.last.bgra[self.start * stride..]);
        }
        debug_assert_eq!(bgra.len(), cross * self.total * 4);
        Ok(Frame { rect, bgra })
    }
}

#[cfg(test)]
#[path = "scroll/tests.rs"]
mod tests;
