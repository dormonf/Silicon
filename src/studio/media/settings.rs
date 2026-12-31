use super::{super::data_dir, process::*, *};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    fs,
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub fps: u32,
    pub pointer: bool,
    pub system: bool,
    pub mic: String,
    pub camera: String,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            fps: 30,
            pointer: true,
            system: false,
            mic: String::new(),
            camera: String::new(),
        }
    }
}

impl Prefs {
    fn imported(xml: &str) -> Self {
        let value = |tag: &str| -> String {
            xml.split_once(&format!("<{tag}>"))
                .and_then(|(_, rest)| rest.split_once(&format!("</{tag}>")))
                .and_then(|(s, _)| quick_xml::escape::unescape(s).ok())
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let audio = value("Audio");
        let (system, mic) = if audio == "System audio (default output)" {
            (true, String::new())
        } else if let Some(name) = audio.strip_prefix("System audio + ") {
            (true, name.to_string())
        } else {
            (false, audio)
        };
        Self {
            fps: value("Fps").parse::<u32>().unwrap_or(30).clamp(1, 60),
            pointer: !value("VideoPointer").eq_ignore_ascii_case("false"),
            system,
            mic,
            camera: value("Camera"),
        }
    }
    pub fn load() -> Self {
        let dir = data_dir();
        let mut prefs: Self = match fs::read(dir.join("Recording.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => {
                Self::imported(&fs::read_to_string(dir.join("Settings.xml")).unwrap_or_default())
            }
        };
        prefs.fps = prefs.fps.clamp(1, 60);
        prefs
    }
    fn save(&self) -> Result<(), String> {
        let dir = data_dir();
        fs::create_dir_all(&dir).map_err(err)?;
        let temp = dir.join(format!("Recording-{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(self).map_err(err)?).map_err(err)?;
        fs::rename(temp, dir.join("Recording.json")).map_err(err)
    }
}

#[derive(Default)]
struct Devices {
    audio: Vec<String>,
    video: Vec<String>,
}
impl Devices {
    fn from_log(log: &str) -> Self {
        let mut choices = Self::default();
        for line in log.lines() {
            let Some((_, name)) = line.split_once('"') else {
                continue;
            };
            let Some((name, kind)) = name.rsplit_once('"') else {
                continue;
            };
            let list = match kind.trim() {
                "(audio)" => &mut choices.audio,
                "(video)" => &mut choices.video,
                _ => continue,
            };
            if !name.is_empty() && !list.iter().any(|item| item == name) {
                list.push(name.to_owned());
            }
        }
        choices
    }
    fn discover() -> Result<Self, String> {
        let mut cmd = tool("ffmpeg")?;
        cmd.args([
            "-hide_banner",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ]);
        let mut proc = Process::spawn(&mut cmd)?;
        // DirectShow writes its device table to stderr and deliberately exits nonzero.
        let log = match proc.wait(&AtomicBool::new(false), Some(Duration::from_secs(12))) {
            Err(msg) => msg,
            Ok(_) => proc.diagnostics(),
        };
        let result = Self::from_log(&log);
        if result.audio.is_empty() && result.video.is_empty() {
            return Err("No DirectShow inputs found. Check device access, then refresh.".into());
        }
        Ok(result)
    }
}

#[derive(Default)]
struct Settings {
    prefs: Prefs,
    devices: Devices,
    scan: Option<mpsc::Receiver<Result<Devices, String>>>,
    message: String,
}

fn device(ui: &mut egui::Ui, label: &str, selected: &mut String, devices: &[String]) {
    ui.label(label);
    egui::ComboBox::from_id_salt(label)
        .selected_text(if selected.is_empty() {
            "Off"
        } else {
            selected.as_str()
        })
        .width(ui.available_width().min(430.))
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, String::new(), "Off");
            for name in devices {
                ui.selectable_value(selected, name.clone(), name);
            }
        });
}
impl Settings {
    fn refresh(&mut self) {
        let (send, recv) = mpsc::channel();
        self.scan = Some(recv);
        self.message.clear();
        thread::spawn(move || {
            let _ = send.send(Devices::discover());
        });
    }
    fn ui(&mut self, ui: &mut egui::Ui) {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(result) => {
                    self.scan = None;
                    match result {
                        Ok(list) => self.devices = list,
                        Err(error) => self.message = error,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scan = None;
                    self.message = "The device check stopped unexpectedly.".into();
                }
                _ => ui.ctx().request_repaint_after(Duration::from_millis(120)),
            }
        }
        ui.horizontal(|ui| {
            ui.label("Frames per second");
            ui.add(egui::DragValue::new(&mut self.prefs.fps).range(1..=60));
            for fps in [15, 24, 30, 60] {
                ui.selectable_value(&mut self.prefs.fps, fps, fps.to_string());
            }
        });
        ui.checkbox(&mut self.prefs.pointer, "Include the mouse pointer");
        ui.checkbox(
            &mut self.prefs.system,
            "Record sound from the default playback device",
        );
        ui.add_space(8.);
        device(ui, "Microphone", &mut self.prefs.mic, &self.devices.audio);
        ui.add_space(6.);
        device(
            ui,
            "Camera overlay",
            &mut self.prefs.camera,
            &self.devices.video,
        );
        ui.add_space(12.);
        ui.horizontal(|ui| {
            if ui.add(primary("Save recording settings")).clicked() {
                self.message = match self.prefs.save() {
                    Ok(()) => "Saved for the next recording.".into(),
                    Err(e) => e,
                };
            }
            if self.scan.is_some() {
                ui.spinner();
            } else if ui.button("Refresh devices").clicked() {
                self.refresh();
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.add_space(6.);
        ui.small("System audio includes all sounds on the selected Windows output. A camera appears at the bottom right. Pause or stop from the floating toolbar.");
    }
}

thread_local! {
    static SETTINGS: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

pub fn recording_settings(ui: &mut egui::Ui) {
    SETTINGS.with(|cell| {
        let mut state = cell.borrow_mut();
        let settings = state.get_or_insert_with(|| {
            let mut s = Settings {
                prefs: Prefs::load(),
                ..Default::default()
            };
            s.refresh();
            s
        });
        settings.ui(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_sound_and_camera_separate() {
        let prefs = Prefs::imported("<Audio>System audio + A &amp; B</Audio><Camera>Lens</Camera><VideoPointer>false</VideoPointer>");
        assert!(prefs.system && !prefs.pointer);
        assert_eq!(prefs.mic, "A & B");
        assert_eq!(prefs.camera, "Lens");
        let empty = Prefs::imported("");
        assert!(empty.camera.is_empty() && empty.mic.is_empty() && !empty.system);
    }
    #[test]
    fn parses_dshow_discovery() {
        let list = Devices::from_log("[dshow @ x] \"USB\" (video)\n[dshow @ x] Alternative name \"@xyz\"\n[dshow] \"Mic\" (audio)");
        assert_eq!(list.video, ["USB"]);
        assert_eq!(list.audio, ["Mic"]);
    }
}
