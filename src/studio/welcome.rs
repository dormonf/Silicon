//! Onboarding reads shortcuts only after an explicit per-app choice.
use super::{
    brand, data_dir, egui, import, orange, prefs, profile, xml, Profile, INK, MUTED, ORANGE, PAPER,
};
use egui::{Color32, RichText};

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

impl Picker {
    pub fn new() -> Self {
        Self {
            sources: import::detect(),
            reviewing: None,
            rows: vec![],
            error: String::new(),
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, first: bool) -> Option<Choice> {
        let mut result = None;
        let mut open = None;
        let mut back = false;
        egui::TopBottomPanel::top("welcome-title")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(21, 8))
                    .fill(INK),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(if first { "FIRST LAUNCH" } else { "SHORTCUTS" })
                                .strong()
                                .color(ORANGE),
                        );
                    });
                });
            });
        let review = self.reviewing.is_some();
        egui::TopBottomPanel::bottom("welcome-actions")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(22, 12))
                    .fill(PAPER),
            )
            .show(ctx, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(166, 53, 13), &self.error);
                }
                ui.horizontal(|ui| {
                    if review && ui.button("Back").clicked() {
                        back = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if review {
                            let any = self.rows.iter().any(|r| r.2);
                            let label = if first {
                                "Import selected"
                            } else {
                                "Use selected"
                            };
                            if ui.add_enabled(any, orange(label)).clicked() {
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
                        let button = if review {
                            egui::Button::new(label)
                        } else {
                            orange(label)
                        };
                        if ui.add(button).clicked() {
                            result = Some(vec![]);
                        }
                    });
                });
            });
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(22).fill(Color32::WHITE)).show(ctx, |ui| {
            egui::ScrollArea::vertical().id_salt(("shortcut-choices", self.reviewing)).show(ui, |ui| {
                if let Some(i) = self.reviewing {
                    ui.heading(format!("Shortcuts from {}", self.sources[i].name));
                    ui.label(if first { "Select which shortcuts to copy. The originals stay in place." }
                        else { "Only selected actions will change. Save in Settings to apply them." });
                    ui.colored_label(MUTED, "If another app holds a shortcut, quit it or choose a different binding in Settings.");
                    ui.add_space(8.);
                    for (id, key, enabled) in &mut self.rows {
                        ui.horizontal(|ui| {
                            if ui.checkbox(enabled, profile::COMMANDS[*id].1).changed() { self.error.clear(); }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(&*key).strong().monospace().color(INK));
                            });
                        });
                        ui.separator();
                    }
                } else {
                    ui.heading(if first { "Choose your capture shortcut" } else { "Import shortcuts" });
                    if first {
                        ui.add_space(4.);
                        ui.horizontal(|ui| {
                            for key in ["Ctrl","Alt","S"] {
                                egui::Frame::new().fill(PAPER).corner_radius(4)
                                    .stroke(egui::Stroke::new(1., Color32::from_rgb(212,217,224)))
                                    .inner_margin(egui::Margin::symmetric(9,5)).show(ui, |ui| {
                                        ui.label(RichText::new(key).strong().monospace().color(INK));
                                    });
                            }
                            ui.add_space(4.);
                            ui.label("Capture a region or window");
                        });
                        ui.add_space(6.);
                        ui.separator();
                    }
                    ui.add_space(6.);
                    if self.sources.is_empty() {
                        if first {
                            ui.label(RichText::new("Your first screenshot").strong().color(INK));
                            ui.label("Hover over a panel and click to capture it, or drag to select a custom area.");
                            ui.label("Use Tab to cycle through regions. Press Esc to cancel.");
                            ui.add_space(8.);
                        }
                        ui.colored_label(MUTED, "No other supported capture tools found. Customize keys in Settings → Shortcuts.");
                    } else {
                        ui.label(RichText::new("Bring your shortcuts with you").strong().color(INK));
                        ui.colored_label(MUTED, "Review an app to read its shortcuts. Only the bindings you confirm are copied.");
                        ui.add_space(5.);
                        for (i, source) in self.sources.iter().enumerate() {
                            egui::Frame::new().fill(PAPER).inner_margin(egui::Margin::symmetric(12,6)).corner_radius(5).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(source.name).strong().color(INK));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if source.available {
                                            if ui.add(egui::Button::new("Review shortcuts").fill(Color32::WHITE)).clicked() { open = Some(i); }
                                        } else {
                                            ui.colored_label(MUTED, "No saved shortcuts found");
                                        }
                                    });
                                });
                            });
                        }
                    }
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
