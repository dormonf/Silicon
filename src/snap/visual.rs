//! Fallback for windows that draw their own panes and expose no useful controls.
//! Sample complete scanlines at a few points on the other axis. This preserves
//! single-pixel separators without interpreting every glyph in the screenshot.
use super::{contains, Rect};

const MAX_READS: usize = 288_000;
const MAX_DEPTH: usize = 4;
const MAX_PARTS: usize = 80;

#[derive(Default)]
pub(crate) struct Layout {
    // A parent precedes its children and siblings never overlap. Only the
    // rectangles are kept for the lifetime of the hover target.
    parts: Vec<Rect>,
}

impl Layout {
    pub(crate) fn scan(client: Rect, dpi: i32, mut pixel: impl FnMut(i32, i32) -> [u8; 4]) -> Self {
        let mut result = Self::default();
        if client.w < 96
            || client.h < 64
            || client.x.checked_add(client.w).is_none()
            || client.y.checked_add(client.h).is_none()
        {
            return result;
        }
        let samples = (MAX_READS / (client.w as usize + client.h as usize)).min(63);
        // An exceptionally wide virtual window cannot be sampled reliably
        // within the capture budget. Leave it to native controls and manual drag.
        if samples < 12 {
            return result;
        }
        let dip = |n: i32| (n * dpi.clamp(96, 384) + 48) / 96;
        let x = Axis::scan(client.w, client.h, samples, dip(5), |x, y| {
            pixel(client.x + x, client.y + y)
        });
        let y = Axis::scan(client.h, client.w, samples, dip(5), |y, x| {
            pixel(client.x + x, client.y + y)
        });
        result.split(
            Rect {
                x: 0,
                y: 0,
                w: client.w,
                h: client.h,
            },
            &x,
            &y,
            [dip(32), dip(17)],
            0,
        );
        for part in &mut result.parts {
            part.x += client.x;
            part.y += client.y;
        }
        result
    }

    pub(crate) fn at(&self, point: (i32, i32)) -> Vec<Rect> {
        self.parts
            .iter()
            .rev()
            .copied()
            .filter(|r| contains(*r, point))
            .take(MAX_DEPTH)
            .collect()
    }

    fn split(&mut self, r: Rect, x: &Axis, y: &Axis, min: [i32; 2], depth: usize) {
        if depth == MAX_DEPTH || self.parts.len() >= MAX_PARTS {
            return;
        }
        let cols = x.divisions(r.x, r.w, r.y, r.h, min[0]);
        let rows = y.divisions(r.y, r.h, r.x, r.w, min[1]);
        // A header often spans the full width, while a sidebar stops at the
        // header. Cut along the most continuous seam and reconsider the other
        // direction inside each piece, never extending a seam through a pane.
        let by_column = (cols.confidence, r.h) > (rows.confidence, r.w);
        let (divisions, start, span) = if by_column {
            (cols, r.x, r.w)
        } else {
            (rows, r.y, r.h)
        };
        if divisions.seams.is_empty() || self.parts.len() + divisions.seams.len() + 1 > MAX_PARTS {
            return;
        }
        let first = self.parts.len();
        let mut pos = start;
        for (edge, next) in divisions
            .seams
            .into_iter()
            .chain([(start + span, start + span)])
        {
            let part = if by_column {
                Rect {
                    x: pos,
                    w: edge - pos,
                    ..r
                }
            } else {
                Rect {
                    y: pos,
                    h: edge - pos,
                    ..r
                }
            };
            self.parts.push(part);
            pos = next;
        }
        let end = self.parts.len();
        for index in first..end {
            self.split(self.parts[index], x, y, min, depth + 1);
        }
    }
}

#[derive(Clone, Copy)]
struct Seam {
    first: i32,
    last: i32,
    // Bit i is set if the i-th scanline crossed this boundary.
    lanes: u64,
}

struct Axis {
    lanes: Vec<i32>,
    seams: Vec<Seam>,
}

#[derive(Default)]
struct Divisions {
    confidence: u32,
    seams: Vec<(i32, i32)>,
}

fn contrast(a: [u8; 4], b: [u8; 4]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}

impl Axis {
    fn scan(
        length: i32,
        cross: i32,
        samples: usize,
        max_rule: i32,
        mut pixel: impl FnMut(i32, i32) -> [u8; 4],
    ) -> Self {
        let mut lanes = Vec::with_capacity(samples);
        let mut support = vec![0u64; length as usize];
        let mut line = Vec::with_capacity(length as usize);
        for i in 0..samples {
            // Vary the phase within each strip. Uniformly spaced samples
            // can all land on the same stroke of a repeated editor line.
            // Keep the lanes ordered and the original fixed read budget.
            let phase = (i * 37 + 29) % 61 + 2;
            let at = (((64 * i + phase) as i64 * i64::from(cross)) / (64 * samples) as i64) as i32;
            lanes.push(at);
            line.clear();
            line.extend((0..length).map(|k| pixel(k, at)));
            for k in 3..line.len() - 2 {
                let (before, after) = (line[k - 1], line[k]);
                if contrast(before, after) < 10 {
                    continue;
                }
                // Check both shoulders. A repeated word can expose a strong,
                // straight edge at one end but not a second flat surface.
                // Preserve narrow splitters by looking across the rule too.
                let left_flat =
                    contrast(before, line[k - 2]) <= 3 && contrast(before, line[k - 3]) <= 3;
                let right_flat =
                    contrast(after, line[k + 1]) <= 3 && contrast(after, line[k + 2]) <= 3;
                if left_flat && right_flat {
                    support[k] |= 1 << i;
                    continue;
                }
                let width = max_rule as usize;
                let narrow = (left_flat
                    && (1..=width.min(line.len() - k - 3)).any(|d| {
                        let back = line[k + d];
                        contrast(line[k + d - 1], back) >= 10
                            && contrast(back, line[k + d + 1]) <= 3
                            && contrast(back, line[k + d + 2]) <= 3
                    }))
                    || (right_flat
                        && (1..=width.min(k - 3)).any(|d| {
                            let back = line[k - d - 1];
                            contrast(back, line[k - d]) >= 10
                                && contrast(back, line[k - d - 2]) <= 3
                                && contrast(back, line[k - d - 3]) <= 3
                        }));
                if narrow {
                    support[k] |= 1 << i;
                }
            }
        }
        let mut seams: Vec<Seam> = Vec::new();
        for (k, lanes) in support.into_iter().enumerate() {
            if lanes.count_ones() < 5 {
                continue;
            }
            let k = k as i32;
            if let Some(prev) = seams.last_mut() {
                // Collapse both edges of a rule. The rule itself belongs to
                // neither adjacent pane. An ordinary color step has zero width.
                let common = (prev.lanes & lanes).count_ones();
                if k - prev.first <= max_rule
                    && common * 4 >= 3 * prev.lanes.count_ones().max(lanes.count_ones())
                {
                    prev.last = k;
                    prev.lanes |= lanes;
                    continue;
                }
            }
            seams.push(Seam {
                first: k,
                last: k,
                lanes,
            });
        }
        Self { lanes, seams }
    }

    fn divisions(&self, start: i32, span: i32, cross: i32, width: i32, min: i32) -> Divisions {
        let begin = self.lanes.partition_point(|&p| p < cross);
        let end = self.lanes.partition_point(|&p| p < cross + width);
        let n = (end - begin) as u32;
        if n < 5 || span < min * 2 {
            return Divisions::default();
        }
        let mask = ((1u64 << end) - 1) ^ ((1u64 << begin) - 1);
        let mut cuts = Vec::new();
        for &seam in &self.seams {
            if seam.first <= start || seam.last >= start + span {
                continue;
            }
            let votes = (seam.lanes & mask).count_ones();
            if votes >= 5 && votes * 8 >= n * 7 {
                cuts.push((seam, votes));
            }
        }
        if cuts.is_empty() {
            return Divisions::default();
        }
        // Discard repeating table rows, grid lines, aligned text columns and
        // patterned backgrounds. Keep unrelated header and sidebar boundaries.
        let mut repeated = vec![false; cuts.len()];
        for (i, four) in cuts.windows(4).enumerate() {
            let gap = four[1].0.first - four[0].0.first;
            if four.windows(2).all(|p| {
                let step = p[1].0.first - p[0].0.first;
                (step - gap).abs() <= (gap / 20).max(2)
            }) {
                repeated[i..i + 4].fill(true);
            }
        }
        let valid = cuts
            .iter()
            .zip(&repeated)
            .filter_map(|(&(seam, votes), &grid)| {
                (!grid && seam.first - start >= min && start + span - seam.last >= min)
                    .then_some((seam, votes))
            });
        let Some(best) = valid.clone().map(|(_, votes)| votes).max() else {
            return Divisions::default();
        };
        let mut result = Divisions::default();
        let mut last = start;
        for (seam, votes) in valid {
            // Keep a strong separator partly occluded by controls even if
            // another unrelated edge elsewhere has unanimous support.
            if votes + n / 12 < best || seam.first - last < min {
                continue;
            }
            result.seams.push((seam.first, seam.last));
            if result.seams.len() > 8 {
                return Divisions::default();
            }
            last = seam.last;
        }
        result.confidence = best * 1000 / n;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn custom_editor_header_sidebar_terminal_and_footer_are_nested() {
        let client = r(-1440, -120, 1200, 900);
        let layout = Layout::scan(client, 144, |x, y| {
            let (x, y) = (x - client.x, y - client.y);
            let gray = if y < 75 {
                90
            } else if y >= 864 {
                100
            } else if x < 270 {
                46
            } else if y < 624 {
                25
            } else {
                64
            };
            [gray, gray, gray, 255]
        });
        assert_eq!(layout.at((-1370, -90)), [r(-1440, -120, 1200, 75)]);
        assert_eq!(layout.at((-1380, 755)), [r(-1440, 744, 1200, 36)]);
        assert_eq!(layout.at((-1250, 640))[0], r(-1440, -45, 270, 789));
        assert_eq!(
            layout.at((-800, 670)),
            [
                r(-1170, 504, 930, 240),
                r(-1170, -45, 930, 789),
                r(-1440, -45, 1200, 789),
            ]
        );
        assert_eq!(layout.at((-960, 33))[0], r(-1170, -45, 930, 549));
        assert!(layout.at((-240, 33)).is_empty());
    }

    #[test]
    fn thin_splitter_between_equal_backgrounds_stays_outside_both_panes() {
        let client = r(50, 30, 1100, 700);
        let layout = Layout::scan(client, 96, |x, _| {
            let c = if (348..350).contains(&x) { 185 } else { 239 };
            [c, c, c, 255]
        });
        assert_eq!(layout.at((114, 210)), [r(50, 30, 298, 700)]);
        assert_eq!(layout.at((350, 210)), [r(350, 30, 800, 700)]);
        assert!(layout.at((349, 210)).is_empty());
    }

    #[test]
    fn repeated_text_at_the_sampling_pitch_is_not_a_vertical_divider() {
        let client = r(0, 0, 1024, 720);
        let layout = Layout::scan(client, 96, |x, y| {
            let c = if x < 308 {
                45
            } else if (386..389).contains(&x) && (3..12).contains(&(y % 15)) {
                20
            } else {
                212
            };
            [c, c, c, 255]
        });
        assert_eq!(layout.at((660, 320)), [r(308, 0, 716, 720)]);
    }

    #[test]
    fn noise_text_grids_and_solid_background_are_not_layouts() {
        let client = r(0, 0, 1200, 800);
        for style in 0..4 {
            let layout = Layout::scan(client, 96, |x, y| {
                let c = match style {
                    0 => 126,
                    1 if x % 100 == 0 || y % 40 == 0 => 0,
                    2 if y % 28 < 11 && (x + y * 31) % 16 < 6 => 48,
                    3 => ((x * 37 + y * 155 + x * y) % 251) as u8,
                    _ => 240,
                };
                [c, c, c, 255]
            });
            assert!(layout.parts.is_empty(), "false region in style {style}");
        }
    }

    #[test]
    fn a_large_client_has_a_fixed_read_budget_and_hover_does_not_rescan() {
        let mut calls = 0;
        let client = r(-7680, 100, 7680, 4320);
        let layout = Layout::scan(client, 192, |x, y| {
            assert!(contains(client, (x, y)));
            calls += 1;
            if x < -6200 {
                [17, 44, 98, 255]
            } else {
                [17, 44, 150, 255]
            }
        });
        assert_eq!(layout.at((-6799, 200)), [r(-7680, 100, 1480, 4320)]);
        assert_eq!(layout.at((-141, 200)), [r(-6200, 100, 6200, 4320)]);
        assert!(calls <= MAX_READS);
    }
}
