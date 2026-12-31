use super::*;

#[derive(Clone, Copy)]
enum Pattern {
    Grid,
    Text,
    Stripes,
    Periodic,
}

fn sample(pattern: Pattern, x: usize, y: usize) -> [u8; 4] {
    fn mix(n: usize) -> u32 {
        let mut a = n as u32;
        a = (a ^ (a >> 15)).wrapping_mul(0x85ebca6b);
        a = (a ^ (a >> 13)).wrapping_mul(0xc2b2ae35);
        a ^ (a >> 16)
    }
    let v = match pattern {
        Pattern::Grid => mix(x * 3 + y * 100_003),
        Pattern::Stripes => mix(y),
        Pattern::Periodic => mix(y % 21),
        Pattern::Text => {
            // Uneven lines of block lettering on paper with a blank margin.
            let line = y / 23;
            if y % 23 < 5
                || y % 23 > 17
                || x < 8
                || x > 45 + (mix(line) % 245) as usize
                || x % 8 == 7
                || mix((x / 3) * 53 + line * 737 + y) % 3 == 0
            {
                0xff_ffff
            } else {
                0x2d3231
            }
        }
    };
    let [b, g, r, _] = v.to_le_bytes();
    [b, g, r, 255]
}

fn fixture(
    horizontal: bool,
    length: usize,
    cross: usize,
    offset: usize,
    header: usize,
    footer: usize,
    pattern: Pattern,
) -> Frame {
    let (w, h) = if horizontal {
        (length, cross)
    } else {
        (cross, length)
    };
    let rect = Rect {
        x: -813,
        y: 27,
        w: w as i32,
        h: h as i32,
    };
    let mut bgra = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = if horizontal { (y, x) } else { (x, y) };
            let pixel = if v < header {
                [41, 57, 98, 255]
            } else if v >= length - footer {
                [200, 110, 2, 255]
            } else {
                sample(pattern, u, v + offset)
            };
            bgra.extend_from_slice(&pixel);
        }
    }
    Frame { rect, bgra }
}

fn sequence(
    horizontal: bool,
    length: usize,
    header: usize,
    footer: usize,
    pattern: Pattern,
    offsets: &[usize],
) {
    let frame = |offset| fixture(horizontal, length, 167, offset, header, footer, pattern);
    let mut s = Stitcher::new(frame(0), horizontal).unwrap();
    let mut origin = 0;
    for &offset in offsets {
        assert_eq!(
            s.add(frame(offset)).unwrap(),
            Progress::Added(offset - origin),
            "offset {offset}, length {length}"
        );
        assert!(s.start >= header);
        assert!(s.start + offset - origin <= length - footer);
        origin = offset;
    }
    let actual = s.finish().unwrap();
    let expected = fixture(horizontal, length + origin, 167, 0, header, footer, pattern);
    assert_eq!(actual.rect, expected.rect);
    assert_eq!(actual.bgra.len(), expected.bgra.len());
    assert!(
        actual.bgra == expected.bgra,
        "a seam lost, duplicated or rotated pixels"
    );
}

#[test]
fn both_axes_keep_every_pixel_with_sticky_ui_and_short_final_scroll() {
    for horizontal in [false, true] {
        sequence(
            horizontal,
            900,
            59,
            32,
            Pattern::Text,
            &[114, 482, 850, 1218, 1225],
        );
        sequence(horizontal, 391, 20, 34, Pattern::Grid, &[98, 165, 300, 301]);
    }
}

#[test]
fn tall_frames_small_shifts_and_large_overlaps() {
    sequence(false, 700, 0, 0, Pattern::Text, &[3]);
    sequence(false, 1080, 80, 61, Pattern::Text, &[583]);
    sequence(false, 2160, 105, 86, Pattern::Text, &[704]);
    sequence(false, 1920, 155, 51, Pattern::Stripes, &[831]);
    sequence(true, 230, 0, 0, Pattern::Stripes, &[131]);
}

#[test]
fn unchanged_or_unrelated_frames_do_not_poison_manual_retry() {
    let frame = |offset| fixture(false, 330, 113, offset, 33, 17, Pattern::Grid);
    let mut s = Stitcher::new(frame(0), false).unwrap();
    let mut jitter = frame(0);
    for p in jitter.bgra.chunks_exact_mut(4) {
        p[0] = p[0].saturating_add(3);
        p[3] = 0;
    }
    assert_eq!(s.add(jitter).unwrap(), Progress::Unchanged);
    assert_eq!(s.add(frame(2700)).unwrap(), Progress::NoOverlap);
    assert_eq!(s.add(frame(162)).unwrap(), Progress::Added(162));
    assert_eq!(s.add(frame(32)).unwrap(), Progress::NoOverlap);
    assert_eq!(s.add(frame(182)).unwrap(), Progress::Added(20));
    assert_eq!(s.pieces.len(), 2);
    assert!(s.finish().unwrap().bgra == fixture(false, 512, 113, 0, 33, 17, Pattern::Grid).bgra);
}

#[test]
fn ambiguous_patterns_are_rejected() {
    let make = |offset| fixture(false, 320, 92, offset, 0, 0, Pattern::Periodic);
    let mut s = Stitcher::new(make(0), false).unwrap();
    assert_eq!(s.add(make(47)).unwrap(), Progress::NoOverlap);
}

#[test]
fn an_isolated_animation_does_not_hide_a_valid_overlap() {
    let make = |offset| fixture(false, 630, 240, offset, 68, 27, Pattern::Grid);
    let mut stitcher = Stitcher::new(make(0), false).unwrap();
    let mut next = make(130);
    // Animate a small badge exactly at the midline of the expected overlap.
    for y in 267..275 {
        for x in 5..37 {
            let i = (y * 240 + x) * 4;
            next.bgra[i..i + 4].copy_from_slice(&[0, 100, 255, 255]);
        }
    }
    assert_eq!(stitcher.add(next).unwrap(), Progress::Added(130));
    assert!(!(265..277).contains(&stitcher.start));
    assert_eq!(stitcher.finish().unwrap().rect.h, 760);
}

#[test]
fn forty_eight_scrolls_are_allowed_but_not_a_forty_ninth() {
    let make = |offset| fixture(true, 100, 32, offset, 8, 5, Pattern::Grid);
    let mut s = Stitcher::new(make(0), true).unwrap();
    for i in 1..=MAX_SCROLLS {
        assert_eq!(s.add(make(25 * i)).unwrap(), Progress::Added(25));
    }
    assert_eq!(
        s.add(make(25 * (MAX_SCROLLS + 1))).unwrap(),
        Progress::Limit
    );
    let output = s.finish().unwrap();
    assert!(output.bgra == fixture(true, 100 + 25 * MAX_SCROLLS, 32, 0, 8, 5, Pattern::Grid).bgra);
}

#[test]
fn invalid_selections_buffers_and_limits_are_safe() {
    let bad = |w, h| validate(Rect { x: 0, y: 0, w, h }, false);
    assert!(bad(32, 100).is_ok());
    for (w, h) in [
        (0, 0),
        (-32, 140),
        (100, -1),
        (100, 99),
        (31, 500),
        (120, 30000),
        (10000, 5000),
    ] {
        assert!(bad(w, h).is_err());
    }
    let make = |offset| fixture(false, 140, 32, offset, 0, 0, Pattern::Grid);
    let mut broken = make(0);
    broken.bgra.pop();
    assert!(Stitcher::new(broken, false).is_err());
    let mut s = Stitcher::new(make(0), false).unwrap();
    let mut moved = make(13);
    moved.rect.x += 1;
    assert!(s.add(moved).is_err());
    s.max_length = 165;
    assert_eq!(s.add(make(31)).unwrap(), Progress::Limit);
    assert_eq!(s.add(make(25)).unwrap(), Progress::Added(25));
    assert_eq!(s.add(make(26)).unwrap(), Progress::Limit);
    assert_eq!(s.finish().unwrap().rect.h, 165);
}
