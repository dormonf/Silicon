use super::{audio::Loopback, process::*, settings::Prefs, *};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const RUN: u8 = 0;
const PAUSE: u8 = 1;
const STOP: u8 = 2;

enum Update {
    Started(Instant),
    Paused(Duration),
    Finished(Result<Option<PathBuf>, String>),
}

pub struct Recorder {
    rect: Rect,
    prefs: Prefs,
    target: Option<PathBuf>,
    command: Arc<AtomicU8>,
    rx: Option<mpsc::Receiver<Update>>,
    first_frame: Option<Instant>,
    since: Option<Instant>,
    elapsed: Duration,
    paused: bool,
    finished: bool,
    error: Option<String>,
    pub saved: Option<PathBuf>,
}
impl Recorder {
    pub fn new(rect: Rect, folder: PathBuf) -> Result<Self, String> {
        if rect.w < 2 || rect.h < 2 || !crate::capture::visible(rect) {
            return Err("Select a visible recording area at least 2 × 2 pixels.".into());
        }
        let _ = tool("ffmpeg")?;
        fs::create_dir_all(&folder).map_err(err)?;
        let prefs = Prefs::load();
        Ok(Self {
            rect,
            prefs,
            target: Some(folder),
            command: Arc::new(AtomicU8::new(RUN)),
            rx: None,
            first_frame: None,
            since: None,
            elapsed: Duration::ZERO,
            paused: false,
            finished: false,
            error: None,
            saved: None,
        })
    }
    pub fn active(&self) -> bool {
        !self.finished
    }
    pub fn stop(&mut self) {
        self.command.store(STOP, Ordering::Release);
    }
    fn tick(&mut self) {
        let first = self.first_frame.get_or_insert_with(Instant::now);
        // Do not start a capture before the visible controls have been presented.
        if self.target.is_some() && first.elapsed() >= Duration::from_millis(180) {
            let folder = self.target.take().unwrap();
            let rect = self.rect;
            let cfg = self.prefs.clone();
            let cmd = Arc::clone(&self.command);
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            thread::spawn(move || {
                let result = session(rect, cfg, &folder, &cmd, &tx);
                let _ = tx.send(Update::Finished(result));
            });
        }
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(Update::Started(start)) => {
                        self.since = Some(start);
                        self.paused = false;
                    }
                    Ok(Update::Paused(total)) => {
                        self.elapsed = total;
                        self.since = None;
                        self.paused = true;
                    }
                    Ok(Update::Finished(outcome)) => {
                        self.finished = true;
                        match outcome {
                            Ok(path) => self.saved = path,
                            Err(e) => self.error = Some(e),
                        }
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.finished = true;
                        if self.saved.is_none() && self.error.is_none() {
                            self.error = Some("Recording stopped unexpectedly. Check the Recordings recovery folder.".into());
                        }
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
        }
    }
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        self.tick();
        if self.finished && self.error.is_none() {
            return true;
        }
        let mut close = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(10))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(7., 5.);
                if let Some(message) = &self.error {
                    ui.horizontal(|ui| {
                        ui.strong("Recording stopped");
                        if ui.button("Copy details").clicked() {
                            ctx.copy_text(message.clone());
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                    egui::ScrollArea::vertical().max_height(54.).show(ui, |ui| {
                        ui.small(message);
                    });
                    return;
                }
                let cmd = self.command.load(Ordering::Acquire);
                let pending = cmd == STOP
                    || self.paused != (cmd == PAUSE)
                    || (!self.paused && self.since.is_none());
                let label = if cmd == STOP {
                    "SAVING"
                } else if pending {
                    if cmd == PAUSE {
                        "PAUSING"
                    } else {
                        "STARTING"
                    }
                } else if self.paused {
                    "PAUSED"
                } else {
                    "REC"
                };
                let total = self.elapsed + self.since.map(|t| t.elapsed()).unwrap_or_default();
                ui.horizontal(|ui| {
                    let (bar, _) =
                        ui.allocate_exact_size(egui::vec2(5., 23.), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(bar, 0., if self.paused { STEEL } else { ORANGE });
                    ui.label(RichText::new(label).strong().color(INK));
                    ui.label(
                        RichText::new(time(total.as_secs_f64()))
                            .monospace()
                            .size(18.)
                            .color(INK),
                    );
                    ui.separator();
                    ui.small(format!(
                        "{} × {}   /   {} fps",
                        self.rect.w, self.rect.h, self.prefs.fps
                    ));
                    let drag = ui.allocate_response(
                        ui.available_size_before_wrap().min(egui::vec2(160., 22.)),
                        egui::Sense::drag(),
                    );
                    if drag.drag_started() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                });
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    for (name, on) in [
                        ("SYS", self.prefs.system),
                        ("MIC", !self.prefs.mic.is_empty()),
                        ("CAM", !self.prefs.camera.is_empty()),
                    ] {
                        let text = format!(" {name} {} ", if on { "ON" } else { "–" });
                        ui.label(
                            RichText::new(text)
                                .size(11.)
                                .strong()
                                .color(if on { INK } else { STEEL })
                                .background_color(if on { ORANGE } else { CLOUD }),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.set_height(32.);
                        if ui
                            .add_enabled(
                                cmd != STOP,
                                primary("Stop  /  F24").min_size(egui::vec2(106., 31.)),
                            )
                            .clicked()
                        {
                            self.stop();
                        }
                        let button =
                            egui::Button::new(if self.paused { "Resume" } else { "Pause" })
                                .min_size(egui::vec2(80., 31.));
                        if ui.add_enabled(!pending, button).clicked() {
                            let next = if self.paused { RUN } else { PAUSE };
                            let _ = self.command.compare_exchange(
                                cmd,
                                next,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            );
                        }
                    });
                });
            });
        if !self.finished {
            ctx.request_repaint_after(Duration::from_millis(75));
        }
        close
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn video_filter(rect: Rect, mic: bool, camera: bool) -> String {
    let desk = "[0:v:0]pad=ceil(iw/2)*2:ceil(ih/2)*2";
    if !camera {
        return format!("{desk}[v]");
    }
    let n = if mic { 2 } else { 1 };
    let w = ((rect.w / 4) & !1).max(2);
    let h = ((rect.h / 3) & !1).max(2);
    format!("{desk}[desk];[{n}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,setsar=1[cam];[desk][cam]overlay=max(0\\,W-w-14):max(0\\,H-h-14):eof_action=pass[v]")
}
fn capture_command(dir: &Path, name: &str, r: Rect, prefs: &Prefs) -> Result<Command, String> {
    let mut cmd = ffmpeg(dir)?;
    let mic = !prefs.mic.is_empty();
    let camera = !prefs.camera.is_empty();
    cmd.stdin(Stdio::piped())
        .args(["-thread_queue_size", "16", "-f", "gdigrab", "-framerate"])
        .arg(prefs.fps.to_string())
        .args([
            "-draw_mouse",
            if prefs.pointer { "1" } else { "0" },
            "-offset_x",
        ])
        .arg(r.x.to_string())
        .arg("-offset_y")
        .arg(r.y.to_string())
        .arg("-video_size")
        .arg(format!("{}x{}", r.w, r.h))
        .args(["-i", "desktop"]);
    for (kind, device, queue) in [("audio", &prefs.mic, "256"), ("video", &prefs.camera, "16")] {
        if !device.is_empty() {
            if device.contains(['\0', '\r', '\n'])
                || device.contains(":video=")
                || device.contains(":audio=")
            {
                return Err("Choose a valid input device in Recording settings.".into());
            }
            cmd.args(["-thread_queue_size", queue, "-f", "dshow", "-i"])
                .arg(format!("{kind}={device}"));
        }
    }
    cmd.arg("-filter_complex")
        .arg(video_filter(r, mic, camera))
        .args(["-map", "[v]"]);
    if mic {
        cmd.args([
            "-map", "1:a:0", "-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "160k",
        ]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "19",
        "-pix_fmt",
        "yuv420p",
        "-g",
    ])
    .arg((prefs.fps * 2).to_string())
    .args(["-movflags", "+frag_keyframe+empty_moov+default_base_moof"])
    .arg(format!("{name}.mp4"));
    Ok(cmd)
}

fn session(
    r: Rect,
    prefs: Prefs,
    folder: &Path,
    command: &AtomicU8,
    events: &mpsc::Sender<Update>,
) -> Result<Option<PathBuf>, String> {
    if command.load(Ordering::Acquire) == STOP {
        return Ok(None);
    }
    let dir = stage("Recordings")?;
    let result = (|| -> Result<Option<PathBuf>, String> {
        let mut names = Vec::new();
        let mut total = Duration::ZERO;
        loop {
            match command.load(Ordering::Acquire) {
                STOP => break,
                PAUSE => {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                }
                _ => {}
            }
            if !crate::capture::visible(r) {
                return Err("The recording display is unavailable.".into());
            }
            let name = format!("take{:05}", names.len());
            let mut cmd = capture_command(&dir, &name, r, &prefs)?;
            let mut audio = if prefs.system {
                Some(
                    Loopback::start(&dir.join(format!("{name}.wav")))
                        .map_err(|e| format!("Cannot record system audio. {e}"))?,
                )
            } else {
                None
            };
            let mut proc = Process::spawn(&mut cmd)?;
            let start = Instant::now();
            let _ = events.send(Update::Started(start));
            while command.load(Ordering::Acquire) == RUN {
                if proc.child.try_wait().map_err(err)?.is_some() {
                    return Err(proc.diagnostics());
                }
                if let Some(a) = &mut audio {
                    a.poll()?;
                }
                thread::sleep(Duration::from_millis(8));
            }
            total += start.elapsed();
            if let Some(mut pipe) = proc.child.stdin.take() {
                let _ = pipe.write_all(b"q\n");
            }
            if let Some(a) = audio {
                a.finish()?;
            }
            proc.wait(&AtomicBool::new(false), Some(Duration::from_secs(15)))?;
            names.push(name);
            let _ = events.send(Update::Paused(total));
        }
        if names.is_empty() {
            return Ok(None);
        }
        let cancel = AtomicBool::new(false);
        let mut clips = Vec::new();
        for name in names {
            if prefs.system {
                let filter = if prefs.mic.is_empty() {
                    "[1:a]apad[a]"
                } else {
                    "[0:a][1:a]amix=inputs=2:duration=longest:normalize=0,alimiter,apad[a]"
                };
                let output = format!("{name}-mix.mp4");
                run(
                    ffmpeg(&dir)?
                        .arg("-i")
                        .arg(format!("{name}.mp4"))
                        .arg("-i")
                        .arg(format!("{name}.wav"))
                        .args([
                            "-filter_complex",
                            filter,
                            "-map",
                            "0:v:0",
                            "-map",
                            "[a]",
                            "-c:v",
                            "copy",
                            "-c:a",
                            "aac",
                            "-ac",
                            "2",
                            "-ar",
                            "48000",
                            "-b:a",
                            "160k",
                            "-shortest",
                        ])
                        .arg(&output),
                    &cancel,
                )?;
                clips.push(output);
            } else {
                clips.push(format!("{name}.mp4"));
            }
        }
        concat(&dir, &clips, &cancel)?;
        publish(&dir.join("result.mp4"), folder, "mp4").map(Some)
    })();
    match result {
        Ok(path) => {
            let _ = fs::remove_dir_all(&dir);
            Ok(path)
        }
        Err(e) => Err(format!(
            "{e}\nRecovery files, if any, are in {}",
            dir.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webcam_uses_actual_input_index() {
        let area = Rect {
            x: -100,
            y: 100,
            w: 641,
            h: 481,
        };
        assert!(!video_filter(area, true, false).contains("overlay"));
        assert!(video_filter(area, false, true).contains("[1:v:0]scale=160:160"));
        assert!(video_filter(area, true, true).contains("[2:v:0]scale=160:160"));
    }
}
