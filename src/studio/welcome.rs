//! Onboarding reads shortcuts only after an explicit per-app choice.
use super::{
    brand, data_dir, egui, import, orange, prefs, profile, semibold, xml, Profile, INK, MUTED,
    ORANGE, PAPER,
};
use egui::{vec2, Color32, Rect, RichText, Stroke, StrokeKind};

type Choice = Vec<(usize, String)>;

pub struct Picker {
    sources: Vec<import::Source>,
    reviewing: Option<usize>,
    rows: Vec<(usize, String, bool)>,
    pub error: String,
}

pub fn merge(profile: &Profile, changes: &[(usize, String)]) -> Result<Vec<String>, String> {
    let mut keys = profile.keys.clone();
    for (id, key) in changes {
        let target = keys.get_mut(*id).ok_or("Unsupported shortcut action")?;
        profile::shortcut(key).ok_or("Unsupported shortcut")?;
        *target = key.clone();
    }
    let mut used = std::collections::HashMap::<(u32, u32), usize>::new();
    for (id, key) in keys.iter().enumerate() {
        if let Some(binding) = profile::shortcut(key) {
            if let Some(old) = used.insert(binding, id) {
                return Err(format!(
                    "{key} is assigned to both {} and {}. Choose one.",
                    profile::COMMANDS[old].1,
                    profile::COMMANDS[id].1
                ));
            }
        }
    }
    Ok(keys)
}

pub fn finish(changes: Choice) -> Result<(), String> {
    let mut doc = xml();
    let mut p = Profile::parse(&doc)?;
    if !changes.is_empty() {
        p.keys = merge(&p, &changes)?;
        prefs::set_strings(&mut doc, "Keys", &p.keys);
    }
    prefs::set(&mut doc, "WelcomePending", "false");
    prefs::replace(&data_dir(), &doc)
}

const RULE: Color32 = Color32::from_rgb(212, 217, 224);

fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semibold(size)).color(INK)
}

fn focused(response: &egui::Response, ui: &egui::Ui) -> bool {
    if response.has_focus() && response.enabled() {
        ui.painter().rect_stroke(
            response.rect.expand(3.),
            8,
            Stroke::new(1.5, INK),
            StrokeKind::Outside,
        );
    }
    response.clicked()
}

// A tiny window illustrates what a snapped region includes. The drawing is
// static so it never competes for keyboard focus with the shortcut controls.
fn preview(ui: &egui::Ui, rect: Rect) {
    let p = ui.painter();
    let point = |x, y| rect.min + vec2(x, y);
    let area = |x, y, w, h| Rect::from_min_size(point(x, y), vec2(w, h));
    let chrome = Color32::from_rgb(224, 229, 235);
    p.rect_filled(rect, 7, PAPER);
    p.rect_stroke(rect, 7, Stroke::new(1., RULE), StrokeKind::Inside);
    for x in [11., 18., 25.] {
        p.circle_filled(point(x, 9.), 1.9, MUTED);
    }
    p.rect_filled(area(36., 6., 108., 6.), 2, chrome);
    for y in [29., 39., 49., 59.] {
        p.rect_filled(area(10., y, 20., 4.), 2, chrome);
    }
    let page = area(40., 21., 104., 70.);
    p.rect_filled(page, 2, Color32::WHITE);
    p.rect_filled(area(49., 31., 54., 6.), 2, INK);
    p.rect_filled(area(49., 43., 84., 4.), 2, chrome);
    p.rect_filled(area(49., 51., 66., 4.), 2, chrome);
    p.rect_filled(area(49., 67., 30., 12.), 3, ORANGE);
    p.rect_stroke(page, 1, Stroke::new(2., ORANGE), StrokeKind::Middle);
    for corner in [
        page.left_top(),
        page.right_top(),
        page.left_bottom(),
        page.right_bottom(),
    ] {
        let handle = Rect::from_center_size(corner, vec2(6., 6.));
        p.rect_filled(handle, 1, Color32::WHITE);
        p.rect_stroke(handle, 1, Stroke::new(1.5, ORANGE), StrokeKind::Middle);
    }
    let stem = [point(123., 77.), point(131., 90.)];
    p.line_segment(stem, Stroke::new(7., Color32::WHITE));
    p.add(egui::Shape::convex_polygon(
        vec![point(115., 64.), point(136., 74.), point(117., 87.)],
        INK,
        Stroke::new(1.5, Color32::WHITE),
    ));
    p.line_segment(stem, Stroke::new(4., INK));
}

fn intro(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let show_preview = width >= 558.;
    let intro = ui.scope(|ui| {
        if show_preview {
            ui.set_width(width - 182.);
        }
        ui.heading(title("Capture a region or window", 23.));
        ui.colored_label(
            MUTED,
            "Press the shortcut, then click a region or drag to select.",
        );
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.set_height(40.);
            for (i, key) in ["Ctrl", "Alt", "S"].iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("+").color(MUTED).size(16.));
                }
                egui::Frame::new()
                    .fill(PAPER)
                    .corner_radius(6)
                    .stroke(Stroke::new(1., RULE))
                    .inner_margin(egui::Margin::symmetric(15, 8))
                    .show(ui, |ui| {
                        ui.label(title(*key, 17.));
                    });
            }
        });
    });
    if show_preview {
        let origin = intro.response.rect.left_top() + vec2(width - 156., 1.);
        preview(ui, Rect::from_min_size(origin, vec2(154., 101.)));
    }
    ui.add_space(11.);
    ui.separator();
    ui.add_space(7.);
}

impl Picker {
    pub fn new() -> Self {
        Self {
            sources: import::detect(),
            reviewing: None,
            rows: vec![],
            error: String::new(),
        }
    }

    fn review(&mut self, ui: &mut egui::Ui, i: usize, first: bool) {
        ui.heading(title(
            format!("Shortcuts from {}", self.sources[i].name),
            22.,
        ));
        ui.label(if first {
            "Choose the shortcuts to copy. The original app keeps its settings."
        } else {
            "Only selected actions will change. Save in Settings to apply them."
        });
        ui.colored_label(
            MUTED,
            "If a shortcut is in use, quit the other app or change the key in Settings.",
        );
        ui.add_space(7.);
        ui.separator();
        for (id, key, enabled) in &mut self.rows {
            ui.horizontal(|ui| {
                let check = ui.checkbox(enabled, profile::COMMANDS[*id].1);
                focused(&check, ui);
                if check.changed() {
                    self.error.clear();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::new()
                        .fill(PAPER)
                        .corner_radius(4)
                        .inner_margin(egui::Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            let color = if *enabled { INK } else { MUTED };
                            ui.label(RichText::new(&*key).monospace().color(color));
                        });
                });
            });
            ui.separator();
        }
    }

    fn sources(&self, ui: &mut egui::Ui, first: bool) -> Option<usize> {
        if first {
            intro(ui);
        }
        if self.sources.is_empty() {
            if first {
                ui.heading(title("Fine-tune the selection", 17.));
                ui.label("Press Tab to cycle through regions. Press Esc to cancel.");
                ui.add_space(6.);
            } else {
                ui.heading(title("Import shortcuts", 22.));
            }
            ui.colored_label(MUTED, "No supported capture apps found on this computer.");
            return None;
        }
        ui.heading(title("Import shortcuts", if first { 18. } else { 22. }));
        ui.colored_label(
            MUTED,
            "Choose an app to review its shortcuts. Only the keys you confirm are copied.",
        );
        ui.add_space(5.);
        let mut open = None;
        egui::Frame::new()
            .stroke(Stroke::new(1., RULE))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                for (i, source) in self.sources.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.horizontal(|ui| {
                        ui.label(title(source.name, 15.));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if source.available {
                                let button = egui::Button::new(title("Review shortcuts", 14.))
                                    .min_size(vec2(144., 32.));
                                if focused(&ui.add(button), ui) {
                                    open = Some(i);
                                }
                            } else {
                                ui.colored_label(MUTED, "No saved shortcuts found");
                            }
                        });
                    });
                }
            });
        open
    }

    pub fn ui(&mut self, ctx: &egui::Context, first: bool) -> Option<Choice> {
        let mut result = None;
        let mut open = None;
        let mut back = false;
        egui::TopBottomPanel::top("welcome-title")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(24, 10))
                    .fill(INK),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(if first { "Capture setup" } else { "Shortcuts" })
                                .font(semibold(16.))
                                .color(Color32::WHITE),
                        );
                    });
                });
            });
        let review = self.reviewing.is_some();
        egui::TopBottomPanel::bottom("welcome-actions")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(24, 13))
                    .fill(PAPER),
            )
            .show(ctx, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(166, 53, 13), &self.error);
                }
                ui.spacing_mut().interact_size.y = 34.;
                ui.spacing_mut().button_padding.x = 14.;
                ui.horizontal(|ui| {
                    if review {
                        back = focused(&ui.button("Back"), ui);
                        if ui.available_width() >= 430. {
                            let selected = self.rows.iter().filter(|r| r.2).count();
                            ui.colored_label(
                                MUTED,
                                format!("{selected} of {} selected", self.rows.len()),
                            );
                        }
                    } else if first && ui.available_width() > 480. {
                        ui.colored_label(MUTED, "Change keys later in Settings → Shortcuts.");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if review {
                            let any = self.rows.iter().any(|r| r.2);
                            let label = if first {
                                "Import selected"
                            } else {
                                "Use selected"
                            };
                            if focused(&ui.add_enabled(any, orange(label)), ui) {
                                result = Some(
                                    self.rows
                                        .iter()
                                        .filter(|r| r.2)
                                        .map(|(id, k, _)| (*id, k.clone()))
                                        .collect(),
                                );
                            }
                        }
                        let label = if first {
                            if self.sources.is_empty() {
                                "Open workspace"
                            } else {
                                "Keep Silicon defaults"
                            }
                        } else {
                            "Cancel"
                        };
                        let button = if review || !first {
                            egui::Button::new(label)
                        } else {
                            orange(label)
                        };
                        if focused(&ui.add(button), ui) {
                            result = Some(vec![]);
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(24, 20))
                    .fill(Color32::WHITE),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("shortcut-choices", self.reviewing))
                    .show(ui, |ui| {
                        if let Some(i) = self.reviewing {
                            self.review(ui, i, first);
                        } else {
                            open = self.sources(ui, first);
                        }
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if review {
                back = true
            } else {
                result = Some(vec![])
            }
        }
        if back {
            self.reviewing = None;
            self.rows.clear();
            self.error.clear();
        }
        if let Some(i) = open {
            self.error.clear();
            match import::bindings(&self.sources[i]) {
                Ok(rows) if !rows.is_empty() => {
                    self.rows = rows.into_iter().map(|(id, key)| (id, key, true)).collect();
                    self.reviewing = Some(i);
                }
                Ok(_) => self.error = "No compatible shortcuts were found.".into(),
                Err(message) => self.error = message,
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_is_selective_and_detects_conflicts_before_saving() {
        let mut p = Profile::default();
        p.keys = vec![String::new(); 19];
        p.keys[0] = "Ctrl+Alt+S".into();
        assert_eq!(merge(&p, &[]).unwrap(), p.keys);
        assert!(merge(&p, &[(4, "Alt+Ctrl+S".into())]).is_err());
        let keys = merge(&p, &[(4, "Shift+PrintScreen".into())]).unwrap();
        assert_eq!(keys[0], p.keys[0]);
        assert_eq!(keys[4], "Shift+PrintScreen");
        assert!(p.keys[4].is_empty());
    }
}
