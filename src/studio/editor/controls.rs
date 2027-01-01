use super::*;
use crate::studio::{brand, orange, semibold};
use egui::{
    vec2, Align, Align2, Button, FontId, Key, Layout, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Ui,
};

const KEYS: &[(Tool, Key, &str)] = &[
    (Tool::Select, Key::V, "V"),
    (Tool::Arrow, Key::A, "A"),
    (Tool::Box, Key::R, "R"),
    (Tool::Oval, Key::O, "O"),
    (Tool::Pen, Key::P, "P"),
    (Tool::Line, Key::L, "L"),
    (Tool::Text, Key::T, "T"),
    (Tool::Callout, Key::C, "C"),
    (Tool::Step, Key::N, "N"),
    (Tool::Highlight, Key::H, "H"),
    (Tool::Focus, Key::F, "F"),
    (Tool::Lens, Key::M, "M"),
    (Tool::Pixelate, Key::B, "B"),
    (Tool::Redact, Key::X, "X"),
    (Tool::Blur, Key::U, "U"),
    (Tool::Watermark, Key::W, "W"),
    (Tool::Crop, Key::K, "K"),
];
pub(super) fn primary(label: &str) -> Button<'_> {
    orange(label).min_size(vec2(0., 32.)).corner_radius(5)
}

fn command(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).font(semibold(14.)).color(WHITE))
        .min_size(vec2(0., 32.))
        .corner_radius(5)
}

fn group(ui: &mut Ui, name: &str) {
    ui.add_space(5.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.), Sense::hover());
    let p = ui.painter();
    let text = p.text(
        r.left_center() + vec2(3., 0.),
        Align2::LEFT_CENTER,
        name,
        semibold(14.),
        INK,
    );
    if text.right() + 12. < r.right() {
        p.hline(
            text.right() + 10. ..=r.right(),
            r.center().y,
            Stroke::new(1., RULE),
        );
    }
}

fn tile(ui: &mut Ui, tool: Tool, key: &str, active: bool, width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 46.), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            active,
            tool.name(),
        )
    });
    let p = ui.painter();
    let hover = ui.ctx().animate_bool(resp.id.with("hover"), resp.hovered());
    if resp.is_pointer_button_down_on() {
        p.rect_filled(r, 5, Color32::from_rgb(255, 220, 193));
    } else if active {
        p.rect_filled(r, 5, Color32::from_rgb(255, 239, 225));
    } else if hover > 0. {
        p.rect_filled(r, 5, Color32::from_black_alpha((15. * hover) as u8));
    }
    if active || resp.has_focus() {
        p.rect_stroke(
            r,
            5,
            Stroke::new(1.5, if resp.has_focus() { INK } else { ORANGE }),
            StrokeKind::Inside,
        );
    }
    if key.len() == 1 {
        p.text(
            r.right_top() + vec2(-6., 4.),
            Align2::RIGHT_TOP,
            key,
            FontId::monospace(11.),
            MUTED,
        );
    }
    let center = r.center_top() + vec2(0., 14.);
    let at = |x: f32, y: f32| center + vec2(x, y);
    let s = Stroke::new(1.7, INK);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            s,
        ));
    };
    let rect = Rect::from_center_size(center, vec2(18., 13.));
    match tool {
        Tool::Select => line(&[
            (-6., -8.),
            (7., 2.),
            (1., 3.),
            (4., 8.),
            (1., 9.),
            (-2., 4.),
            (-6., 7.),
            (-6., -8.),
        ]),
        Tool::Arrow => {
            line(&[(-7., 7.), (7., -7.)]);
            line(&[(-3., -7.), (7., -7.), (7., 3.)]);
        }
        Tool::Box => {
            p.rect_stroke(rect, 1, s, StrokeKind::Middle);
        }
        Tool::Oval => {
            p.add(Shape::ellipse_stroke(center, vec2(9., 6.8), s));
        }
        Tool::Pen => {
            line(&[
                (-8., 8.),
                (-6., 2.),
                (5., -8.),
                (8., -5.),
                (-2., 6.),
                (-8., 8.),
            ]);
            line(&[(2., -5.), (5., -2.)]);
        }
        Tool::Line => {
            line(&[(-7., 7.), (7., -7.)]);
            for v in [-7., 7.] {
                p.circle_filled(at(v, -v), 2., INK);
            }
        }
        Tool::Text => {
            line(&[(-7., -4.), (-7., -7.), (7., -7.), (7., -4.)]);
            line(&[(0., -7.), (0., 8.)]);
            line(&[(-4., 8.), (4., 8.)]);
        }
        Tool::Callout => {
            line(&[
                (-8., -7.),
                (8., -7.),
                (8., 4.),
                (0., 4.),
                (-5., 8.),
                (-5., 4.),
                (-8., 4.),
                (-8., -7.),
            ]);
            line(&[(-5., -2.), (5., -2.)]);
        }
        Tool::Step => {
            p.circle_stroke(center, 9., s);
            p.text(
                center,
                Align2::CENTER_CENTER,
                "1",
                FontId::proportional(13.),
                INK,
            );
        }
        Tool::Highlight => {
            line(&[(-6., 1.), (3., -8.), (8., -3.), (-1., 6.), (-6., 1.)]);
            line(&[(-8., 8.), (9., 8.)]);
        }
        Tool::Focus => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(&[(x * 4., y * 8.), (x * 9., y * 8.), (x * 9., y * 3.)]);
                }
            }
            p.circle_filled(center, 3., INK);
        }
        Tool::Lens => {
            p.circle_stroke(at(-2., -2.), 6.5, s);
            line(&[(3., 3.), (8., 8.)]);
            line(&[(-5., -2.), (1., -2.)]);
            line(&[(-2., -5.), (-2., 1.)]);
        }
        Tool::Pixelate => {
            for x in -1..=1 {
                for y in -1..=1 {
                    p.rect_filled(
                        Rect::from_center_size(at(x as f32 * 6., y as f32 * 6.), Vec2::splat(5.)),
                        0,
                        if (x + y) % 2 == 0 { INK } else { MUTED },
                    );
                }
            }
        }
        Tool::Redact => {
            p.rect_filled(rect.shrink2(vec2(0., 2.)), 1, INK);
        }
        Tool::Blur => {
            for x in -2..=2 {
                p.line_segment(
                    [at(x as f32 * 4., -6.), at(x as f32 * 4., 6.)],
                    Stroke::new(3., Color32::from_gray((x + 2) as u8 * 42 + 25)),
                );
            }
        }
        Tool::Watermark => {
            p.text(
                center,
                Align2::CENTER_CENTER,
                "W",
                FontId::proportional(18.),
                INK,
            );
            line(&[(-8., 8.), (8., 8.)]);
        }
        Tool::Crop => {
            line(&[(-5., -9.), (-5., 5.), (9., 5.)]);
            line(&[(-9., -5.), (5., -5.), (5., 9.)]);
        }
        Tool::Image => {
            p.rect_stroke(rect, 1, s, StrokeKind::Middle);
            line(&[(-9., 5.), (-3., -1.), (1., 3.), (4., 0.), (9., 5.)]);
        }
    }
    p.text(
        r.center_bottom() - vec2(0., 4.),
        Align2::CENTER_BOTTOM,
        tool.name(),
        if active {
            semibold(13.)
        } else {
            FontId::proportional(13.)
        },
        INK,
    );
    let tip = match tool {
        Tool::Image => "Insert an image from a file…".into(),
        Tool::Redact => format!("Cover private details with a solid block  ·  {key}"),
        Tool::Blur | Tool::Pixelate => format!(
            "{}  ·  {key}  ·  Use Redact for sensitive text",
            tool.name()
        ),
        Tool::Select => format!("Move or resize a layer  ·  {key}"),
        Tool::Step => format!("Add a numbered step  ·  {key}"),
        _ => format!("{}  ·  {key}", tool.name()),
    };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
}

// Keep duplicate and delete directly reachable even at the 800-point minimum.
fn layer_command(ui: &mut Ui, enabled: bool, compact: bool, label: &str, tip: &str) -> bool {
    let button = if compact {
        Button::new("").min_size(vec2(30., 28.))
    } else {
        Button::new(label)
    };
    let response = ui.add_enabled(enabled, button);
    if compact {
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        let p = ui.painter();
        let center = response.rect.center();
        let line = Stroke::new(
            1.5,
            if enabled {
                INK
            } else {
                Color32::from_gray(148)
            },
        );
        if label == "Duplicate" {
            p.rect_stroke(
                Rect::from_center_size(center + vec2(2., 2.), vec2(10., 11.)),
                2,
                line,
                StrokeKind::Middle,
            );
            p.add(Shape::line(
                vec![
                    center + vec2(-6., 4.),
                    center + vec2(-6., -7.),
                    center + vec2(4., -7.),
                ],
                line,
            ));
        } else {
            p.rect_stroke(
                Rect::from_center_size(center + vec2(0., 2.), vec2(10., 11.)),
                1,
                line,
                StrokeKind::Middle,
            );
            p.line_segment([center + vec2(-7., -4.), center + vec2(7., -4.)], line);
            p.line_segment([center + vec2(-2., -7.), center + vec2(2., -7.)], line);
        }
    }
    response
        .on_hover_text(tip)
        .on_disabled_hover_text(format!("{label} · Select a layer first"))
        .clicked()
}

impl Editor {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let mods = ctx.input(|i| i.modifiers);
        if key(Key::Escape) {
            if self.gesture.take().is_none() {
                if self.selected.is_some() || self.tool != Tool::Select {
                    self.set_tool(Tool::Select)
                } else {
                    self.ask_close()
                }
            }
            return;
        }
        if self.gesture.is_some() {
            return;
        }
        if let Some(file) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            let result = load_image(&file).and_then(|image| self.insert(image, false));
            self.report(result);
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            || mods.command && key(Key::C)
        {
            let result = self.copy();
            self.report(result);
            return;
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
            || mods.command && key(Key::V)
        {
            let result = self.paste();
            self.report(result);
            return;
        }
        if mods.command {
            if key(Key::Z) {
                self.undo(mods.shift)
            } else if key(Key::Y) {
                self.undo(true)
            } else if key(Key::D) {
                self.duplicate()
            } else if key(Key::S) {
                let op = if mods.shift {
                    self.export(None)
                } else {
                    self.save(false, false)
                };
                self.report(op)
            } else if key(Key::Enter) {
                let op = self.save(true, true);
                self.report(op)
            } else if key(Key::R) && mods.shift {
                let op = self.scan();
                self.report(op)
            } else if key(Key::E) && mods.shift {
                self.frame_dialog()
            } else if key(Key::Num0) {
                self.fit = true
            } else if key(Key::Num1) {
                self.fit = false;
                self.scale = 1.;
                self.pan = Vec2::ZERO
            } else if key(Key::Plus) || key(Key::Equals) {
                self.zoom(1.25)
            } else if key(Key::Minus) {
                self.zoom(0.8)
            }
            return;
        }
        if key(Key::Delete) || key(Key::Backspace) {
            self.remove()
        } else if key(Key::F2) || key(Key::Enter) {
            self.edit_label()
        } else if let Some((t, _, _)) = KEYS.iter().find(|(_, k, _)| key(*k)) {
            self.set_tool(*t)
        } else if let Some(i) = self.selected {
            let d = if mods.shift { 10 } else { 1 };
            let dx = (key(Key::ArrowRight) as i32 - key(Key::ArrowLeft) as i32) * d;
            let dy = (key(Key::ArrowDown) as i32 - key(Key::ArrowUp) as i32) * d;
            if dx != 0 || dy != 0 {
                self.change();
                self.doc.state.layers[i].shift(dx, dy)
            }
        }
    }
    fn zoom(&mut self, mult: f32) {
        self.fit = false;
        self.scale = (self.scale * mult).clamp(0.0001, 24.)
    }
    fn header(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 6.;
        ui.spacing_mut().button_padding.x = 11.;
        let widgets = &mut ui.visuals_mut().widgets;
        let high_contrast = widgets.inactive.bg_stroke.color == INK;
        widgets.inactive.bg_stroke = Stroke::new(
            1.,
            if high_contrast {
                WHITE
            } else {
                Color32::from_rgb(71, 78, 89)
            },
        );
        widgets.inactive.weak_bg_fill = Color32::from_rgb(49, 55, 64);
        widgets.hovered.weak_bg_fill = Color32::from_rgb(66, 74, 86);
        widgets.active.weak_bg_fill = Color32::from_rgb(41, 46, 55);
        widgets.hovered.bg_stroke = Stroke::new(1., Color32::from_gray(141));
        widgets.active.bg_stroke = Stroke::new(1.5, ORANGE);
        ui.horizontal_centered(|ui| {
            ui.add_space(10.);
            brand(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.);
                if ui
                    .add(primary("Save + copy").min_size(vec2(113., 32.)))
                    .on_hover_text("Save, copy and close  ·  Ctrl+Enter")
                    .clicked()
                {
                    let op = self.save(true, true);
                    self.report(op);
                }
                if ui
                    .add(command("Export…"))
                    .on_hover_text("Flat copy  ·  Ctrl+Shift+S")
                    .clicked()
                {
                    let op = self.export(None);
                    self.report(op)
                }
                if ui
                    .add(command("Frame…"))
                    .on_hover_text("Frame a flat copy  ·  Ctrl+Shift+E")
                    .clicked()
                {
                    self.frame_dialog()
                }
                if ui.add(command("Copy")).on_hover_text("Ctrl+C").clicked() {
                    let op = self.copy();
                    self.report(op)
                }
                if ui.add(command("Save")).on_hover_text("Ctrl+S").clicked() {
                    let op = self.save(false, false);
                    self.report(op)
                }
                ui.add_space(4.);
                if ui
                    .add_enabled(!self.redo.is_empty(), command("Redo"))
                    .on_hover_text("Redo  ·  Ctrl+Y")
                    .on_disabled_hover_text("Nothing to redo")
                    .clicked()
                {
                    self.undo(true)
                }
                if ui
                    .add_enabled(!self.undo.is_empty(), command("Undo"))
                    .on_hover_text("Undo  ·  Ctrl+Z")
                    .on_disabled_hover_text("Nothing to undo")
                    .clicked()
                {
                    self.undo(false)
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if self.dirty() {
                        let (r, response) = ui.allocate_exact_size(vec2(9., 10.), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, ORANGE);
                        response.on_hover_text("Unsaved changes");
                    }
                    let title = self.path.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(
                        egui::Label::new(
                            RichText::new(&*title)
                                .size(14.)
                                .color(Color32::from_gray(220)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(self.path.to_string_lossy());
                });
            });
        });
    }
    fn tool_rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(4., 3.);
        let width = ui.available_width();
        let tile_width = ((width - 4.) / 2.).floor();
        for (name, group_tools) in [
            ("Annotate", &KEYS[0..12]),
            ("Privacy", &KEYS[12..16]),
            ("Image", &KEYS[16..]),
        ] {
            group(ui, name);
            for pair in group_tools.chunks(2) {
                ui.horizontal(|ui| {
                    for &(t, _, k) in pair {
                        if tile(ui, t, k, self.tool == t, tile_width) {
                            self.set_tool(t);
                        }
                    }
                    if pair.len() == 1 && tile(ui, Tool::Image, "", false, tile_width) {
                        let op = self.pick_image(false);
                        self.report(op)
                    }
                });
            }
            if name == "Privacy" {
                let scan = Button::new(
                    RichText::new(if self.scan.is_none() {
                        "Find private data"
                    } else {
                        "Scanning…"
                    })
                    .font(semibold(13.))
                    .color(INK),
                )
                .fill(Color32::from_rgb(255, 237, 223))
                .min_size(vec2(width, 30.));
                if ui
                    .add_enabled(self.scan.is_none(), scan)
                    .on_hover_text("Find editable redactions  ·  Ctrl+Shift+R")
                    .clicked()
                {
                    let op = self.scan();
                    self.report(op);
                }
            }
        }
        for label in [
            "Resize…",
            "Reset crop",
            "Paste image",
            "Replace image…",
            "Read text (OCR)",
        ] {
            if ui.add_sized([width, 30.], Button::new(label)).clicked() {
                match label {
                    "Resize…" => {
                        let [w, h] = self.doc.state.output;
                        self.dialog = Some(Dialog::Resize { w, h, lock: true });
                    }
                    "Reset crop" => self.uncrop(),
                    "Paste image" => {
                        let op = self.paste();
                        self.report(op);
                    }
                    "Replace image…" => {
                        let op = self.pick_image(true);
                        self.report(op);
                    }
                    _ => match self.convert().and_then(|img| super::super::ocr(&img)) {
                        Ok(text) => self.dialog = Some(Dialog::Extract(text)),
                        Err(e) => self.warn(e),
                    },
                }
            }
        }
        ui.add_space(10.);
    }
    fn properties(&mut self, ui: &mut Ui, compact: bool) {
        ui.spacing_mut().item_spacing.x = if compact { 3. } else { 5. };
        ui.horizontal_wrapped(|ui| {
            let prev = (self.ink, self.weight, self.size);
            for (name, c) in [
                ("Red", [225, 48, 58]),
                ("Orange", [255, 100, 13]),
                ("Yellow", [255, 216, 45]),
                ("Green", [27, 157, 99]),
                ("Blue", [32, 104, 222]),
                ("Purple", [133, 75, 210]),
                ("Charcoal", [24, 27, 32]),
                ("White", [255, 255, 255]),
            ] {
                let (r, res) = ui.allocate_exact_size(
                    Vec2::splat(if compact { 20. } else { 23. }),
                    Sense::click(),
                );
                res.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        self.ink == c,
                        name,
                    )
                });
                let paint = ui.painter();
                paint.circle(
                    r.center(),
                    8.2,
                    Color32::from_rgb(c[0], c[1], c[2]),
                    Stroke::new(1., Color32::from_black_alpha(50)),
                );
                if self.ink == c {
                    paint.circle_stroke(r.center(), 10.5, Stroke::new(1.7, INK));
                } else if res.hovered() || res.has_focus() {
                    paint.circle_stroke(r.center(), 10.5, Stroke::new(1.2, MUTED));
                }
                if res
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name)
                    .clicked()
                {
                    self.ink = c;
                }
            }
            ui.color_edit_button_srgb(&mut self.ink)
                .on_hover_text("Custom color");
            ui.separator();
            ui.label("Stroke");
            ui.add(
                egui::DragValue::new(&mut self.weight)
                    .range(1..=48)
                    .suffix(" px"),
            );
            ui.label("Text");
            ui.add(
                egui::DragValue::new(&mut self.size)
                    .range(8..=160)
                    .suffix(" px"),
            );
            if let Some(i) = self.selected {
                if prev != (self.ink, self.weight, self.size) {
                    self.change();
                    let m = &mut self.doc.state.layers[i];
                    m.color = self.ink;
                    m.weight = self.weight;
                    m.size = self.size;
                }
            }
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let open = if compact {
                    &mut self.compact_layers
                } else {
                    &mut self.sidebar
                };
                if ui
                    .selectable_label(*open, "Layers")
                    .on_hover_text("Show or hide layers")
                    .clicked()
                {
                    *open = !*open;
                }
                ui.separator();
                let enabled = self.selected.is_some();
                if layer_command(ui, enabled, compact, "Delete", "Delete layer  ·  Del") {
                    self.remove();
                }
                if layer_command(
                    ui,
                    enabled,
                    compact,
                    "Duplicate",
                    "Duplicate layer  ·  Ctrl+D",
                ) {
                    self.duplicate();
                }
            });
        });
    }
    fn layers(&mut self, ui: &mut Ui) {
        let count = self.doc.state.layers.len();
        group(ui, &format!("Layers   {count}"));
        let current = self.selected;
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = 8.;
            ui.spacing_mut().item_spacing.x = 4.;
            if ui
                .add_enabled(current.is_some_and(|i| i + 1 < count), Button::new("Up"))
                .on_hover_text("Move forward one layer")
                .clicked()
            {
                self.reorder(true)
            }
            if ui
                .add_enabled(current.is_some_and(|i| i > 0), Button::new("Down"))
                .on_hover_text("Move back one layer")
                .clicked()
            {
                self.reorder(false)
            }
            if ui
                .add_enabled(
                    current.is_some_and(|i| self.doc.state.layers[i].tool.text()),
                    Button::new("Text…"),
                )
                .on_hover_text("Edit text  ·  F2")
                .clicked()
            {
                self.edit_label()
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("layer-stack")
            .show(ui, |ui| {
                for i in (0..self.doc.state.layers.len()).rev() {
                    let m = &self.doc.state.layers[i];
                    let label = if m.tool.text() {
                        format!(
                            "{}   {}",
                            m.tool.name(),
                            m.text
                                .lines()
                                .next()
                                .unwrap_or("")
                                .chars()
                                .take(12)
                                .collect::<String>()
                        )
                    } else {
                        m.tool.name().to_owned()
                    };
                    let selected = self.selected == Some(i);
                    let button = Button::new(RichText::new(label).size(13.).color(INK)).truncate();
                    let button = if selected {
                        button
                            .fill(Color32::from_rgb(255, 235, 218))
                            .stroke(Stroke::new(1., ORANGE))
                    } else {
                        button
                    };
                    let response = ui
                        .push_id(i, |ui| ui.add_sized([ui.available_width(), 30.], button))
                        .inner;
                    if response.clicked() {
                        self.tool = Tool::Select;
                        self.select(Some(i));
                    }
                    if response.double_clicked() {
                        self.select(Some(i));
                        self.edit_label();
                    }
                }
                if count > 0 {
                    ui.separator();
                } else {
                    ui.label(
                        RichText::new("Annotations appear here as you draw.")
                            .size(13.)
                            .color(MUTED),
                    );
                    ui.add_space(7.);
                }
                ui.label(RichText::new("Original image").font(semibold(14.)));
                ui.label(
                    RichText::new(format!(
                        "{} × {} px",
                        self.doc.base.width(),
                        self.doc.base.height()
                    ))
                    .monospace()
                    .size(12.)
                    .color(MUTED),
                );
                ui.add_space(6.);
                ui.label(
                    RichText::new(
                        "Export a flat copy to share. Your original stays in the project.",
                    )
                    .size(13.)
                    .color(MUTED),
                );
            });
    }
    pub(super) fn controls(&mut self, ctx: &egui::Context) {
        let frame = |x, y| {
            egui::Frame::new()
                .fill(WHITE)
                .inner_margin(egui::Margin::symmetric(x, y))
        };
        egui::TopBottomPanel::top("image-header")
            .exact_height(56.)
            .frame(egui::Frame::new().fill(INK))
            .show(ctx, |ui| self.header(ui));
        egui::TopBottomPanel::bottom("image-footer")
            .frame(frame(12, 7))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let [w, h] = self.doc.state.output;
                    ui.label(
                        RichText::new(format!("{w} × {h} px"))
                            .font(semibold(13.))
                            .color(INK),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(self.tool.name())
                            .font(semibold(13.))
                            .color(INK),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button("1:1")
                            .on_hover_text("Actual pixels  ·  Ctrl+1")
                            .clicked()
                        {
                            self.scale = 1.;
                            self.fit = false;
                            self.pan = Vec2::ZERO
                        }
                        if ui
                            .selectable_label(self.fit, "Fit")
                            .on_hover_text("Fit to window  ·  Ctrl+0")
                            .clicked()
                        {
                            self.fit = true
                        }
                        if ui.button("+").on_hover_text("Zoom in  ·  Ctrl++").clicked() {
                            self.zoom(1.25)
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", 100. * self.scale))
                                .monospace()
                                .size(12.),
                        );
                        if ui
                            .button("−")
                            .on_hover_text("Zoom out  ·  Ctrl+−")
                            .clicked()
                        {
                            self.zoom(0.8)
                        }
                        ui.add(
                            egui::Label::new(RichText::new(&self.status).size(13.).color(
                                if self.error {
                                    Color32::from_rgb(171, 46, 15)
                                } else {
                                    MUTED
                                },
                            ))
                            .truncate(),
                        )
                        .on_hover_text(&self.status);
                    });
                });
            });
        egui::SidePanel::left("image-tools")
            .exact_width(182.)
            .resizable(false)
            .frame(frame(9, 5))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("tools")
                    .show(ui, |ui| self.tool_rail(ui));
            });
        let compact = ctx.available_rect().width() <= 710.;
        egui::TopBottomPanel::top("image-styles")
            .frame(frame(10, 8))
            .show(ctx, |ui| self.properties(ui, compact));
        let layers_visible = if compact {
            self.compact_layers
        } else {
            self.sidebar
        };
        if layers_visible {
            egui::SidePanel::right("image-layers")
                .default_width(194.)
                .min_width(182.)
                .max_width(280.)
                .frame(frame(10, 5))
                .show(ctx, |ui| self.layers(ui));
        }
    }
}
