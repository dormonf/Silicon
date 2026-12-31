use super::*;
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
    Button::new(RichText::new(label).color(INK).strong())
        .fill(ORANGE)
        .stroke(Stroke::NONE)
        .min_size(vec2(0., 31.))
        .corner_radius(4)
}
fn command(label: &str) -> Button<'_> {
    Button::new(RichText::new(label).color(WHITE).size(13.).strong())
        .fill(Color32::from_rgb(42, 47, 55))
        .stroke(Stroke::new(1., Color32::from_rgb(65, 73, 83)))
        .min_size(vec2(0., 31.))
        .corner_radius(4)
}
fn group(ui: &mut Ui, name: &str) {
    ui.add_space(7.);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(15., 10.), Sense::hover());
        for x in [0., 5., 10.] {
            ui.painter().line_segment(
                [r.min + vec2(x, 10.), r.min + vec2(x + 4., 0.)],
                Stroke::new(2.1, ORANGE),
            );
        }
        ui.label(RichText::new(name).strong().size(10.8).color(INK));
    });
    ui.add_space(3.);
}
fn logo(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(180., 56.), Sense::hover());
    let p = ui.painter();
    let shape = |c: Color32, pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            pts.iter().map(|&(x, y)| r.min + vec2(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    };
    shape(WHITE, &[(0., 0.), (172., 0.), (149., 56.), (0., 56.)]);
    shape(ORANGE, &[(175., 0.), (183., 0.), (160., 56.), (152., 56.)]);
    shape(
        INK,
        &[
            (14., 17.),
            (19., 12.),
            (42., 12.),
            (47., 17.),
            (47., 39.),
            (42., 44.),
            (19., 44.),
            (14., 39.),
        ],
    );
    for (a, b, c) in [
        ((20., 29.), (23., 19.), (30., 19.)),
        ((41., 27.), (38., 37.), (31., 37.)),
    ] {
        p.add(Shape::line(
            [a, b, c].iter().map(|&(x, y)| r.min + vec2(x, y)).collect(),
            Stroke::new(3., WHITE),
        ));
    }
    shape(ORANGE, &[(32., 18.), (38., 18.), (29., 38.), (23., 38.)]);
    p.text(
        r.min + vec2(55., 28.),
        Align2::LEFT_CENTER,
        "SILICON",
        FontId::proportional(20.),
        INK,
    );
}

fn tile(ui: &mut Ui, tool: Tool, key: &str, active: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(70., 46.), Sense::click());
    let p = ui.painter();
    if active || resp.hovered() {
        p.rect_filled(
            r,
            4,
            if active {
                Color32::from_rgb(255, 238, 225)
            } else {
                PAPER
            },
        );
    }
    if active {
        p.rect_stroke(r, 4, Stroke::new(1.2, ORANGE), StrokeKind::Inside);
    }
    let center = r.center_top() + vec2(0., 15.);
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
        FontId::proportional(11.5),
        INK,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{}   {}", tool.name(), key))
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
        ui.horizontal_centered(|ui| {
            logo(ui);
            if ui.available_width() > 735. {
                let title = self.path.file_name().unwrap_or_default().to_string_lossy();
                let short: String = title
                    .chars()
                    .take(((ui.available_width() - 550.) / 8.) as usize)
                    .collect();
                ui.label(
                    RichText::new(format!("{}{}", if self.dirty() { "• " } else { "" }, short))
                        .size(12.)
                        .color(Color32::from_gray(209)),
                )
                .on_hover_text(title);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.);
                if ui
                    .add(primary("  Save + copy  "))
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
                    .clicked()
                {
                    self.undo(true)
                }
                if ui
                    .add_enabled(!self.undo.is_empty(), command("Undo"))
                    .clicked()
                {
                    self.undo(false)
                }
            });
        });
    }
    fn tool_rail(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(4., 3.);
        for (name, group_tools) in [
            ("ANNOTATE", &KEYS[0..12]),
            ("PRIVACY", &KEYS[12..16]),
            ("IMAGE", &KEYS[16..]),
        ] {
            group(ui, name);
            for pair in group_tools.chunks(2) {
                ui.horizontal(|ui| {
                    for &(t, _, k) in pair {
                        if tile(ui, t, k, self.tool == t) {
                            self.set_tool(t);
                        }
                    }
                    if pair.len() == 1 && tile(ui, Tool::Image, "Ctrl+V", false) {
                        let op = self.pick_image(false);
                        self.report(op)
                    }
                });
            }
            if name == "PRIVACY" {
                let scan = Button::new(
                    RichText::new(if self.scan.is_none() {
                        "Find private data"
                    } else {
                        "Scanning…"
                    })
                    .size(12.)
                    .strong()
                    .color(INK),
                )
                .fill(Color32::from_rgb(255, 237, 223))
                .min_size(vec2(144., 28.));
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
            if ui.add_sized([144., 27.], Button::new(label)).clicked() {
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
    fn properties(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let prev = (self.ink, self.weight, self.size);
            for c in [
                [225, 48, 58],
                [255, 100, 13],
                [255, 216, 45],
                [27, 157, 99],
                [32, 104, 222],
                [133, 75, 210],
                [24, 27, 32],
                [255, 255, 255],
            ] {
                let (r, res) = ui.allocate_exact_size(Vec2::splat(21.), Sense::click());
                let paint = ui.painter();
                paint.circle(
                    r.center(),
                    8.2,
                    Color32::from_rgb(c[0], c[1], c[2]),
                    Stroke::new(0.8, RULE),
                );
                if self.ink == c {
                    paint.circle_stroke(r.center(), 10.5, Stroke::new(1.5, INK));
                }
                if res.clicked() {
                    self.ink = c;
                }
            }
            ui.color_edit_button_srgb(&mut self.ink);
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
            if ui
                .add_enabled(self.selected.is_some(), Button::new("Duplicate"))
                .clicked()
            {
                self.duplicate()
            }
            if ui
                .add_enabled(self.selected.is_some(), Button::new("Delete"))
                .clicked()
            {
                self.remove()
            }
            if ui.selectable_label(self.sidebar, "Layers").clicked() {
                self.sidebar = !self.sidebar
            }
        });
    }
    fn layers(&mut self, ui: &mut Ui) {
        group(ui, "LAYERS");
        let current = self.selected;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(current.is_some(), Button::new("Up"))
                .clicked()
            {
                self.reorder(true)
            }
            if ui
                .add_enabled(current.is_some(), Button::new("Down"))
                .clicked()
            {
                self.reorder(false)
            }
            if ui
                .add_enabled(
                    current.is_some_and(|i| self.doc.state.layers[i].tool.text()),
                    Button::new("Text…"),
                )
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
                    let button = Button::new(RichText::new(label).size(12.).color(INK))
                        .fill(if selected {
                            Color32::from_rgb(255, 230, 213)
                        } else {
                            PAPER
                        })
                        .stroke(if selected {
                            Stroke::new(1., ORANGE)
                        } else {
                            Stroke::NONE
                        });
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
                ui.separator();
                ui.label(RichText::new("Original image").strong().size(12.));
                ui.label(
                    RichText::new(format!(
                        "{} × {} px",
                        self.doc.base.width(),
                        self.doc.base.height()
                    ))
                    .monospace()
                    .size(11.)
                    .color(MUTED),
                );
                ui.add_space(9.);
                ui.label(
                    RichText::new("The original stays in your local project. Share a flat export.")
                        .size(11.5)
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
                    ui.label(RichText::new("///").strong().color(ORANGE));
                    ui.label(
                        RichText::new(format!("{w} × {h} px"))
                            .size(12.)
                            .strong()
                            .color(INK),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("1:1").clicked() {
                            self.scale = 1.;
                            self.fit = false;
                            self.pan = Vec2::ZERO
                        }
                        if ui.button("Fit").clicked() {
                            self.fit = true
                        }
                        if ui.button("+").clicked() {
                            self.zoom(1.25)
                        }
                        ui.label(
                            RichText::new(format!("{:.0}%", 100. * self.scale))
                                .monospace()
                                .size(12.),
                        );
                        if ui.button("−").clicked() {
                            self.zoom(0.8)
                        }
                        ui.add(
                            egui::Label::new(RichText::new(&self.status).size(12.).color(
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
            .exact_width(176.)
            .resizable(false)
            .frame(frame(9, 5))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("tools")
                    .show(ui, |ui| self.tool_rail(ui));
            });
        egui::TopBottomPanel::top("image-styles")
            .frame(frame(10, 8))
            .show(ctx, |ui| self.properties(ui));
        if self.sidebar && ctx.available_rect().width() > 680. {
            egui::SidePanel::right("image-layers")
                .default_width(182.)
                .min_width(153.)
                .max_width(280.)
                .frame(frame(10, 5))
                .show(ctx, |ui| self.layers(ui));
        }
    }
}
