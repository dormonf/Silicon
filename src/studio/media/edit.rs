use super::{
    encode::{Format, Plan, Region},
    preview::Preview,
    *,
};
use egui::{pos2, vec2, Align, Layout, Pos2, Rect as Screen, Sense, Stroke, StrokeKind, Ui};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};

enum Update {
    Saved(Result<PathBuf, String>),
    Detected(Result<Vec<Region>, String>),
}
#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Mask,
    Crop,
}
struct Drag {
    tool: Tool,
    start: Pos2,
    end: Pos2,
}

pub struct Editor {
    plan: Plan,
    preview: Preview,
    tool: Tool,
    drag: Option<Drag>,
    history: Vec<(Vec<Region>, Option<Region>)>,
    task: Option<mpsc::Receiver<Update>>,
    cancel: Option<Arc<AtomicBool>>,
    message: String,
    pub saved: Option<PathBuf>,
}
impl Editor {
    pub fn new(path: &Path) -> Result<Self, String> {
        Ok(Self {
            plan: Plan::new(path)?,
            preview: Preview::default(),
            tool: Tool::Mask,
            drag: None,
            history: Vec::new(),
            task: None,
            cancel: None,
            saved: None,
            message: "Drag on the preview to cover an area.".into(),
        })
    }
    pub fn can_close(&mut self) -> bool {
        if self.task.is_some() {
            self.message = if self.cancel.is_some() {
                "Finish the export or cancel it before closing.".into()
            } else {
                "Wait for the frame scan to finish.".into()
            };
            false
        } else {
            true
        }
    }
    fn checkpoint(&mut self) {
        if self.history.len() == 32 {
            self.history.remove(0);
        }
        self.history.push((self.plan.masks.clone(), self.plan.crop));
    }
    fn undo(&mut self) {
        if let Some((masks, crop)) = self.history.pop() {
            self.plan.masks = masks;
            self.plan.crop = crop;
            self.message = "Last mask or crop change undone.".into();
        }
    }
    fn scan(&mut self) {
        if self.task.is_some() || !self.preview.ready(self.plan.cursor) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        self.message = "Checking this frame with Windows OCR…".into();
        let (info, source, at) = (self.plan.info, self.plan.source.clone(), self.plan.cursor);
        thread::spawn(move || {
            let result = info
                .frame(&source, at)
                .and_then(|pixels| super::super::ocr_boxes(&pixels));
            let _ = tx.send(Update::Detected(result));
        });
    }
    fn export(&mut self) {
        if self.task.is_some() {
            return;
        }
        self.preview.pause();
        let (tx, rx) = mpsc::channel();
        self.task = Some(rx);
        let plan = self.plan.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&cancel));
        self.message = format!("Writing a new {} file…", plan.format.ext().to_uppercase());
        self.saved = None;
        thread::spawn(move || {
            let _ = tx.send(Update::Saved(plan.export(&cancel)));
        });
    }
    fn poll(&mut self) {
        let Some(rx) = &self.task else {
            return;
        };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.message = "The video task stopped unexpectedly.".into()
            }
            Ok(Update::Saved(Err(e))) | Ok(Update::Detected(Err(e))) => self.message = e,
            Ok(Update::Saved(Ok(path))) => {
                self.message = format!("Saved  /  {}", path.display());
                self.saved = Some(path);
            }
            Ok(Update::Detected(Ok(boxes))) => {
                self.checkpoint();
                let start = self.plan.masks.len();
                for [x, y, w, h] in boxes {
                    let w = w.min(self.plan.info.w.saturating_sub(x));
                    let h = h.min(self.plan.info.h.saturating_sub(y));
                    let mask = [x, y, w, h];
                    if w > 0 && h > 0 && !self.plan.masks.contains(&mask) {
                        self.plan.masks.push(mask);
                    }
                }
                let added = self.plan.masks.len() - start;
                if added == 0 {
                    self.history.pop();
                }
                self.message = format!(
                    "{added} new masks from one frame. Check the rest of the clip manually."
                );
            }
        }
        self.cancel = None;
        self.task = None;
    }
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        self.poll();
        if self.task.is_some() {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
        self.preview.tick(ctx, &mut self.plan);
        let enabled = self.task.is_none();
        if enabled && !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.play();
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
                self.undo();
            }
            let arrow = ctx.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) as i32
                    - i.key_pressed(egui::Key::ArrowLeft) as i32
            });
            if arrow != 0 {
                self.seek(self.plan.cursor + arrow as f64 / 30.);
            }
        }
        let mut close = false;
        egui::TopBottomPanel::top("movie_header")
            .frame(
                egui::Frame::new()
                    .fill(INK)
                    .inner_margin(egui::Margin::symmetric(18, 9)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    super::super::brand(ui);
                    ui.add_space(8.);
                    ui.label(RichText::new("VIDEO").color(ORANGE).strong().size(12.));
                    ui.add_space(6.);
                    let title = self
                        .plan
                        .source
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    ui.add_sized(
                        [ui.available_width().max(1.), 30.],
                        egui::Label::new(RichText::new(title).color(Color32::WHITE).size(15.))
                            .truncate(),
                    )
                    .on_hover_text(self.plan.source.display().to_string());
                });
            });
        egui::TopBottomPanel::bottom("movie_status")
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if enabled {
                        if ui.button("Done").clicked() {
                            close = true;
                        }
                    } else {
                        ui.spinner();
                    }
                    let width = (ui.available_width() - 176.).max(60.);
                    let msg = if self.preview.error.is_empty() || !enabled {
                        &self.message
                    } else {
                        &self.preview.error
                    };
                    let response = ui.add_sized(
                        [width, 32.],
                        egui::Label::new(RichText::new(msg).size(13.)).truncate(),
                    );
                    response.on_hover_text(msg);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(cancel) = &self.cancel {
                            if ui.button("Cancel export").clicked() {
                                cancel.store(true, Ordering::Release);
                            }
                        } else {
                            let ext = self.plan.format.ext().to_uppercase();
                            let valid = match self.plan.format {
                                Format::Png => self.preview.ready(self.plan.cursor),
                                Format::Srt => {
                                    self.plan.info.sound && self.plan.end > self.plan.start
                                }
                                _ => self.plan.end > self.plan.start,
                            };
                            let label = format!("Export {ext}");
                            if ui
                                .add_enabled(
                                    enabled && valid,
                                    primary(&label).min_size(vec2(144., 34.)),
                                )
                                .clicked()
                            {
                                self.export();
                            }
                        }
                    });
                });
            });
        egui::SidePanel::right("movie_tools")
            .exact_width(300.)
            .resizable(false)
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(15))
            .show(ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.tools(ui));
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CLOUD).inner_margin(16))
            .show(ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.tool, Tool::Mask, "Privacy mask");
                        ui.selectable_value(&mut self.tool, Tool::Crop, "Crop");
                        if ui
                            .add_enabled(!self.history.is_empty(), egui::Button::new("Undo"))
                            .clicked()
                        {
                            self.undo();
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.small(format!("{} × {}", self.plan.info.w, self.plan.info.h));
                        });
                    });
                    ui.add_space(7.);
                    self.canvas(ui);
                    ui.add_space(7.);
                    self.timeline(ui);
                });
            });
        close
    }
    fn play(&mut self) {
        if self.preview.playing {
            self.preview.pause();
        } else {
            self.preview.play(&mut self.plan);
        }
    }
    fn seek(&mut self, at: f64) {
        self.preview.pause();
        self.plan.cursor = at.clamp(0., (self.plan.info.duration - 0.001).max(0.));
    }
    fn timeline(&mut self, ui: &mut Ui) {
        let length = self.plan.info.duration;
        let (line, input) =
            ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click_and_drag());
        let x = |at: f64| line.left() + (at / length) as f32 * line.width();
        let painter = ui.painter();
        painter.rect_filled(line.shrink2(vec2(0., 7.)), 2., Color32::from_gray(206));
        if self.plan.end > self.plan.start {
            let rail = Screen::from_min_max(
                pos2(x(self.plan.start), line.top() + 7.),
                pos2(x(self.plan.end), line.bottom() - 7.),
            );
            painter.rect_filled(rail, 2., INK);
        }
        let head = x(self.plan.cursor);
        painter.line_segment(
            [pos2(head, line.top()), pos2(head, line.bottom())],
            Stroke::new(3., ORANGE),
        );
        painter.circle_filled(pos2(head, line.top() + 3.), 4., ORANGE);
        if input.clicked() || input.dragged() {
            if let Some(p) = input.interact_pointer_pos() {
                self.seek(length * ((p.x - line.left()) / line.width()) as f64);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.preview.playing {
                    "Pause"
                } else {
                    "Play"
                })
                .on_hover_text("Space")
                .clicked()
            {
                self.play();
            }
            if self.plan.info.sound {
                let label = if self.preview.sound {
                    "Sound on"
                } else {
                    "Sound off"
                };
                if ui
                    .button(label)
                    .on_hover_text("Preview audio with ffplay")
                    .clicked()
                {
                    self.preview.sound = !self.preview.sound;
                    if self.preview.playing {
                        self.preview.play(&mut self.plan);
                    }
                }
            }
            if ui.button("Set in").clicked() {
                self.plan.start = self.plan.cursor;
            }
            if ui.button("Set out").clicked() {
                self.plan.end = self.plan.cursor;
            }
            ui.label(
                RichText::new(format!("{:.2} / {:.2} s", self.plan.cursor, length))
                    .monospace()
                    .size(12.),
            );
        });
    }
    fn canvas(&mut self, ui: &mut Ui) {
        let size = vec2(
            ui.available_width(),
            (ui.available_height() - 96.).max(100.),
        );
        let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter_at(outer);
        painter.rect_filled(outer, 3., INK);
        let info = self.plan.info;
        let factor = (outer.width() / info.w as f32).min(outer.height() / info.h as f32);
        let area =
            Screen::from_center_size(outer.center(), vec2(info.w as f32, info.h as f32) * factor);
        if let Some(texture) = &self.preview.texture {
            painter.image(
                texture.id(),
                area,
                Screen::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            painter.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Loading frame…",
                egui::FontId::proportional(15.),
                Color32::WHITE,
            );
            return;
        }
        let project = |[x, y, w, h]: Region| {
            Screen::from_min_size(
                area.min + vec2(x as f32, y as f32) * factor,
                vec2(w as f32, h as f32) * factor,
            )
        };
        for region in &self.plan.masks {
            let mask = project(*region);
            painter.rect_filled(mask, 0., Color32::BLACK);
            painter.rect_stroke(mask, 0., Stroke::new(1., ORANGE), StrokeKind::Outside);
        }
        if let Some(crop) = self.plan.crop {
            let cut = project(crop);
            for shade in [
                Screen::from_min_max(area.min, pos2(area.max.x, cut.min.y)),
                Screen::from_min_max(pos2(area.min.x, cut.max.y), area.max),
                Screen::from_min_max(pos2(area.min.x, cut.min.y), pos2(cut.min.x, cut.max.y)),
                Screen::from_min_max(pos2(cut.max.x, cut.min.y), pos2(area.max.x, cut.max.y)),
            ] {
                painter.rect_filled(shade, 0., Color32::from_black_alpha(165));
            }
            painter.rect_stroke(cut, 0., Stroke::new(2., Color32::WHITE), StrokeKind::Inside);
        }
        let response = ui
            .interact(area, ui.id().with("movie_canvas"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        if response.drag_started() {
            self.preview.pause();
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let tool = if ui.input(|i| i.modifiers.shift) {
                    Tool::Crop
                } else {
                    self.tool
                };
                self.drag = Some(Drag {
                    tool,
                    start: area.clamp(p),
                    end: area.clamp(p),
                });
            }
        }
        if let Some(drag) = &mut self.drag {
            if let Some(current) = response.interact_pointer_pos() {
                drag.end = area.clamp(current);
            }
            let rect = Screen::from_two_pos(drag.start, drag.end);
            if drag.tool == Tool::Mask {
                painter.rect_filled(rect, 0., Color32::from_black_alpha(200));
            }
            painter.rect_stroke(rect, 0., Stroke::new(2., ORANGE), StrokeKind::Inside);
            if response.drag_stopped() {
                let tool = drag.tool;
                self.drag = None;
                let a = (rect.min - area.min) / factor;
                let b = (rect.max - area.min) / factor;
                let x = a.x.floor().max(0.) as u32;
                let y = a.y.floor().max(0.) as u32;
                let w = (b.x.ceil() as u32).min(info.w).saturating_sub(x);
                let h = (b.y.ceil() as u32).min(info.h).saturating_sub(y);
                if w >= 2 && h >= 2 {
                    self.checkpoint();
                    if tool == Tool::Crop {
                        self.plan.crop = Some([x, y, w, h]);
                    } else {
                        self.plan.masks.push([x, y, w, h]);
                    }
                    self.message = format!(
                        "{}  /  {w} × {h} at {x}, {y}",
                        if tool == Tool::Crop { "Crop" } else { "Mask" }
                    );
                }
            }
        }
    }
    fn tools(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(7., 7.);
        section(ui, "01", "Export");
        ui.horizontal(|ui| {
            for (format, label) in [
                (Format::Mp4, "MP4"),
                (Format::Gif, "GIF"),
                (Format::Png, "PNG"),
                (Format::Srt, "SRT"),
            ] {
                ui.selectable_value(&mut self.plan.format, format, label);
            }
        });
        let kind = self.plan.format;
        if kind == Format::Srt {
            ui.small("Transcribe the first clip’s trimmed audio with Windows speech recognition. Check the captions before sharing.");
            if !self.plan.info.sound {
                ui.colored_label(INK, "This clip has no audio.");
            }
        } else {
            ui.horizontal(|ui| {
                ui.label("Max width");
                egui::ComboBox::from_id_salt("movie_width")
                    .width(128.)
                    .selected_text(if self.plan.width == 0 {
                        "Original".into()
                    } else {
                        format!("{} px", self.plan.width)
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.plan.width, 0, "Original");
                        for width in [3840, 1920, 1280, 960, 720, 640, 480, 320] {
                            ui.selectable_value(&mut self.plan.width, width, format!("{width} px"));
                        }
                    });
            });
            let (w, h) = self.plan.dimensions();
            if kind == Format::Png {
                ui.small(format!(
                    "Still frame at {:.3} s   /   {w} × {h}",
                    self.plan.cursor
                ));
            } else if kind == Format::Gif {
                ui.small(format!("Looping animation   /   {w} × {h}   /   12 fps"));
            } else {
                ui.small(format!("H.264   /   {} × {}", (w + 1) & !1, (h + 1) & !1));
            }
        }
        ui.horizontal(|ui| {
            if ui.button("Save to…").clicked() {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_directory(&self.plan.folder)
                    .pick_folder()
                {
                    self.plan.folder = folder;
                }
            }
            let name = self
                .plan
                .folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(self.plan.folder.display().to_string());
        });
        if kind != Format::Png {
            ui.separator();
            section(ui, "02", "Trim & speed");
            let length = self.plan.info.duration;
            ui.columns(2, |cols| {
                cols[0].small("IN   /   seconds");
                cols[0].add(
                    egui::DragValue::new(&mut self.plan.start)
                        .speed(0.03)
                        .range(0.0..=length)
                        .fixed_decimals(3),
                );
                cols[1].small("OUT   /   seconds");
                cols[1].add(
                    egui::DragValue::new(&mut self.plan.end)
                        .speed(0.03)
                        .range(0.0..=length)
                        .fixed_decimals(3),
                );
            });
            if self.plan.end <= self.plan.start {
                ui.label("Move the out point after the in point.");
            }
            ui.horizontal(|ui| {
                for speed in [0.5, 1., 1.5, 2.] {
                    if ui
                        .selectable_value(&mut self.plan.speed, speed, format!("{speed}×"))
                        .changed()
                    {
                        self.preview.pause();
                    }
                }
                if ui.button("Reset").clicked() {
                    self.plan.start = 0.;
                    self.plan.end = length;
                    self.plan.speed = 1.;
                    self.preview.pause();
                }
            });
            if kind == Format::Mp4 {
                ui.checkbox(&mut self.plan.mute, "Mute exported video");
                if let Some(next) = &self.plan.append {
                    let label = next.file_name().unwrap_or_default().to_string_lossy();
                    ui.add(egui::Label::new(label).truncate())
                        .on_hover_text(next.display().to_string());
                    if ui.button("Remove second clip").clicked() {
                        self.plan.append = None;
                    }
                    ui.small("The second clip is appended in full. Crop, masks and speed apply only to the first clip.");
                } else if ui.button("+  Append another video").clicked() {
                    self.preview.pause();
                    self.plan.append = rfd::FileDialog::new()
                        .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi", "wmv", "m4v"])
                        .pick_file();
                }
            }
        }
        if kind != Format::Srt {
            ui.separator();
            section(
                ui,
                if kind == Format::Png { "02" } else { "03" },
                "Crop & privacy",
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.plan.crop.is_some(), egui::Button::new("Reset crop"))
                    .clicked()
                {
                    self.checkpoint();
                    self.plan.crop = None;
                }
                let label = format!("Clear masks ({})", self.plan.masks.len());
                if ui
                    .add_enabled(!self.plan.masks.is_empty(), egui::Button::new(label))
                    .clicked()
                {
                    self.checkpoint();
                    self.plan.masks.clear();
                }
            });
            if ui
                .add_enabled(
                    self.preview.ready(self.plan.cursor),
                    egui::Button::new("Scan this frame for private text"),
                )
                .clicked()
            {
                self.scan();
            }
            ui.small("OCR checks this frame only. Masks stay fixed through the first clip. Review moving text and any appended clip before sharing.");
        }
    }
}
fn section(ui: &mut Ui, number: &str, name: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(" {number} "))
                .size(11.)
                .strong()
                .color(INK)
                .background_color(ORANGE),
        );
        ui.label(RichText::new(name).size(16.).strong().color(INK));
    });
}
