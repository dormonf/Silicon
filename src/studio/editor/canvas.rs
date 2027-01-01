use super::*;
use egui::{
    pos2, vec2, Align2, CursorIcon, FontId, Key, PointerButton, Rect, Sense, Shape, Stroke,
    StrokeKind,
};

struct View {
    bounds: Rect,
    crop: [u32; 4],
}
impl View {
    fn image(&self, p: Pos2) -> Pt {
        let [x, y, w, h] = self.crop;
        let u = ((p.x - self.bounds.left()) / self.bounds.width()).clamp(0., 1.);
        let v = ((p.y - self.bounds.top()) / self.bounds.height()).clamp(0., 1.);
        [
            x as i32 + (u * w as f32).round() as i32,
            y as i32 + (v * h as f32).round() as i32,
        ]
    }
    fn screen(&self, p: Pt) -> Pos2 {
        let [x, y, w, h] = self.crop;
        self.bounds.min
            + vec2(
                (p[0] - x as i32) as f32 * self.bounds.width() / w as f32,
                (p[1] - y as i32) as f32 * self.bounds.height() / h as f32,
            )
    }
    fn box_rect(&self, b: [i32; 4]) -> Rect {
        Rect::from_two_pos(self.screen([b[0], b[1]]), self.screen([b[2], b[3]]))
    }
    fn selection(&self, p: &egui::Painter, m: &Mark) {
        let r = self.box_rect(m.bounds()).expand(3.);
        p.rect_stroke(r, 1, Stroke::new(3., WHITE), StrokeKind::Middle);
        p.rect_stroke(r, 1, Stroke::new(1.5, ORANGE), StrokeKind::Middle);
        if m.tool.handles() {
            for pt in [m.a, m.b] {
                p.circle(self.screen(pt), 5., WHITE, Stroke::new(2., INK));
            }
        }
    }
    fn draft(&self, p: &egui::Painter, m: &Mark) {
        let (a, b) = (self.screen(m.a), self.screen(m.b));
        let r = Rect::from_two_pos(a, b);
        let [red, g, blue] = m.color;
        let c = Color32::from_rgb(red, g, blue);
        let width = (m.weight as f32 * self.bounds.width() / self.crop[2] as f32).max(1.);
        let stroke = Stroke::new(width, c);
        match m.tool {
            Tool::Crop => {
                let frame = self.bounds;
                for mask in [
                    Rect::from_min_max(frame.min, pos2(frame.right(), r.top())),
                    Rect::from_min_max(pos2(frame.left(), r.bottom()), frame.max),
                    Rect::from_min_max(pos2(frame.left(), r.top()), r.left_bottom()),
                    Rect::from_min_max(r.right_top(), pos2(frame.right(), r.bottom())),
                ] {
                    p.rect_filled(mask, 0, Color32::from_black_alpha(145));
                }
                p.rect_stroke(r, 0, Stroke::new(2., WHITE), StrokeKind::Inside);
                for i in [1., 2.] {
                    let x = r.left() + r.width() * i / 3.;
                    let y = r.top() + r.height() * i / 3.;
                    p.line_segment(
                        [pos2(x, r.top()), pos2(x, r.bottom())],
                        Stroke::new(1., WHITE.gamma_multiply(0.65)),
                    );
                    p.line_segment(
                        [pos2(r.left(), y), pos2(r.right(), y)],
                        Stroke::new(1., WHITE.gamma_multiply(0.65)),
                    );
                }
                let [x, y, rgt, btm] = bounds(m.a, m.b);
                let info = Rect::from_center_size(r.center(), vec2(112., 24.));
                p.rect_filled(info, 3, INK);
                p.text(
                    info.center(),
                    Align2::CENTER_CENTER,
                    format!("{} × {}", rgt - x, btm - y),
                    FontId::monospace(12.),
                    WHITE,
                );
            }
            Tool::Arrow | Tool::Callout => {
                p.arrow(
                    if m.tool == Tool::Callout { b } else { a },
                    if m.tool == Tool::Callout {
                        a - b
                    } else {
                        b - a
                    },
                    stroke,
                );
            }
            Tool::Pen => {
                let mut pts = vec![a];
                pts.extend(m.points.iter().map(|q| self.screen(*q)));
                pts.push(b);
                p.add(Shape::line(pts, stroke));
            }
            Tool::Line => {
                p.line_segment([a, b], stroke);
            }
            Tool::Oval | Tool::Lens => {
                let points = (0..72)
                    .map(|n| {
                        let angle = n as f32 * std::f32::consts::TAU / 72.;
                        r.center() + vec2(angle.cos() * r.width(), angle.sin() * r.height()) * 0.5
                    })
                    .collect();
                p.add(Shape::closed_line(points, stroke));
            }
            Tool::Redact => {
                p.rect_filled(r, 0, Color32::BLACK);
            }
            Tool::Pixelate | Tool::Blur => {
                p.rect_filled(r, 0, MUTED);
            }
            Tool::Highlight => {
                p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(red, g, blue, 98));
            }
            Tool::Box => {
                p.rect_stroke(r, 0, stroke, StrokeKind::Middle);
            }
            _ => self.selection(p, m),
        }
    }
}

pub(super) fn texture(ctx: &egui::Context, pixels: &RgbaImage, name: &str) -> TextureHandle {
    let cap = ctx.input(|i| i.max_texture_side).min(8192).max(1) as u32;
    let thumb;
    let image = if pixels.width().max(pixels.height()) > cap {
        let factor = cap as f64 / pixels.width().max(pixels.height()) as f64;
        thumb = imageops::thumbnail(
            pixels,
            ((pixels.width() as f64 * factor).round() as u32).max(1),
            ((pixels.height() as f64 * factor).round() as u32).max(1),
        );
        &thumb
    } else {
        pixels
    };
    let raw = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    ctx.load_texture(name, raw, egui::TextureOptions::LINEAR)
}

impl Editor {
    fn pick_layer(&self, pt: Pt, view: &View) -> Option<usize> {
        let pad = (5. * view.crop[2] as f32 / view.bounds.width()).ceil() as i32;
        self.doc.state.layers.iter().rposition(|m| m.hit(pt, pad))
    }
    fn clicked(&mut self, p: Pt, v: &View, double: bool, ctrl: bool) {
        let hit = self.pick_layer(p, v);
        if double && hit.is_some_and(|i| self.doc.state.layers[i].tool.text()) {
            self.select(hit);
            self.edit_label();
            return;
        }
        if self.tool == Tool::Select || ctrl {
            self.select(hit);
            return;
        }
        let mut m = self.mark(p);
        match self.tool {
            Tool::Step => {
                m.text = self.doc.next_step();
                self.add(m);
            }
            Tool::Callout | Tool::Text | Tool::Watermark => {
                if self.tool == Tool::Callout {
                    m.b = [p[0] + 38, p[1] + 26];
                }
                self.dialog = Some(Dialog::Text {
                    index: None,
                    mark: m,
                });
            }
            Tool::Pen => self.add(m),
            _ => {}
        }
    }
    fn begin_drag(&mut self, v: &View, origin: Pos2, ctrl: bool) {
        let p = v.image(origin);
        let end = self.selected.and_then(|i| {
            let m = &self.doc.state.layers[i];
            if !m.tool.handles() {
                return None;
            }
            if v.screen(m.a).distance(origin) < 10. {
                Some((i, 1))
            } else if v.screen(m.b).distance(origin) < 10. {
                Some((i, 2))
            } else {
                None
            }
        });
        if self.tool == Tool::Select || ctrl || end.is_some() {
            if let Some((index, handle)) = end.or_else(|| self.pick_layer(p, v).map(|i| (i, 0))) {
                self.select(Some(index));
                self.gesture = Some(Gesture::Adjust {
                    index,
                    anchor: p,
                    handle,
                    mark: self.doc.state.layers[index].clone(),
                });
            } else {
                self.select(None)
            }
        } else {
            self.selected = None;
            self.gesture = Some(Gesture::Draw(self.mark(p)));
        }
    }
    fn update_drag(&mut self, v: &View, current: Pos2, shift: bool) {
        let p = v.image(current);
        match self.gesture.as_mut() {
            Some(Gesture::Pan { anchor, offset }) => self.pan = *offset + (current - *anchor),
            Some(Gesture::Adjust {
                index,
                anchor,
                handle,
                mark,
            }) => {
                if *handle == 1 {
                    mark.a = p
                } else if *handle == 2 {
                    mark.b = p
                } else {
                    *mark = self.doc.state.layers[*index].clone();
                    mark.shift(p[0] - anchor[0], p[1] - anchor[1]);
                }
            }
            Some(Gesture::Draw(m)) => {
                let [dx, dy] = [p[0] - m.a[0], p[1] - m.a[1]];
                let mut tip = p;
                if shift && matches!(m.tool, Tool::Arrow | Tool::Line) {
                    let q = std::f32::consts::FRAC_PI_4;
                    let theta = ((dy as f32).atan2(dx as f32) / q).round() * q;
                    let len = (dx as f32).hypot(dy as f32);
                    tip = [
                        m.a[0] + (len * theta.cos()).round() as i32,
                        m.a[1] + (len * theta.sin()).round() as i32,
                    ];
                } else if shift
                    && matches!(m.tool, Tool::Box | Tool::Oval | Tool::Lens | Tool::Crop)
                {
                    let d = dx.abs().min(dy.abs());
                    tip = [m.a[0] + dx.signum() * d, m.a[1] + dy.signum() * d];
                }
                m.b = v.image(v.screen(tip));
                if m.tool == Tool::Pen && m.points.last() != Some(&p) {
                    m.points.push(p);
                }
            }
            None => {}
        }
    }
    fn end_drag(&mut self) {
        match self.gesture.take() {
            Some(Gesture::Adjust { index, mark, .. }) => {
                self.change();
                self.doc.state.layers[index] = mark;
            }
            Some(Gesture::Draw(mut m)) => match m.tool {
                Tool::Crop => self.crop(m.a, m.b),
                Tool::Callout | Tool::Text | Tool::Watermark => {
                    self.dialog = Some(Dialog::Text {
                        index: None,
                        mark: m,
                    })
                }
                Tool::Step => {
                    m.text = self.doc.next_step();
                    self.add(m);
                }
                Tool::Line | Tool::Arrow | Tool::Pen => self.add(m),
                _ if m.a[0] != m.b[0] && m.a[1] != m.b[1] => self.add(m),
                _ => {}
            },
            _ => {}
        }
    }
    pub(super) fn canvas(&mut self, ctx: &egui::Context) {
        if self.texture.is_none() {
            match render::flatten(&self.doc, &self.font, false) {
                Ok(photo) => self.texture = Some(texture(ctx, &photo, "silicon-editor")),
                Err(e) => self.warn(e),
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(232, 236, 241)))
            .show(ctx, |ui| {
                let (resp, paint) = ui.allocate_painter(
                    ui.available_size().max(Vec2::splat(1.)),
                    Sense::click_and_drag(),
                );
                let area = resp.rect;
                let [ow, oh] = self.doc.state.output;
                let natural = vec2(ow as f32, oh as f32) / ctx.pixels_per_point();
                if self.fit {
                    self.scale = ((area.width() - 58.) / natural.x)
                        .min((area.height() - 58.) / natural.y)
                        .clamp(0.0001, 1.);
                    self.pan = Vec2::ZERO;
                }
                let pos = ctx
                    .input(|i| i.pointer.latest_pos())
                    .unwrap_or(area.center());
                if resp.hovered() && self.dialog.is_none() {
                    let wheel = ctx.input(|i| i.raw_scroll_delta.y);
                    if wheel != 0. {
                        let old = self.scale;
                        self.fit = false;
                        self.scale = (old * 1.18_f32.powf(wheel.signum())).clamp(0.0001, 24.);
                        self.pan += (pos - area.center() - self.pan) * (1. - self.scale / old);
                    }
                }
                let extent = natural * self.scale;
                let limit = (area.size() + extent) * 0.5 - Vec2::splat(18.);
                self.pan = self
                    .pan
                    .clamp(-limit.max(Vec2::ZERO), limit.max(Vec2::ZERO));
                let rect = Rect::from_center_size(area.center() + self.pan, extent);
                let v = View {
                    bounds: rect,
                    crop: self.doc.state.crop,
                };
                let pointer = ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let space = ctx.input(|i| i.key_down(Key::Space));
                let ctrl = ctx.input(|i| i.modifiers.command);
                if self.dialog.is_none() {
                    if resp.drag_started_by(PointerButton::Middle)
                        || (space && resp.drag_started_by(PointerButton::Primary))
                    {
                        self.fit = false;
                        self.gesture = Some(Gesture::Pan {
                            anchor: pointer,
                            offset: self.pan,
                        });
                    } else if resp.drag_started_by(PointerButton::Primary) && rect.contains(pointer)
                    {
                        self.begin_drag(&v, pointer, ctrl);
                    }
                    if self.gesture.is_some() {
                        self.update_drag(&v, pos, ctx.input(|i| i.modifiers.shift));
                        if resp.drag_stopped() || ctx.input(|i| !i.pointer.any_down()) {
                            self.end_drag();
                            ctx.request_repaint();
                        }
                    } else if resp.clicked() && rect.contains(pos) {
                        self.clicked(v.image(pos), &v, resp.double_clicked(), ctrl);
                        ctx.request_repaint();
                    }
                    if resp.secondary_clicked() && rect.contains(pos) {
                        let hit = self.pick_layer(v.image(pos), &v);
                        self.set_tool(Tool::Select);
                        self.select(hit);
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(
                            if space || matches!(self.gesture, Some(Gesture::Pan { .. })) {
                                CursorIcon::Grab
                            } else if self.tool == Tool::Select {
                                CursorIcon::Default
                            } else {
                                CursorIcon::Crosshair
                            },
                        );
                    }
                }
                // Keep the frame outside the original pixels, including at 1:1.
                let shadow = egui::epaint::Shadow {
                    offset: [0, 3],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(32),
                };
                paint.add(shadow.as_shape(rect, 0));
                paint.rect_stroke(
                    rect,
                    0,
                    Stroke::new(1., Color32::from_black_alpha(32)),
                    StrokeKind::Outside,
                );
                paint.rect_filled(rect, 0, WHITE);
                if let Some(texture) = &self.texture {
                    paint.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        WHITE,
                    );
                }
                let p = paint.with_clip_rect(area.intersect(rect.expand(5.)));
                if let Some(Dialog::Masks(suggestions)) = &self.dialog {
                    for m in suggestions {
                        let candidate = v.box_rect(m.bounds());
                        p.rect_filled(
                            candidate,
                            0,
                            Color32::from_rgba_unmultiplied(255, 100, 13, 90),
                        );
                        p.rect_stroke(candidate, 0, Stroke::new(2., INK), StrokeKind::Outside);
                        p.rect_stroke(candidate, 0, Stroke::new(2., ORANGE), StrokeKind::Inside);
                    }
                }
                match &self.gesture {
                    Some(Gesture::Draw(m)) => v.draft(&p, m),
                    Some(Gesture::Adjust { mark, .. }) => {
                        v.draft(&p, mark);
                        v.selection(&p, mark);
                    }
                    _ => {
                        if let Some(i) = self.selected {
                            v.selection(&p, &self.doc.state.layers[i]);
                        }
                    }
                }
                resp.context_menu(|ui| {
                    if self.selected.is_some() {
                        if ui
                            .add_enabled(
                                self.selected
                                    .is_some_and(|i| self.doc.state.layers[i].tool.text()),
                                egui::Button::new("Edit text").shortcut_text("F2"),
                            )
                            .clicked()
                        {
                            self.edit_label();
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Duplicate").shortcut_text("Ctrl+D"))
                            .clicked()
                        {
                            self.duplicate();
                            ui.close_menu();
                        }
                        if ui.button("Move forward").clicked() {
                            self.reorder(true);
                            ui.close_menu();
                        }
                        if ui.button("Move backward").clicked() {
                            self.reorder(false);
                            ui.close_menu();
                        }
                        if ui
                            .add(egui::Button::new("Delete").shortcut_text("Del"))
                            .clicked()
                        {
                            self.remove();
                            ui.close_menu();
                        }
                    } else if ui
                        .add(egui::Button::new("Fit image").shortcut_text("Ctrl+0"))
                        .clicked()
                    {
                        self.fit = true;
                        ui.close_menu();
                    }
                });
                if self.texture.is_none() {
                    ctx.request_repaint();
                }
            });
    }
}
