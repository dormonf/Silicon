use super::controls::primary;
use super::*;
use crate::studio::semibold;
use egui::{vec2, Align, Button, Key, Layout, RichText, TextEdit, Ui};

fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(semibold(20.)).color(INK));
    ui.add_space(8.);
}
fn actions(ui: &mut Ui, label: &str, enabled: bool) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    ui.add_space(10.);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        apply = ui.add_enabled(enabled, primary(label)).clicked();
        cancel = ui.add_sized([76., 32.], Button::new("Cancel")).clicked();
    });
    (apply, cancel)
}

impl Editor {
    pub(super) fn frame_dialog(&mut self) {
        match self.convert() {
            Ok(photo) => {
                self.dialog = Some(Dialog::Frame {
                    photo: Arc::new(photo),
                    values: render::Frame::default(),
                    last: None,
                    preview: None,
                })
            }
            Err(e) => self.warn(e),
        }
    }
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut done = false;
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let apply_key = enter && ctx.input(|i| i.modifiers.command);
        let modal = egui::Modal::new(egui::Id::new("silicon-editor-dialog")).frame(
            egui::Frame::new()
                .fill(WHITE)
                .inner_margin(22)
                .corner_radius(8)
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(40),
                }),
        );
        let body = |ui: &mut Ui| {
            ui.set_width(if matches!(&dialog, Dialog::Frame { .. }) {
                (ctx.screen_rect().width() - 80.).clamp(420., 740.)
            } else {
                404.
            });
            match &mut dialog {
                Dialog::Close => {
                    heading(ui, "Save changes?");
                    ui.label("Your last changes have not been saved.");
                    ui.add_space(12.);
                    ui.horizontal(|ui| {
                        if ui.add(primary("Save and close")).clicked() {
                            let result = self.save(false, true);
                            self.report(result);
                            done = true;
                        }
                        if ui.button("Discard changes").clicked() {
                            self.close = true;
                            done = true;
                        }
                        if ui.button("Cancel").clicked() {
                            done = true;
                        }
                    });
                }
                Dialog::Text { index, mark } => {
                    heading(ui, mark.tool.name());
                    let reply = egui::ScrollArea::vertical()
                        .max_height(212.)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut mark.text)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY)
                                    .char_limit(8192),
                            )
                        })
                        .inner;
                    if !ctx.wants_keyboard_input() {
                        reply.request_focus()
                    }
                    ui.label(
                        RichText::new("Enter adds a line. Ctrl+Enter applies the label.")
                            .size(12.)
                            .color(MUTED),
                    );
                    let valid = !mark.text.trim().is_empty();
                    let (apply, cancel) = actions(ui, "Apply", valid);
                    if valid && (apply || apply_key) {
                        if let Some(i) = *index {
                            self.change();
                            self.doc.state.layers[i] = mark.clone();
                        } else {
                            self.add(mark.clone());
                        }
                        done = true;
                    }
                    done |= cancel;
                }
                Dialog::Extract(text) => {
                    heading(ui, "Extracted text");
                    egui::ScrollArea::vertical()
                        .max_height(290.)
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(text)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(10),
                            )
                        });
                    let (copy, cancel) = actions(ui, "Copy text", !text.is_empty());
                    if copy {
                        ctx.copy_text(text.clone());
                        self.note("Text copied.");
                        done = true
                    }
                    done |= cancel;
                }
                Dialog::Resize { w, h, lock } => {
                    heading(ui, "Resize image");
                    let [ow, oh] = self.doc.state.output;
                    let ratio = ow as f64 / oh as f64;
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        if ui
                            .add(egui::DragValue::new(w).range(1..=65535).suffix(" px"))
                            .changed()
                            && *lock
                        {
                            *h = (*w as f64 / ratio).round().max(1.) as u32;
                        }
                        ui.label("Height");
                        if ui
                            .add(egui::DragValue::new(h).range(1..=65535).suffix(" px"))
                            .changed()
                            && *lock
                        {
                            *w = (*h as f64 * ratio).round().max(1.) as u32;
                        }
                    });
                    if ui.checkbox(lock, "Keep aspect ratio").changed() && *lock {
                        *h = (*w as f64 / ratio).round().max(1.) as u32;
                    }
                    let valid = valid_size(*w, *h);
                    if !valid {
                        ui.colored_label(
                            Color32::DARK_RED,
                            "Maximum 100 megapixels and 65,535 pixels on each side.",
                        );
                    }
                    let (apply, cancel) = actions(ui, "Resize", valid);
                    if valid && (apply || enter) {
                        if self.doc.state.output != [*w, *h] {
                            self.change();
                            self.doc.state.output = [*w, *h];
                            self.fit = true;
                        }
                        done = true;
                    }
                    done |= cancel;
                }
                Dialog::Masks(masks) => {
                    heading(ui, "Review possible private data");
                    ui.label(format!("Found {} potential matches. Add editable black rectangles over the detected areas?",masks.len()));
                    ui.add_space(8.);
                    ui.label("Check for missed details before sharing. Your editable project retains the original on this PC.");
                    let (apply, cancel) = actions(ui, "Add redactions", true);
                    if apply {
                        self.change();
                        self.doc.state.layers.append(masks);
                        self.set_tool(Tool::Select);
                        self.note("Inspect every mask. Ctrl+Z removes the entire scan.");
                        done = true;
                    }
                    if cancel {
                        self.note("Scan canceled.");
                        done = true;
                    }
                }
                Dialog::Frame {
                    photo,
                    values,
                    last,
                    preview,
                } => {
                    heading(ui, "Frame a copy");
                    ui.horizontal(|ui| {
                        for (title, style) in [
                            ("Flare", render::Frame::default()),
                            (
                                "Paper",
                                render::Frame {
                                    pad: 28,
                                    border: 1,
                                    radius: 4,
                                    shadow: 0,
                                    backdrop: [255; 3],
                                    edge: [179, 190, 184],
                                },
                            ),
                            (
                                "Mint",
                                render::Frame {
                                    pad: 40,
                                    border: 1,
                                    radius: 14,
                                    shadow: 26,
                                    backdrop: [226, 241, 233],
                                    edge: [194, 212, 203],
                                },
                            ),
                            (
                                "Slate",
                                render::Frame {
                                    pad: 54,
                                    border: 2,
                                    radius: 18,
                                    shadow: 52,
                                    backdrop: [28, 48, 47],
                                    edge: [73, 97, 94],
                                },
                            ),
                        ] {
                            if ui.selectable_label(*values == style, title).clicked() {
                                *values = style;
                            }
                        }
                    });
                    ui.add_space(8.);
                    let panel_width = (ui.available_width() - 270.).max(130.);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(panel_width, 220.),
                            Layout::top_down(Align::Center),
                            |ui| {
                                if *last != Some(*values) {
                                    match values.draw(photo, true) {
                                        Ok(image) => {
                                            *preview =
                                                Some(canvas::texture(ctx, &image, "silicon-frame"))
                                        }
                                        Err(e) => {
                                            self.warn(e);
                                            *preview = None;
                                        }
                                    }
                                    *last = Some(*values);
                                }
                                if let Some(t) = preview {
                                    let size = t.size_vec2();
                                    let scale = (panel_width / size.x).min(188. / size.y);
                                    ui.image((t.id(), size * scale));
                                    let [w, h] = values.size(photo);
                                    ui.label(
                                        RichText::new(format!("{w} × {h} px   /   Flat copy"))
                                            .monospace()
                                            .color(MUTED),
                                    );
                                } else {
                                    ui.label("Reduce the frame size.");
                                }
                            },
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().slider_width = 106.;
                            ui.add(egui::Slider::new(&mut values.pad, 0..=180).text("Padding"));
                            ui.add(egui::Slider::new(&mut values.border, 0..=16).text("Border"));
                            ui.add(egui::Slider::new(&mut values.radius, 0..=96).text("Radius"));
                            ui.add(egui::Slider::new(&mut values.shadow, 0..=80).text("Shadow"));
                            ui.horizontal(|ui| {
                                ui.color_edit_button_srgb(&mut values.backdrop);
                                ui.label("Background");
                            });
                            ui.horizontal(|ui| {
                                ui.color_edit_button_srgb(&mut values.edge);
                                ui.label("Border color");
                            });
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let export = ui
                            .add_enabled(preview.is_some(), primary("Export…"))
                            .clicked();
                        let copy = ui
                            .add_enabled(preview.is_some(), Button::new("Copy framed image"))
                            .clicked();
                        if copy || export {
                            let op = values.draw(photo, false).and_then(|frame| {
                                if copy {
                                    super::super::copy_image(&frame)?;
                                    self.note("Framed image copied.");
                                    Ok(())
                                } else {
                                    self.export(Some(&frame))
                                }
                            });
                            self.report(op);
                            done = true;
                        }
                        if ui.button("Cancel").clicked() {
                            done = true;
                        }
                    });
                }
            }
        };
        modal.show(ctx, body);
        if !done && !escape {
            self.dialog = Some(dialog);
        } else {
            ctx.request_repaint();
        }
    }
}
