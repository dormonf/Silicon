//! Native settings for the tray host and Studio. Only the active shortcut
//! recorder suspends the tray bindings. All other edits stay local until Save.
use super::*;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    UI::Input::KeyboardAndMouse::{GetActiveWindow, GetAsyncKeyState},
};

const ALERT: Color32 = Color32::from_rgb(167, 51, 27);
const AFTER: [(&str, &str); 5] = [
    ("Quiet", "Save quietly"),
    ("Workspace", "Show workspace"),
    ("Edit", "Open editor"),
    ("Pin", "Pin on screen"),
    ("Notify", "Show a notification"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Capture,
    Workspace,
    Shortcuts,
    Recording,
    #[cfg(feature = "distribution")]
    Updates,
    Help,
}

pub struct Settings {
    page: Page,
    picker: Option<welcome::Picker>,
    profile: Profile,
    initial_folder: String,
    destination: String,
    save_as: String,
    on_top: bool,
    watch: bool,
    #[cfg(feature = "distribution")]
    signin: Result<crate::signin::Preference, String>,
    copy_text: bool,
    #[cfg(feature = "distribution")]
    updates: Updates,
    editor_display: String,
    displays: Vec<Display>,
    listening: Option<usize>,
    typed: Option<(usize, String)>,
    conflicts: Vec<String>,
    error: String,
}

impl Settings {
    pub fn new() -> Result<Self, String> {
        let dir = profile::data_dir()?;
        let doc = fs::read_to_string(dir.join("Settings.xml")).map_err(err)?;
        let mut profile = Profile::parse(&doc)?;
        let destination = profile.folder.to_string_lossy().into_owned();
        if profile.clipboard_only {
            profile.clipboard = true;
        }
        let conflicts = fs::read_to_string(dir.join("ready.txt"))
            .unwrap_or_default()
            .lines()
            .filter_map(|s| s.strip_prefix("Unavailable: ").map(str::to_owned))
            .collect();
        Ok(Self {
            page: Page::Capture,
            picker: None,
            profile,
            initial_folder: destination.clone(),
            destination,
            save_as: prefs::get(&doc, "SaveAsFolder"),
            on_top: prefs::get(&doc, "OnTop") == "true",
            watch: prefs::get(&doc, "Watch") == "true",
            #[cfg(feature = "distribution")]
            signin: crate::signin::Preference::load(),
            copy_text: prefs::get(&doc, "CopyTextImmediately") == "true",
            #[cfg(feature = "distribution")]
            updates: Updates::new(&doc),
            editor_display: prefs::get(&doc, "EditorDisplay"),
            displays: vec![],
            listening: None,
            typed: None,
            conflicts,
            error: String::new(),
        })
    }

    fn save(&mut self) -> Result<(), (Page, String)> {
        let mut p = self.profile.clone();
        p.pattern = p.pattern.trim().to_owned();
        preview(&p).map_err(|e| (Page::Capture, e))?;
        let save_as = self.save_as.trim();
        if !Path::new(save_as).is_absolute() || !Path::new(save_as).is_dir() {
            return Err((Page::Workspace, "Choose an existing Save As folder.".into()));
        }
        if self.destination.trim() != self.initial_folder {
            p.folder = self.destination.trim().into();
            if !p.folder.is_absolute() {
                return Err((
                    Page::Workspace,
                    "Choose a full path for the capture folder.".into(),
                ));
            }
            fs::create_dir_all(&p.folder).map_err(|e| {
                (
                    Page::Workspace,
                    format!("Could not create the capture folder. {e}"),
                )
            })?;
        }

        // Studio can move its window, switch libraries, or add folders while
        // this dialog is open. Merge only settings owned by this dialog.
        let dir = data_dir();
        let latest = fs::read_to_string(dir.join("Settings.xml")).map_err(|e| {
            (
                self.page,
                format!("Could not reopen the current settings. {e}"),
            )
        })?;
        let current = Profile::parse(&latest).map_err(|e| (self.page, e))?;
        if self.destination.trim() == self.initial_folder {
            p.folder = current.folder;
        }
        let mut doc = prefs::encode(latest, &p).map_err(|e| (Page::Shortcuts, e))?;
        for (tag, enabled) in [
            ("StartMinimized", p.start_minimized),
            ("OnTop", self.on_top),
            ("Watch", self.watch),
            ("CopyTextImmediately", self.copy_text),
            #[cfg(feature = "distribution")]
            ("AutomaticUpdates", self.updates.automatic),
        ] {
            prefs::set(&mut doc, tag, if enabled { "true" } else { "false" });
        }
        prefs::set(&mut doc, "SaveAsFolder", save_as);
        prefs::set(&mut doc, "EditorDisplay", &self.editor_display);
        let persist = || prefs::replace(&dir, &doc);
        #[cfg(feature = "distribution")]
        let saved = match &self.signin {
            Ok(pref) if pref.changed() => pref.save(persist).map_err(|e| (Page::Workspace, e)),
            _ => persist().map_err(|e| (self.page, e)),
        };
        #[cfg(not(feature = "distribution"))]
        let saved = persist().map_err(|e| (self.page, e));
        saved.map_err(|(page, e)| (page, format!("Could not save your settings. {e}")))?;
        send_to_host(63);
        signal("saved");
        Ok(())
    }

    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        if let Some(picker) = &mut self.picker {
            if let Some(choice) = picker.ui(ctx, false) {
                match welcome::merge(&self.profile, &choice) {
                    Ok(keys) => {
                        self.profile.keys = keys;
                        self.picker = None;
                        self.error.clear();
                        ctx.request_repaint();
                    }
                    Err(e) => picker.error = e,
                }
            }
            return false;
        }
        let mut close = false;
        if self.listening.is_some() {
            self.read_shortcut(ctx);
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.typed.take().is_some() {
                self.error.clear();
            } else if !ctx.wants_keyboard_input() && !ctx.memory(|m| m.any_popup_open()) {
                close = true;
            }
        }

        egui::TopBottomPanel::top("settings-header")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(20, 8))
                    .fill(INK),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    brand(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Settings")
                                .color(Color32::WHITE)
                                .font(semibold(18.)),
                        );
                    });
                });
            });
        egui::TopBottomPanel::top("settings-pages")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 5))
                    .fill(Color32::WHITE),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let pages = [
                        (Page::Capture, "Capture"),
                        (Page::Workspace, "Workspace"),
                        (Page::Shortcuts, "Shortcuts"),
                        (Page::Recording, "Recording"),
                        #[cfg(feature = "distribution")]
                        (Page::Updates, "Updates"),
                        (Page::Help, "Help"),
                    ];
                    let count = pages.len() as f32;
                    let width = ((ui.available_width()
                        - (count - 1.) * ui.spacing().item_spacing.x)
                        / count)
                        .min(136.);
                    for (page, title) in pages {
                        let selected = page == self.page;
                        let label = RichText::new(title).font(semibold(14.)).color(if selected {
                            INK
                        } else {
                            MUTED
                        });
                        let tab = ui.add_sized([width, 34.], egui::Button::new(label).frame(false));
                        if tab.has_focus() {
                            ui.painter().rect_stroke(
                                tab.rect,
                                5.,
                                egui::Stroke::new(1.5, INK),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if selected {
                            let r = tab.rect;
                            ui.painter().line_segment(
                                [r.left_bottom(), r.right_bottom()],
                                egui::Stroke::new(3., ORANGE),
                            );
                        }
                        if tab.clicked() && !selected {
                            self.select_page(page);
                            self.error.clear();
                        }
                    }
                });
            });
        egui::TopBottomPanel::bottom("settings-footer")
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(18, 11))
                    .fill(PAPER),
            )
            .show(ctx, |ui| {
                if !self.error.is_empty() {
                    ui.colored_label(ALERT, &self.error);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let active = self.listening.is_none() && self.typed.is_none();
                    if ui.add_enabled(active, orange("Save settings")).clicked() {
                        match self.save() {
                            Ok(()) => close = true,
                            Err((page, error)) => {
                                self.select_page(page);
                                self.error = error;
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.stop_listening();
                        close = true;
                    }
                    if self.listening.is_some() {
                        ui.label(RichText::new("Esc cancels  /  Backspace clears").color(MUTED));
                    } else if self.page == Page::Recording {
                        ui.label(
                            RichText::new("Recording has a separate Save button.")
                                .small()
                                .color(MUTED),
                        );
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(22, 16))
                    .fill(Color32::WHITE),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("settings-body", self.page))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        match self.page {
                            Page::Capture => self.capture(ui),
                            Page::Workspace => self.workspace(ui),
                            Page::Shortcuts => self.shortcuts(ui),
                            Page::Recording => {
                                heading(ui, "Video and audio");
                                media::recording_settings(ui);
                            }
                            #[cfg(feature = "distribution")]
                            Page::Updates => self.updates.ui(ui),
                            Page::Help => help(ui),
                        }
                    });
            });
        close
    }

    fn select_page(&mut self, page: Page) {
        self.stop_listening();
        self.typed = None;
        if page == Page::Workspace {
            self.displays = displays();
        }
        self.page = page;
    }

    fn capture(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.profile;
        ui.spacing_mut().item_spacing.x = 28.;
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.spacing_mut().item_spacing.x = 7.;
            heading(ui, "After a screenshot");
            ui.add_enabled_ui(!p.clipboard_only, |ui| {
                let after = AFTER.iter().find(|(id, _)| *id == p.after).map_or("Save quietly", |(_, label)| *label);
                egui::ComboBox::from_id_salt("after")
                    .width(ui.available_width())
                    .selected_text(after)
                    .show_ui(ui, |ui| {
                        for (id, label) in AFTER {
                            ui.selectable_value(&mut p.after, id.to_owned(), label);
                        }
                    });
                ui.checkbox(&mut p.clipboard, "Copy the image to the clipboard");
            });
            if ui.checkbox(&mut p.clipboard_only, "Clipboard only").changed() && p.clipboard_only {
                p.clipboard = true;
            }
            if p.clipboard_only {
                note(ui, "Screenshots go straight to the clipboard. No file is saved.");
            }
            ui.add_space(9.);
            heading(ui, "Capture options");
            ui.checkbox(&mut p.cursor, "Include the mouse pointer");
            ui.checkbox(&mut p.sound, "Play a sound on capture");
            ui.checkbox(&mut self.copy_text, "Copy recognized text without a preview");
            ui.horizontal(|ui| {
                ui.label("Capture delay");
                ui.add(egui::DragValue::new(&mut p.delay).range(1..=60).suffix(" s"));
            });
            note(ui, "Applies to Delayed region only.");

            let ui = &mut cols[1];
            ui.spacing_mut().item_spacing.x = 7.;
            heading(ui, "Image files");
            ui.label("Format");
            egui::ComboBox::from_id_salt("format")
                .width(ui.available_width())
                .selected_text(p.format.to_uppercase())
                .show_ui(ui, |ui| {
                    for format in ["png", "jpg", "bmp", "tiff", "gif"] {
                        ui.selectable_value(&mut p.format, format.into(), format.to_uppercase());
                    }
                });
            ui.add_space(6.);
            ui.label("File name pattern");
            ui.add(egui::TextEdit::singleline(&mut p.pattern).desired_width(f32::INFINITY));
            match preview(p) {
                Ok(name) => {
                    egui::Frame::new().fill(PAPER).corner_radius(5).inner_margin(10).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("Example file name").font(semibold(12.)).color(MUTED));
                        ui.label(RichText::new(name).monospace().size(13.).color(INK));
                    });
                }
                Err(e) => { ui.colored_label(ALERT, e); }
            }
            note(ui, "Use yyyy-MM-dd for the date and HH-mm-ss for the time. Put literal text in single quotes. Duplicate names get a number.");
            if ui.button("Reset pattern").clicked() {
                p.pattern = Profile::default().pattern;
                self.error.clear();
            }
        });
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Folders");
        folder_field(ui, "Capture folder", &mut self.destination);
        note(ui, "Changing folders keeps existing captures in place. You can switch back from the workspace.");
        folder_field(ui, "Save As folder", &mut self.save_as);
        ui.add_space(11.);
        heading(ui, "Window behavior");
        #[cfg(feature = "distribution")]
        match &mut self.signin {
            Ok(pref) => {
                ui.checkbox(&mut pref.selected, "Start Silicon with Windows")
                    .on_hover_text("Start quietly in the tray when you sign in. Windows startup settings also apply.");
            }
            Err(reason) => {
                ui.add_enabled(
                    false,
                    egui::Checkbox::new(&mut false, "Start Silicon with Windows"),
                );
                note(ui, reason);
            }
        }
        ui.checkbox(
            &mut self.profile.start_minimized,
            "Start minimized to the system tray",
        )
        .on_hover_text("Click the tray icon or open Silicon again to see your captures.");
        ui.checkbox(&mut self.on_top, "Keep the workspace on top");
        ui.checkbox(&mut self.watch, "Watch for files added by other apps");
        ui.horizontal(|ui| {
            ui.label("Editor display");
            let selected = if self.editor_display.is_empty() {
                "Automatic".into()
            } else {
                self.displays
                    .iter()
                    .find(|d| d.name == self.editor_display)
                    .map(|d| d.label.clone())
                    .unwrap_or_else(|| format!("{} (disconnected)", self.editor_display))
            };
            egui::ComboBox::from_id_salt("editor-display")
                .width(248.)
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.editor_display, String::new(), "Automatic");
                    for d in &self.displays {
                        ui.selectable_value(&mut self.editor_display, d.name.clone(), &d.label);
                    }
                });
        });
        ui.add_space(10.);
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Open Silicon data folder").clicked() {
                if let Err(e) = Command::new("explorer.exe").arg(data_dir()).spawn() {
                    self.error = format!("Could not open the data folder. {e}");
                }
            }
            note(ui, "Silicon keeps preferences and editable originals here.");
        });
    }

    fn stop_listening(&mut self) {
        if self.listening.take().is_some() {
            send_to_host(63);
        }
    }

    fn assign(&mut self, index: usize, text: &str) -> bool {
        self.error.clear();
        let text = text.trim();
        if text.is_empty() {
            if index == 0 {
                self.error = "Region or window needs a shortcut.".into();
                return false;
            }
        } else {
            let Some(binding) = profile::shortcut(text) else {
                self.error =
                    "Add Ctrl, Alt, Shift or Win, or use a function key or Print Screen.".into();
                return false;
            };
            if let Some((other, _)) = self
                .profile
                .keys
                .iter()
                .enumerate()
                .find(|(i, s)| *i != index && profile::shortcut(s) == Some(binding))
            {
                self.error = format!("{} already uses this shortcut.", profile::COMMANDS[other].1);
                return false;
            }
        }
        self.profile.keys[index] = text.to_owned();
        true
    }

    fn read_shortcut(&mut self, ctx: &egui::Context) {
        let Some(index) = self.listening else { return };
        // Never sample keys when Studio isn't the foreground window, even
        // between the Windows focus change and egui's next input update.
        let foreground = unsafe {
            let active = GetActiveWindow();
            !active.is_null() && GetForegroundWindow() == active
        };
        if !foreground || !ctx.input(|i| i.focused) {
            self.stop_listening();
            return;
        }
        if let Some(binding) = recorded_key(ctx) {
            self.stop_listening();
            match binding.as_str() {
                "Escape" => self.error.clear(),
                "Delete" | "Back" => {
                    self.assign(index, "");
                }
                _ => {
                    self.assign(index, &binding);
                }
            }
        } else {
            // Some Windows keys, including Print Screen, have no egui key.
            ctx.request_repaint_after(Duration::from_millis(12));
        }
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            heading(ui, "Global shortcuts");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.listening.is_none(),
                        egui::Button::new("Import shortcuts…"),
                    )
                    .clicked()
                {
                    self.typed = None;
                    self.picker = Some(welcome::Picker::new());
                }
            });
        });
        note(ui, "Click a shortcut and press the keys together. Use Type for combinations Windows intercepts, such as Win+Shift+PrintScreen.");
        if !self.conflicts.is_empty() {
            ui.colored_label(
                ALERT,
                format!("Windows could not register {}", self.conflicts.join(" · ")),
            );
        }
        ui.add_space(5.);
        let mut hit = false;
        for (index, &(_, label)) in profile::COMMANDS.iter().take(19).enumerate() {
            let recording = self.listening == Some(index);
            let typing = self.typed.as_ref().is_some_and(|(i, _)| *i == index);
            let row = egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(8, 3))
                .fill(if recording || typing {
                    Color32::from_rgb(255, 239, 226)
                } else if index % 2 == 0 {
                    PAPER
                } else {
                    Color32::WHITE
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_width(ui.available_width());
                        let label_width = (ui.available_width() * 0.42).min(315.);
                        ui.add_sized(
                            [label_width, 27.],
                            egui::Label::new(RichText::new(label).color(INK))
                                .halign(egui::Align::Min),
                        );
                        let width = (ui.available_width() - 126.).max(120.);
                        if typing {
                            let value = &mut self.typed.as_mut().unwrap().1;
                            let edit = ui.add_sized(
                                [width, 28.],
                                egui::TextEdit::singleline(value)
                                    .id(egui::Id::new(("typed-key", index)))
                                    .hint_text("Ctrl+Shift+P"),
                            );
                            let submit =
                                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if ui.add(orange("Set")).clicked() || submit {
                                let value = value.clone();
                                if self.assign(index, &value) {
                                    self.typed = None;
                                }
                            }
                            if ui.button("Cancel").clicked() {
                                self.typed = None;
                                self.error.clear();
                            }
                        } else {
                            let key = self.profile.keys[index].as_str();
                            let button = if recording {
                                orange("Press shortcut…")
                            } else if key.is_empty() {
                                egui::Button::new(RichText::new("Assign shortcut").color(MUTED))
                            } else {
                                egui::Button::new(RichText::new(key).color(INK).strong())
                            };
                            let response = ui.add_sized([width, 28.], button);
                            if recording && response.is_pointer_button_down_on() {
                                hit = true;
                            }
                            if response.clicked() {
                                response.surrender_focus();
                                self.stop_listening();
                                self.typed = None;
                                self.error.clear();
                                if !recording {
                                    send_to_host(62);
                                    self.listening = Some(index);
                                    hit = true;
                                    ui.ctx().request_repaint();
                                }
                            }
                            if ui
                                .button("Type")
                                .on_hover_text("Type or paste a shortcut")
                                .clicked()
                            {
                                self.stop_listening();
                                self.error.clear();
                                self.typed = Some((index, self.profile.keys[index].clone()));
                                ui.memory_mut(|m| {
                                    m.request_focus(egui::Id::new(("typed-key", index)))
                                });
                            }
                            if ui
                                .add_enabled(
                                    index != 0 && !self.profile.keys[index].is_empty(),
                                    egui::Button::new("Clear"),
                                )
                                .clicked()
                            {
                                self.stop_listening();
                                self.typed = None;
                                self.assign(index, "");
                            }
                        }
                    });
                });
            if recording && !row.response.rect.intersects(ui.clip_rect()) {
                self.stop_listening();
            }
        }
        if !hit && ui.input(|i| i.pointer.any_pressed()) {
            self.stop_listening();
        }
    }
}

#[cfg(feature = "distribution")]
struct Updates {
    automatic: bool,
    tray_ready: bool,
    status: String,
    next_read: std::time::Instant,
}

#[cfg(feature = "distribution")]
impl Updates {
    fn new(doc: &str) -> Self {
        Self {
            automatic: prefs::get(doc, "AutomaticUpdates") != "false",
            tray_ready: false,
            status: String::new(),
            next_read: std::time::Instant::now(),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        // Only the tray contacts GitHub. Limit local reads to one per second
        // while this page is open, regardless of Studio's frame rate.
        let now = std::time::Instant::now();
        if now >= self.next_read {
            let dir = data_dir();
            self.tray_ready = dir.join("ready.txt").is_file();
            self.status = if self.tray_ready {
                Self::read_status(&dir.join("update-status.txt"))
            } else {
                "Start Silicon from the Start menu or open Silicon.exe to check for updates.".into()
            };
            self.next_read = now + Duration::from_secs(1);
        }
        ui.ctx()
            .request_repaint_after(self.next_read.saturating_duration_since(now));

        heading(ui, concat!("Silicon ", env!("CARGO_PKG_VERSION")));
        ui.add_space(4.);
        egui::Frame::new()
            .fill(PAPER)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(&self.status).color(INK).strong());
                ui.add_space(4.);
                let check = orange("Check for updates").min_size(Vec2::new(156., 32.));
                if ui.add_enabled(self.tray_ready, check).clicked() {
                    send_to_host(67);
                    self.status = "Checking for updates…".into();
                    self.next_read = now + Duration::from_secs(1);
                    ui.ctx().request_repaint();
                }
                note(
                    ui,
                    "Manual checks install available updates even if automatic updates are off.",
                );
            });
        ui.add_space(14.);
        heading(ui, "Automatic updates");
        ui.checkbox(&mut self.automatic, "Keep Silicon up to date automatically");
        note(
            ui,
            "Silicon checks GitHub at startup and daily while running. It verifies each download.",
        );
        ui.add_space(10.);
        heading(ui, "When updates install");
        note(ui, "Close all Silicon windows and leave Silicon running in the tray. It will restart when idle to install the update.");
    }

    fn read_status(path: &Path) -> String {
        use std::io::Read;
        let mut message = String::new();
        match fs::File::open(path).and_then(|file| file.take(2048).read_to_string(&mut message)) {
            Ok(_) if !message.trim().is_empty() => message.trim().to_owned(),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                "Could not read update status.".into()
            }
            _ => "No update check yet.".into(),
        }
    }
}

#[cfg(all(test, feature = "distribution"))]
#[test]
fn automatic_updates_default_on_and_respect_saved_choice() {
    let mut doc = "<Preferences><Other>kept</Other></Preferences>".to_string();
    assert!(Updates::new(&doc).automatic);
    prefs::set(&mut doc, "AutomaticUpdates", "false");
    assert!(!Updates::new(&doc).automatic);
    prefs::set(&mut doc, "AutomaticUpdates", "true");
    assert!(Updates::new(&doc).automatic);
    assert_eq!(prefs::get(&doc, "Other"), "kept");
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(3., 16.), egui::Sense::hover());
        ui.painter().rect_filled(r, 0., ORANGE);
        ui.label(RichText::new(text).font(semibold(17.)).color(INK));
    });
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(13.).color(MUTED));
}

fn preview(p: &Profile) -> Result<String, String> {
    let name = output::LocalTime::now()
        .file_name(p.pattern.trim())
        .map_err(|_| {
            "Check the quotes and remove characters Windows cannot use in a file name.".to_owned()
        })?;
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            &stem[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        )
    {
        return Err("Windows reserves that name for a device. Choose a different pattern.".into());
    }
    Ok(format!("{name}.{}", p.format))
}

fn folder_field(ui: &mut egui::Ui, label: &str, path: &mut String) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.add_sized(
            [(ui.available_width() - 95.).max(140.), 28.],
            egui::TextEdit::singleline(path),
        );
        if ui.button("Browse…").clicked() {
            let mut dialog = rfd::FileDialog::new().set_title(label);
            if Path::new(path.trim()).is_dir() {
                dialog = dialog.set_directory(path.trim());
            }
            if let Some(folder) = dialog.pick_folder() {
                *path = folder.to_string_lossy().into_owned();
            }
        }
    });
}

fn help(ui: &mut egui::Ui) {
    for (title, text) in [
        ("Select a region", "Drag to draw a rectangle, or click the highlighted area. In a browser, point inside the page to select the viewport. Tab and Shift+Tab cycle available regions. Hold Shift for the whole window or Ctrl for a display."),
        ("Fine adjustments", "Use the wheel to zoom the lens and the arrow keys to move by one pixel. Shift moves ten pixels at a time. M toggles the pointer. H switches between HEX and RGB in the color picker. Esc cancels."),
        ("Scrolling capture", "Leave fixed headers and scrollbars outside the selection. Automatic capture scrolls down. For manual stitching, scroll with some overlap and choose Add frame or press F8. Finish with Esc."),
        ("Workspace", "Double-click to edit. Space pins an image and F marks it as a favorite. Use Ctrl+C to copy, Ctrl+V to import and Ctrl+F to search. Select multiple images with Ctrl or Shift to build a guide."),
    ] {
        heading(ui, title);
        note(ui, text);
        ui.add_space(9.);
    }
}

// Keep the same Windows device identifiers used by the previous settings
// serializer. The display number alone is ambiguous after a dock change.
struct Display {
    name: String,
    label: String,
    origin: [f32; 2],
}

fn displays() -> Vec<Display> {
    unsafe extern "system" fn visit(m: HMONITOR, _: HDC, _: *mut RECT, data: isize) -> i32 {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
            let n = info
                .szDevice
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..n]);
            let r = info.monitorInfo.rcMonitor;
            let w = info.monitorInfo.rcWork;
            let number = name.trim_start_matches(r"\\.\DISPLAY");
            let label = format!(
                "Display {number}   ·   {} × {}",
                r.right - r.left,
                r.bottom - r.top
            );
            // The Win32 work area is in physical pixels. The viewport builder
            // takes points and reapplies the target display scale on creation.
            let (mut dx, mut dy) = (96, 96);
            if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) < 0 || dx == 0 || dy == 0 {
                (dx, dy) = (96, 96);
            }
            (*(data as *mut Vec<Display>)).push(Display {
                name,
                label,
                origin: [
                    w.left as f32 * 96. / dx as f32 + 20.,
                    w.top as f32 * 96. / dy as f32 + 32.,
                ],
            });
        }
        1
    }
    let mut list: Vec<Display> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(visit),
            &mut list as *mut _ as isize,
        );
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

pub(super) fn editor_origin(name: &str) -> Option<[f32; 2]> {
    if name.is_empty() {
        return None;
    }
    displays()
        .into_iter()
        .find(|d| d.name.eq_ignore_ascii_case(name))
        .map(|d| d.origin)
}

// Use egui's queued key events for fast taps (including remapped F24).
// Windows exposes a few additional keys and the Windows modifier directly.
// This function runs only for the explicitly armed, foreground shortcut row.
fn recorded_key(ctx: &egui::Context) -> Option<String> {
    let down = |key: i32| unsafe { GetAsyncKeyState(key) < 0 };
    let (event, current) = ctx.input(|i| {
        let event = i.events.iter().find_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => Some((*key, *modifiers)),
            egui::Event::Copy if i.modifiers.ctrl => Some((egui::Key::C, i.modifiers)),
            egui::Event::Cut if i.modifiers.ctrl => Some((egui::Key::X, i.modifiers)),
            egui::Event::Paste(_) if i.modifiers.ctrl => Some((egui::Key::V, i.modifiers)),
            _ => None,
        });
        (event, i.modifiers)
    });
    let modifiers = event.map_or(current, |(_, m)| m);
    let native = [
        (44, "PrintScreen"),
        (19, "Pause"),
        (145, "ScrollLock"),
        (144, "NumLock"),
        (106, "Multiply"),
        (107, "Add"),
        (109, "Subtract"),
        (110, "Decimal"),
        (111, "Divide"),
    ]
    .iter()
    .find_map(|&(code, label)| down(code).then(|| label.to_owned()))
    .or_else(|| {
        (96..=105)
            .find(|&code| down(code))
            .map(|code| format!("Numpad{}", code - 96))
    });
    let key = if let Some(name) = native {
        name
    } else {
        use egui::Key::*;
        let (key, _) = event?;
        match key {
            ArrowDown => "Down".into(),
            ArrowUp => "Up".into(),
            ArrowLeft => "Left".into(),
            ArrowRight => "Right".into(),
            Backspace => "Back".into(),
            Semicolon | Colon => "Oem1".into(),
            Equals | Plus => "OemPlus".into(),
            Comma => "OemComma".into(),
            Minus => "OemMinus".into(),
            Period => "OemPeriod".into(),
            Slash | Questionmark => "Oem2".into(),
            Backtick => "Oem3".into(),
            OpenBracket | OpenCurlyBracket => "Oem4".into(),
            Backslash | Pipe => "Oem5".into(),
            CloseBracket | CloseCurlyBracket => "Oem6".into(),
            Quote => "Oem7".into(),
            _ => format!("{key:?}").trim_start_matches("Num").to_owned(),
        }
    };
    let mut label = String::new();
    for (pressed, name) in [
        (down(91) || down(92), "Win+"),
        (modifiers.ctrl || down(17), "Ctrl+"),
        (modifiers.alt || down(18), "Alt+"),
        (modifiers.shift || down(16), "Shift+"),
    ] {
        if pressed {
            label.push_str(name);
        }
    }
    label.push_str(&key);
    Some(label)
}
