use super::{encode::Plan, process::*, *};
use image::RgbaImage;
use std::{
    io::Read,
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

struct Frame {
    at: f64,
    rgba: RgbaImage,
}
type Frames = mpsc::Receiver<Result<Frame, String>>;

pub struct Preview {
    pub texture: Option<egui::TextureHandle>,
    frames: Option<Frames>,
    pub playing: bool,
    pub sound: bool,
    requested: f64,
    last_seek: Instant,
    pub error: String,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            texture: None,
            frames: None,
            playing: false,
            sound: false,
            requested: -1.,
            last_seek: Instant::now(),
            error: String::new(),
        }
    }
}

impl Preview {
    pub fn pause(&mut self) {
        if self.playing {
            self.playing = false;
            self.frames = None;
            self.requested = -1.;
        }
    }
    pub fn play(&mut self, plan: &mut Plan) {
        self.pause();
        if plan.cursor < plan.start || plan.cursor >= plan.end - 0.02 {
            plan.cursor = plan.start;
        }
        if plan.end <= plan.cursor {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.frames = Some(rx);
        self.playing = true;
        self.error.clear();
        let sound = plan.info.sound && self.sound;
        let plan = plan.clone();
        thread::spawn(move || {
            if let Err(msg) = playback(&plan, sound, &tx) {
                let _ = tx.send(Err(msg));
            }
        });
    }
    pub fn tick(&mut self, ctx: &egui::Context, plan: &mut Plan) {
        if let Some(rx) = &self.frames {
            match rx.try_recv() {
                Ok(Ok(frame)) => {
                    if self.playing {
                        plan.cursor = frame.at;
                    }
                    if self.playing || (frame.at - plan.cursor).abs() < 0.0001 {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [frame.rgba.width() as usize, frame.rgba.height() as usize],
                            frame.rgba.as_raw(),
                        );
                        if let Some(t) = &mut self.texture {
                            t.set(image, egui::TextureOptions::LINEAR);
                        } else {
                            self.texture = Some(ctx.load_texture(
                                "movie",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                    if !self.playing {
                        self.frames = None;
                    }
                }
                Ok(Err(e)) => {
                    self.error = e;
                    self.frames = None;
                    self.playing = false;
                    self.requested = plan.cursor;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.frames = None;
                    self.playing = false;
                }
                _ => {}
            }
        }
        if self.frames.is_none() && (self.requested - plan.cursor).abs() > 0.0001 {
            if self.last_seek.elapsed() >= Duration::from_millis(90) || self.requested < 0. {
                self.last_seek = Instant::now();
                self.error.clear();
                let (tx, rx) = mpsc::sync_channel(1);
                self.frames = Some(rx);
                let (info, source, at) = (plan.info, plan.source.clone(), plan.cursor);
                self.requested = at;
                thread::spawn(move || {
                    let at_image = info.frame(&source, at).map(|im| {
                        let rgba = if im.width() > 2048 || im.height() > 2048 {
                            image::imageops::thumbnail(&im, 2048, 2048)
                        } else {
                            im
                        };
                        Frame { at, rgba }
                    });
                    let _ = tx.send(at_image);
                });
            }
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if self.frames.is_some() {
            ctx.request_repaint_after(Duration::from_millis(if self.playing { 16 } else { 40 }));
        }
    }
    pub fn ready(&self, cursor: f64) -> bool {
        !self.playing
            && self.error.is_empty()
            && self.frames.is_none()
            && (self.requested - cursor).abs() < 0.0001
            && self.texture.is_some()
    }
}

fn playback(
    plan: &Plan,
    sound: bool,
    tx: &mpsc::SyncSender<Result<Frame, String>>,
) -> Result<(), String> {
    let mut cmd = tool("ffmpeg")?;
    let scale = (1280. / plan.info.w as f64)
        .min(900. / plan.info.h as f64)
        .min(1.);
    let w = (plan.info.w as f64 * scale).round().max(1.) as u32;
    let h = (plan.info.h as f64 * scale).round().max(1.) as u32;
    let start = format!("{:.6}", plan.cursor);
    let length = format!("{:.6}", plan.end - plan.cursor);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-ss",
        &start,
        "-t",
        &length,
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ])
    .arg(&plan.source)
    .args(["-map", "0:v:0", "-vf"])
    .arg(format!("fps=15,scale={w}:{h}"))
    .args(["-an", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
    .stdout(Stdio::piped());
    let mut video = Process::spawn(&mut cmd)?;
    let mut pipe = video
        .child
        .stdout
        .take()
        .ok_or("Video preview is unavailable.")?;
    let mut audio = None;
    let mut began = None;
    let mut index = 0u64;
    loop {
        let mut rgba = RgbaImage::new(w, h);
        match pipe.read_exact(rgba.as_mut()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                if !video.child.wait().map_err(err)?.success() {
                    return Err(video.diagnostics());
                }
                return Ok(());
            }
            Err(e) => return Err(err(e)),
        }
        if index == 0 && sound {
            let mut player = tool("ffplay")?;
            player
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-nodisp",
                    "-autoexit",
                    "-vn",
                    "-ss",
                    &start,
                    "-t",
                    &length,
                    "-af",
                ])
                .arg(format!("atempo={}", plan.speed))
                .args(["-protocol_whitelist", "file,pipe", "-i"])
                .arg(&plan.source);
            audio = Some(Process::spawn(&mut player)?);
        }
        if let Some(player) = &mut audio {
            if let Some(exit) = player.child.try_wait().map_err(err)? {
                if !exit.success() {
                    return Err(player.diagnostics());
                }
                audio = None;
            }
        }
        let clock = began.get_or_insert_with(Instant::now);
        let elapsed = index as f64 / 15.;
        let due = Duration::from_secs_f64(elapsed / plan.speed);
        thread::sleep(due.saturating_sub(clock.elapsed()));
        index += 1;
        if clock.elapsed() > due + Duration::from_millis(100) {
            continue;
        }
        if tx
            .send(Ok(Frame {
                at: (plan.cursor + elapsed).min(plan.end),
                rgba,
            }))
            .is_err()
        {
            break;
        }
    }
    Ok(())
}
